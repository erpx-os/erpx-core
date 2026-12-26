use super::graph_checkpoint::{
    CheckpointScope, CheckpointState, CheckpointStatus, MAX_LOOPS, MAX_OUTPUT_CHARS, MAX_STEPS,
    StepReceipt,
};
use super::graph_document::{EdgeKind, GraphDocument, NodeKind, SCHEMA_VERSION as GRAPH_SCHEMA};
use super::graph_loop::{LoopState, MAX_ITERATIONS as MAX_LOOP_ITERATIONS};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_ADDED_APPROVALS: usize = 512;

fn invalid_input() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_INPUT_INVALID",
        "Provide a valid migration key for this graph version migration.",
    )
}

fn incompatible() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_INCOMPATIBLE",
        "The target graph version cannot preserve the committed work of this run.",
    )
}

fn pending() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_PENDING",
        "Release the checkpoint lease and provide a current step before migrating.",
    )
}

fn unknown_work() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_UNKNOWN_WORK",
        "The checkpoint references work that is unknown in the pinned or target graph.",
    )
}

fn terminated() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_TERMINATED",
        "The checkpoint has already finished and cannot migrate.",
    )
}

fn stale_version() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_MIGRATION_STALE_VERSION",
        "Reload the checkpoint pin and provide a newer target graph revision.",
    )
}

fn revision_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_MIGRATION_REVISION_CONFLICT",
        "Reload the checkpoint and retry the graph version migration.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_SCOPE_MISMATCH",
        "Provide a checkpoint for this tenant and run.",
    )
}

fn plan_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_PLAN_INVALID",
        "Provide a valid persisted graph migration plan.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph schema version.",
    )
}

fn overflow() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_MIGRATION_OVERFLOW",
        "The checkpoint revision cannot advance further.",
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

fn next_adjacency(document: &GraphDocument) -> HashMap<&str, Vec<&str>> {
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in &document.edges {
        if edge.kind == EdgeKind::Next {
            adjacency
                .entry(edge.from.as_str())
                .or_default()
                .push(edge.to.as_str());
        }
    }
    adjacency
}

fn reverse_adjacency(document: &GraphDocument) -> HashMap<&str, Vec<&str>> {
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in &document.edges {
        if edge.kind == EdgeKind::Next {
            adjacency
                .entry(edge.to.as_str())
                .or_default()
                .push(edge.from.as_str());
        }
    }
    adjacency
}

fn full_adjacency(document: &GraphDocument) -> HashMap<&str, Vec<&str>> {
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in &document.edges {
        adjacency
            .entry(edge.from.as_str())
            .or_default()
            .push(edge.to.as_str());
    }
    adjacency
}

fn reachable<'a>(
    adjacency: &HashMap<&'a str, Vec<&'a str>>,
    roots: &[&'a str],
) -> HashSet<&'a str> {
    let mut seen: HashSet<&str> = roots.iter().copied().collect();
    let mut queue: VecDeque<&str> = roots.iter().copied().collect();
    while let Some(current) = queue.pop_front() {
        if let Some(next) = adjacency.get(current) {
            for &node in next {
                if seen.insert(node) {
                    queue.push_back(node);
                }
            }
        }
    }
    seen
}

fn reaches_avoiding(
    document: &GraphDocument,
    from: &str,
    skip: &str,
    full: bool,
    targets: &HashSet<&str>,
) -> bool {
    let adjacency = if full {
        full_adjacency(document)
    } else {
        next_adjacency(document)
    };
    let mut seen: HashSet<&str> = HashSet::new();
    let mut queue: VecDeque<&str> = VecDeque::new();
    if from != skip {
        seen.insert(from);
        queue.push_back(from);
    }
    while let Some(current) = queue.pop_front() {
        if targets.contains(current) {
            return true;
        }
        if let Some(next) = adjacency.get(current) {
            for &node in next {
                if node != skip && seen.insert(node) {
                    queue.push_back(node);
                }
            }
        }
    }
    false
}

fn end_ids(document: &GraphDocument) -> HashSet<&str> {
    document
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::End)
        .map(|node| node.id.as_str())
        .collect()
}

fn pred_ids<'a>(document: &'a GraphDocument, node_id: &str) -> Vec<&'a str> {
    document
        .edges
        .iter()
        .filter(|edge| edge.to == node_id)
        .map(|edge| edge.from.as_str())
        .collect()
}

fn routes_via_new<'a>(
    adjacency: &HashMap<&'a str, Vec<&'a str>>,
    old_document: &GraphDocument,
    from: &str,
    to: &str,
) -> bool {
    let mut seen: HashSet<&'a str> = HashSet::new();
    let mut queue: VecDeque<&'a str> = VecDeque::new();
    if let Some(next) = adjacency.get(from) {
        for &node in next {
            if node == to {
                return true;
            }
            if old_document.node(node).is_none() && seen.insert(node) {
                queue.push_back(node);
            }
        }
    }
    while let Some(current) = queue.pop_front() {
        if let Some(next) = adjacency.get(current) {
            for &node in next {
                if node == to {
                    return true;
                }
                if old_document.node(node).is_none() && seen.insert(node) {
                    queue.push_back(node);
                }
            }
        }
    }
    false
}

fn start_id(document: &GraphDocument) -> Option<&str> {
    document
        .nodes
        .iter()
        .find(|node| node.kind == NodeKind::Start)
        .map(|node| node.id.as_str())
}

fn loop_limit(document: &GraphDocument, node_id: &str) -> Option<u32> {
    let node = document.node(node_id)?;
    if node.kind != NodeKind::Loop {
        return None;
    }
    let limit = node.config.as_ref()?.get("maxIterations")?.as_u64()?;
    u32::try_from(limit).ok()
}

fn split_join<'a>(document: &'a GraphDocument, node_id: &str) -> Option<&'a str> {
    document
        .node(node_id)?
        .config
        .as_ref()?
        .get("join")?
        .as_str()
}

fn subflow_pin_matches(
    old_document: &GraphDocument,
    new_document: &GraphDocument,
    id: &str,
) -> bool {
    match (old_document.subflow_pin(id), new_document.subflow_pin(id)) {
        (Some(old_pin), Some(new_pin)) => old_pin == new_pin,
        _ => false,
    }
}

fn next_targets<'a>(document: &'a GraphDocument, node_id: &str) -> HashSet<&'a str> {
    document
        .edges
        .iter()
        .filter(|edge| edge.kind == EdgeKind::Next && edge.from == node_id)
        .map(|edge| edge.to.as_str())
        .collect()
}

fn branch_region<'a>(
    document: &'a GraphDocument,
    entry: &'a str,
    join: &'a str,
) -> HashSet<&'a str> {
    let adjacency = next_adjacency(document);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut queue: VecDeque<&str> = VecDeque::new();
    seen.insert(entry);
    queue.push_back(entry);
    while let Some(current) = queue.pop_front() {
        if current == join {
            continue;
        }
        if let Some(next) = adjacency.get(current) {
            for &node in next {
                if seen.insert(node) {
                    queue.push_back(node);
                }
            }
        }
    }
    seen
}

fn split_region<'a>(document: &'a GraphDocument, node_id: &str) -> Option<HashSet<&'a str>> {
    let join = split_join(document, node_id)?;
    let mut region: HashSet<&str> = HashSet::new();
    region.insert(join);
    for entry in next_targets(document, node_id) {
        region.extend(branch_region(document, entry, join));
    }
    Some(region)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawMigrationPlan")]
pub struct MigrationPlan {
    version: u32,
    key: String,
    graph_id: String,
    from_revision: u64,
    to_revision: u64,
    from_schema_version: u32,
    to_schema_version: u32,
    scope: CheckpointScope,
    base_revision: u64,
    current_node: Option<String>,
    steps: Vec<StepReceipt>,
    loops: Vec<LoopState>,
    added_approvals: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawMigrationPlan {
    version: u32,
    key: String,
    graph_id: String,
    from_revision: u64,
    to_revision: u64,
    from_schema_version: u32,
    to_schema_version: u32,
    scope: CheckpointScope,
    base_revision: u64,
    current_node: Option<String>,
    steps: Vec<StepReceipt>,
    loops: Vec<LoopState>,
    added_approvals: Vec<String>,
}

impl TryFrom<RawMigrationPlan> for MigrationPlan {
    type Error = BusinessError;

    fn try_from(raw: RawMigrationPlan) -> Result<Self, BusinessError> {
        let mut steps = raw.steps;
        steps.sort_by(|left, right| left.node_id().cmp(right.node_id()));
        let mut loops = raw.loops;
        loops.sort_by(|left, right| left.loop_id().cmp(right.loop_id()));
        let mut added_approvals = raw.added_approvals;
        added_approvals.sort();
        let plan = Self {
            version: raw.version,
            key: raw.key,
            graph_id: raw.graph_id,
            from_revision: raw.from_revision,
            to_revision: raw.to_revision,
            from_schema_version: raw.from_schema_version,
            to_schema_version: raw.to_schema_version,
            scope: raw.scope,
            base_revision: raw.base_revision,
            current_node: raw.current_node,
            steps,
            loops,
            added_approvals,
        };
        plan.validate()?;
        Ok(plan)
    }
}

impl MigrationPlan {
    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        if json.len() > MAX_BYTES {
            return Err(plan_invalid());
        }
        let raw: RawMigrationPlan = serde_json::from_str(json).map_err(|_| plan_invalid())?;
        Self::try_from(raw)
    }

    pub fn encode(&self) -> Result<String, BusinessError> {
        self.validate()?;
        let encoded = serde_json::to_string(self).map_err(|_| plan_invalid())?;
        if encoded.len() > MAX_BYTES {
            return Err(plan_invalid());
        }
        Ok(encoded)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        let scope_ok = valid_id(self.scope.tenant_id()) && valid_id(self.scope.run_id());
        let schema_ok =
            self.from_schema_version == GRAPH_SCHEMA && self.to_schema_version == GRAPH_SCHEMA;
        let current_ok = self.current_node.as_deref().is_some_and(valid_id);
        let steps_ok = self.steps.len() <= MAX_STEPS
            && self.steps.iter().all(|step| {
                valid_id(step.node_id()) && valid_id(step.key()) && valid_output(step.output())
            })
            && self
                .steps
                .windows(2)
                .all(|pair| pair[0].node_id() < pair[1].node_id());
        let step_keys_ok = {
            let mut keys: Vec<&str> = self.steps.iter().map(|step| step.key()).collect();
            keys.sort_unstable();
            keys.windows(2).all(|pair| pair[0] != pair[1])
        };
        let loops_ok = self.loops.len() <= MAX_LOOPS
            && self.loops.iter().all(|entry| {
                valid_id(entry.loop_id())
                    && (1..=MAX_LOOP_ITERATIONS).contains(&entry.limit())
                    && entry.iteration() <= entry.limit()
            })
            && self
                .loops
                .windows(2)
                .all(|pair| pair[0].loop_id() < pair[1].loop_id());
        let added_ok = self.added_approvals.len() <= MAX_ADDED_APPROVALS
            && self.added_approvals.iter().all(|node| valid_id(node))
            && self
                .added_approvals
                .windows(2)
                .all(|pair| pair[0] < pair[1]);
        let added_unstarted = self.added_approvals.iter().all(|node| {
            self.current_node.as_deref() != Some(node.as_str())
                && self.steps.iter().all(|step| step.node_id() != node.as_str())
                && self.loops.iter().all(|entry| entry.loop_id() != node.as_str())
        });
        if !valid_id(&self.key)
            || !valid_id(&self.graph_id)
            || !scope_ok
            || !schema_ok
            || self.to_revision <= self.from_revision
            || !current_ok
            || !steps_ok
            || !step_keys_ok
            || !loops_ok
            || !added_ok
            || !added_unstarted
        {
            return Err(plan_invalid());
        }
        Ok(())
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn graph_id(&self) -> &str {
        &self.graph_id
    }

    pub fn from_revision(&self) -> u64 {
        self.from_revision
    }

    pub fn to_revision(&self) -> u64 {
        self.to_revision
    }

    pub fn from_schema_version(&self) -> u32 {
        self.from_schema_version
    }

    pub fn to_schema_version(&self) -> u32 {
        self.to_schema_version
    }

    pub fn scope(&self) -> &CheckpointScope {
        &self.scope
    }

    pub fn base_revision(&self) -> u64 {
        self.base_revision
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

    pub fn added_approvals(&self) -> &[String] {
        &self.added_approvals
    }
}

pub fn plan_migration(
    state: &CheckpointState,
    old_document: &GraphDocument,
    new_document: &GraphDocument,
    new_graph_revision: u64,
    key: &str,
) -> Result<MigrationPlan, BusinessError> {
    if !valid_id(key) {
        return Err(invalid_input());
    }
    old_document.validate()?;
    new_document.validate()?;
    match state.status() {
        CheckpointStatus::Running => return Err(pending()),
        CheckpointStatus::Finished => return Err(terminated()),
        CheckpointStatus::Waiting => {}
    }
    let resumed = state.resume()?;
    resumed.verify_document(old_document)?;
    let pin = resumed.pin();
    let from_revision = pin.graph_revision();
    if new_graph_revision <= from_revision {
        return Err(stale_version());
    }
    if start_id(old_document) != start_id(new_document) {
        return Err(incompatible());
    }
    let current = resumed.current_node().ok_or_else(pending)?.to_owned();
    let completed: HashSet<&str> = resumed.steps().iter().map(|step| step.node_id()).collect();
    for step in resumed.steps() {
        let id = step.node_id();
        let old_node = old_document.node(id).ok_or_else(unknown_work)?;
        let new_node = new_document.node(id).ok_or_else(unknown_work)?;
        if old_node.kind != new_node.kind {
            return Err(incompatible());
        }
        if old_node.kind != NodeKind::Loop && old_node.config != new_node.config {
            return Err(incompatible());
        }
    }
    let old_current = old_document.node(&current).ok_or_else(unknown_work)?;
    let new_current = new_document.node(&current).ok_or_else(unknown_work)?;
    if old_current.kind != new_current.kind {
        return Err(incompatible());
    }
    if old_current.kind != NodeKind::Loop && old_current.config != new_current.config {
        return Err(incompatible());
    }
    for entry in resumed.loops() {
        let id = entry.loop_id();
        let old_node = old_document.node(id).ok_or_else(unknown_work)?;
        let new_node = new_document.node(id).ok_or_else(unknown_work)?;
        if old_node.kind != NodeKind::Loop || new_node.kind != NodeKind::Loop {
            return Err(incompatible());
        }
        let limit = loop_limit(new_document, id).ok_or_else(incompatible)?;
        if entry.iteration() > limit {
            return Err(incompatible());
        }
    }
    for node in &old_document.nodes {
        if node.kind != NodeKind::Split {
            continue;
        }
        let id = node.id.as_str();
        let join_id = split_join(old_document, id)
            .ok_or_else(incompatible)?
            .to_owned();
        let old_region = split_region(old_document, id).ok_or_else(incompatible)?;
        let affected = completed.contains(id)
            || id == current.as_str()
            || old_region.contains(current.as_str())
            || completed.iter().any(|done| old_region.contains(done));
        match new_document.node(id) {
            Some(new_node) if new_node.kind == NodeKind::Split => {
                if !affected {
                    continue;
                }
                if split_join(new_document, id) != Some(join_id.as_str()) {
                    return Err(incompatible());
                }
                let old_branches = next_targets(old_document, id);
                if next_targets(new_document, id) != old_branches {
                    return Err(incompatible());
                }
                let new_join = new_document.node(&join_id).ok_or_else(incompatible)?;
                if new_join.kind != NodeKind::Join {
                    return Err(incompatible());
                }
                for entry in &old_branches {
                    let old_entry = old_document.node(entry).ok_or_else(incompatible)?;
                    let new_entry = new_document.node(entry).ok_or_else(incompatible)?;
                    if new_entry.kind != old_entry.kind {
                        return Err(incompatible());
                    }
                    let new_branch = branch_region(new_document, entry, &join_id);
                    for member in branch_region(old_document, entry, &join_id) {
                        if !new_branch.contains(member) || new_document.node(member).is_none() {
                            return Err(incompatible());
                        }
                    }
                }
            }
            Some(_) | None => {
                if affected {
                    return Err(incompatible());
                }
            }
        }
    }
    for node in &new_document.nodes {
        if node.kind != NodeKind::Split || old_document.node(node.id.as_str()).is_some() {
            continue;
        }
        let region = split_region(new_document, node.id.as_str()).ok_or_else(incompatible)?;
        if region.contains(current.as_str()) || completed.iter().any(|done| region.contains(done)) {
            return Err(incompatible());
        }
    }
    let new_edges: HashSet<(&str, &str, EdgeKind)> = new_document
        .edges
        .iter()
        .map(|edge| (edge.from.as_str(), edge.to.as_str(), edge.kind))
        .collect();
    for edge in &old_document.edges {
        if !completed.contains(edge.from.as_str()) {
            continue;
        }
        let taken = completed.contains(edge.to.as_str()) || edge.to == current;
        if taken && !new_edges.contains(&(edge.from.as_str(), edge.to.as_str(), edge.kind)) {
            return Err(incompatible());
        }
    }
    let future_adjacency = next_adjacency(new_document);
    let mut future = reachable(&future_adjacency, &[current.as_str()]);
    future.remove(current.as_str());
    future.retain(|node| !completed.contains(node));
    let reverse = reverse_adjacency(new_document);
    let mut past = reachable(&reverse, &[current.as_str()]);
    past.remove(current.as_str());
    past.retain(|node| !completed.contains(node));
    let old_adjacency = next_adjacency(old_document);
    let mut old_future = reachable(&old_adjacency, &[current.as_str()]);
    old_future.remove(current.as_str());
    old_future.retain(|node| !completed.contains(node));
    let old_full_adjacency = full_adjacency(old_document);
    let mut old_all = reachable(&old_full_adjacency, &[current.as_str()]);
    old_all.remove(current.as_str());
    old_all.retain(|node| !completed.contains(node));
    let new_full_adjacency = full_adjacency(new_document);
    let mut new_all = reachable(&new_full_adjacency, &[current.as_str()]);
    new_all.remove(current.as_str());
    new_all.retain(|node| !completed.contains(node));
    let old_ends = end_ids(old_document);
    let new_ends = end_ids(new_document);
    let old_reach_full_raw = reachable(&old_full_adjacency, &[current.as_str()]);
    let old_next_raw = reachable(&old_adjacency, &[current.as_str()]);
    let new_next_raw = reachable(&future_adjacency, &[current.as_str()]);
    let new_full_raw = reachable(&new_full_adjacency, &[current.as_str()]);
    for done in &completed {
        if *done == current.as_str() {
            continue;
        }
        if new_next_raw.contains(done) && !old_next_raw.contains(done) {
            return Err(incompatible());
        }
        if new_full_raw.contains(done) && !old_reach_full_raw.contains(done) {
            return Err(incompatible());
        }
    }
    if old_current.kind == NodeKind::Approval {
        for node in &old_next_raw {
            if *node != current.as_str()
                && !completed.contains(node)
                && !new_next_raw.contains(node)
            {
                return Err(incompatible());
            }
        }
        for node in &old_reach_full_raw {
            if *node != current.as_str()
                && !completed.contains(node)
                && !new_full_raw.contains(node)
            {
                return Err(incompatible());
            }
        }
    }
    for node in &old_document.nodes {
        let id = node.id.as_str();
        if node.kind != NodeKind::Approval || completed.contains(id) || id == current.as_str() {
            continue;
        }
        let kept = new_document.node(id).is_some_and(|new_node| {
            new_node.kind == NodeKind::Approval && new_node.config == node.config
        });
        if !kept {
            return Err(incompatible());
        }
        if old_future.contains(id) && !future.contains(id) {
            return Err(incompatible());
        }
        if old_all.contains(id) && !new_all.contains(id) {
            return Err(incompatible());
        }
        if old_future.contains(id)
            && !reaches_avoiding(old_document, &current, id, false, &old_ends)
            && reaches_avoiding(new_document, &current, id, false, &new_ends)
        {
            return Err(incompatible());
        }
        if old_all.contains(id)
            && !reaches_avoiding(old_document, &current, id, true, &old_ends)
            && reaches_avoiding(new_document, &current, id, true, &new_ends)
        {
            return Err(incompatible());
        }
        let post_next: HashSet<&str> = reachable(&old_adjacency, &[id])
            .into_iter()
            .filter(|node| *node != id)
            .collect();
        if old_future.contains(id)
            && !reaches_avoiding(old_document, &current, id, false, &post_next)
            && reaches_avoiding(new_document, &current, id, false, &post_next)
        {
            return Err(incompatible());
        }
        let post_all: HashSet<&str> = reachable(&old_full_adjacency, &[id])
            .into_iter()
            .filter(|node| *node != id)
            .collect();
        if old_all.contains(id)
            && !reaches_avoiding(old_document, &current, id, true, &post_all)
            && reaches_avoiding(new_document, &current, id, true, &post_all)
        {
            return Err(incompatible());
        }
        for split in &old_document.nodes {
            if split.kind != NodeKind::Split {
                continue;
            }
            let Some(old_join) = split_join(old_document, split.id.as_str()) else {
                continue;
            };
            for entry in next_targets(old_document, split.id.as_str()) {
                if !branch_region(old_document, entry, old_join).contains(id) {
                    continue;
                }
                let old_targets: HashSet<&str> = HashSet::from([old_join]);
                if reaches_avoiding(old_document, entry, id, false, &old_targets) {
                    continue;
                }
                if completed.contains(entry) && !new_full_raw.contains(entry) {
                    continue;
                }
                let new_join = match new_document.node(split.id.as_str()) {
                    Some(node) if node.kind == NodeKind::Split => {
                        split_join(new_document, split.id.as_str())
                    }
                    _ => None,
                };
                let Some(new_join) = new_join else {
                    let mut anchors: Vec<&str> = Vec::new();
                    if new_document.node(entry).is_some() {
                        anchors.push(entry);
                    }
                    for succ in next_targets(old_document, entry) {
                        if succ != id && new_document.node(succ).is_some() {
                            anchors.push(succ);
                        }
                    }
                    if anchors.is_empty() {
                        for pred in pred_ids(old_document, id) {
                            if pred != id && new_document.node(pred).is_some() {
                                anchors.push(pred);
                            }
                        }
                    }
                    for anchor in anchors {
                        if reaches_avoiding(new_document, anchor, id, false, &new_ends) {
                            return Err(incompatible());
                        }
                    }
                    continue;
                };
                let new_targets: HashSet<&str> = HashSet::from([new_join]);
                let mut anchored = false;
                for new_entry in next_targets(new_document, split.id.as_str()) {
                    if !branch_region(new_document, new_entry, new_join).contains(id) {
                        continue;
                    }
                    anchored = true;
                    if completed.contains(new_entry) && !new_full_raw.contains(new_entry) {
                        continue;
                    }
                    if reaches_avoiding(new_document, new_entry, id, false, &new_targets) {
                        return Err(incompatible());
                    }
                }
                if !anchored {
                    for new_entry in next_targets(new_document, split.id.as_str()) {
                        if completed.contains(new_entry) && !new_full_raw.contains(new_entry) {
                            continue;
                        }
                        if reaches_avoiding(new_document, new_entry, id, false, &new_ends) {
                            return Err(incompatible());
                        }
                    }
                }
            }
        }
        for pred in pred_ids(old_document, id) {
            if pred == id || !old_reach_full_raw.contains(pred) {
                continue;
            }
            if new_document.node(pred).is_none() {
                continue;
            }
            if !routes_via_new(&new_full_adjacency, old_document, pred, id) {
                return Err(incompatible());
            }
        }
    }
    for node in &old_document.nodes {
        if node.kind != NodeKind::Subflow {
            continue;
        }
        let id = node.id.as_str();
        if completed.contains(id) || id == current.as_str() {
            if !subflow_pin_matches(old_document, new_document, id) {
                return Err(incompatible());
            }
            continue;
        }
        if old_future.contains(id) {
            continue;
        }
        match new_document.node(id) {
            Some(new_node)
                if new_node.kind == NodeKind::Subflow
                    && subflow_pin_matches(old_document, new_document, id) => {}
            _ => return Err(incompatible()),
        }
    }
    for node in &new_document.nodes {
        if node.kind != NodeKind::Subflow || old_document.node(node.id.as_str()).is_some() {
            continue;
        }
        if !future.contains(node.id.as_str()) {
            return Err(incompatible());
        }
    }
    let loop_ids: HashSet<&str> = resumed
        .loops()
        .iter()
        .map(|entry| entry.loop_id())
        .collect();
    let mut added_approvals: Vec<String> = Vec::new();
    for node in &new_document.nodes {
        let id = node.id.as_str();
        let new_kind = node.kind;
        match old_document.node(id) {
            Some(old_node) => {
                if old_node.kind == new_kind {
                    continue;
                }
                let committed = completed.contains(id) || id == current || loop_ids.contains(id);
                if committed {
                    return Err(incompatible());
                }
                match (old_node.kind, new_kind) {
                    (NodeKind::Task, NodeKind::Approval)
                        if new_all.contains(id) && !past.contains(id) =>
                    {
                        added_approvals.push(id.to_owned());
                    }
                    _ => return Err(incompatible()),
                }
            }
            None => {
                if new_all.contains(id) && !past.contains(id) {
                    if new_kind == NodeKind::Approval {
                        added_approvals.push(id.to_owned());
                    }
                } else if past.contains(id)
                    || (new_kind == NodeKind::Approval && new_full_raw.contains(id))
                {
                    return Err(incompatible());
                }
            }
        }
    }
    added_approvals.sort();
    let plan = MigrationPlan {
        version: SCHEMA_VERSION,
        key: key.to_owned(),
        graph_id: pin.graph_id().to_owned(),
        from_revision,
        to_revision: new_graph_revision,
        from_schema_version: old_document.schema_version,
        to_schema_version: new_document.schema_version,
        scope: resumed.scope().clone(),
        base_revision: resumed.revision(),
        current_node: Some(current),
        steps: resumed.steps().to_vec(),
        loops: resumed.loops().to_vec(),
        added_approvals,
    };
    plan.validate()?;
    Ok(plan)
}

pub fn apply_migration(
    state: &CheckpointState,
    plan: &MigrationPlan,
) -> Result<CheckpointState, BusinessError> {
    plan.validate()?;
    match state.status() {
        CheckpointStatus::Running => return Err(pending()),
        CheckpointStatus::Finished => return Err(terminated()),
        CheckpointStatus::Waiting => {}
    }
    let base = state.resume()?;
    if base.scope() != plan.scope() {
        return Err(scope_mismatch());
    }
    let payload_matches = base.steps() == plan.steps()
        && base.loops() == plan.loops()
        && base.current_node() == plan.current_node();
    let pin = base.pin();
    let already = pin.graph_revision() == plan.to_revision() && pin.graph_id() == plan.graph_id();
    if already {
        let expected = plan.base_revision().checked_add(1).ok_or_else(overflow)?;
        return if base.revision() == expected && payload_matches {
            Ok(base)
        } else {
            Err(revision_conflict())
        };
    }
    if pin.graph_id() != plan.graph_id()
        || pin.graph_revision() != plan.from_revision()
        || pin.graph_schema_version() != plan.from_schema_version()
    {
        return Err(stale_version());
    }
    if base.revision() != plan.base_revision() || !payload_matches {
        return Err(revision_conflict());
    }
    let revision = base.revision().checked_add(1).ok_or_else(overflow)?;
    let encoded = base.encode()?;
    let mut value: serde_json::Value =
        serde_json::from_str(&encoded).map_err(|_| plan_invalid())?;
    let pin_value = value
        .get_mut("pin")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or_else(plan_invalid)?;
    pin_value.insert(
        "graphRevision".to_owned(),
        serde_json::Value::from(plan.to_revision()),
    );
    pin_value.insert(
        "graphSchemaVersion".to_owned(),
        serde_json::Value::from(plan.to_schema_version()),
    );
    let root = value.as_object_mut().ok_or_else(plan_invalid)?;
    root.insert("revision".to_owned(), serde_json::Value::from(revision));
    let text = serde_json::to_string(&value).map_err(|_| plan_invalid())?;
    let migrated = CheckpointState::parse(&text)?;
    if migrated.pin().graph_revision() != plan.to_revision()
        || migrated.pin().graph_schema_version() != plan.to_schema_version()
        || migrated.revision() != revision
        || migrated.steps() != plan.steps()
        || migrated.loops() != plan.loops()
        || migrated.current_node() != plan.current_node()
    {
        return Err(plan_invalid());
    }
    Ok(migrated)
}

#[cfg(test)]
mod tests {
    use super::super::graph_checkpoint::{CheckpointScope, StepArgs};
    use super::super::graph_document::{EdgeKind, GraphEdge, GraphNode};
    use super::*;

    fn node(id: &str, kind: NodeKind) -> GraphNode {
        GraphNode {
            id: id.into(),
            kind,
            label: None,
            config: None,
        }
    }

    fn edge(id: &str, from: &str, to: &str) -> GraphEdge {
        GraphEdge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind: EdgeKind::Next,
            label: None,
            config: None,
        }
    }

    fn back(id: &str, from: &str, to: &str) -> GraphEdge {
        GraphEdge {
            kind: EdgeKind::Back,
            ..edge(id, from, to)
        }
    }

    fn cond(id: &str) -> GraphNode {
        let mut gate = node(id, NodeKind::Condition);
        gate.config = Some(serde_json::json!({ "conditionId": "route-1" }));
        gate
    }

    fn loop_node(id: &str, limit: u32) -> GraphNode {
        let mut gate = node(id, NodeKind::Loop);
        gate.config = Some(serde_json::json!({ "maxIterations": limit }));
        gate
    }

    fn doc(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>) -> GraphDocument {
        GraphDocument::new(nodes, edges).unwrap()
    }

    fn linear() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "e"),
            ],
        )
    }

    fn linear_approval() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "appr"),
                edge("e4", "appr", "e"),
            ],
        )
    }

    fn linear_relaxed() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("appr", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "appr"),
                edge("e4", "appr", "e"),
            ],
        )
    }

    fn scope() -> CheckpointScope {
        CheckpointScope::new("tenant-1", "run-1").unwrap()
    }

    fn linear_state() -> CheckpointState {
        let doc = linear();
        let scope = scope();
        CheckpointState::for_document(scope.clone(), "graph-1", 7, &doc, "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .release_lease(2, &scope, 1)
            .unwrap()
    }

    fn code<T>(result: Result<T, BusinessError>) -> &'static str {
        result.err().unwrap().code
    }

    fn planned() -> (CheckpointState, MigrationPlan) {
        let state = linear_state();
        let plan = plan_migration(&state, &linear(), &linear_approval(), 8, "mig-1").unwrap();
        (state, plan)
    }

    #[test]
    fn compatible_migration_auto_adds_future_approval_and_preserves_work() {
        let (state, plan) = planned();
        assert_eq!(plan.version(), SCHEMA_VERSION);
        assert_eq!(plan.key(), "mig-1");
        assert_eq!(plan.graph_id(), "graph-1");
        assert_eq!(plan.from_revision(), 7);
        assert_eq!(plan.to_revision(), 8);
        assert_eq!(plan.from_schema_version(), 1);
        assert_eq!(plan.to_schema_version(), 1);
        assert_eq!(plan.scope(), &scope());
        assert_eq!(plan.base_revision(), state.revision());
        assert_eq!(plan.current_node(), Some("b"));
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.steps(), state.steps());
        assert!(plan.loops().is_empty());
        let migrated = apply_migration(&state, &plan).unwrap();
        assert_eq!(migrated.pin().graph_id(), "graph-1");
        assert_eq!(migrated.pin().graph_revision(), 8);
        assert_eq!(migrated.pin().graph_schema_version(), 1);
        assert_eq!(migrated.revision(), state.revision() + 1);
        assert_eq!(migrated.status(), CheckpointStatus::Waiting);
        assert_eq!(migrated.current_node(), Some("b"));
        assert_eq!(migrated.steps(), state.steps());
        assert_eq!(migrated.steps()[0].node_id(), "a");
        assert_eq!(migrated.steps()[0].key(), "ka");
        assert_eq!(migrated.steps()[0].output(), "out-a");
        assert!(migrated.loops().is_empty());
        migrated.verify_document(&linear_approval()).unwrap();
    }

    #[test]
    fn future_task_turned_approval_is_auto_added() {
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("c", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "e"),
            ],
        );
        let new = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("c", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "e"),
            ],
        );
        let plan = plan_migration(&linear_state(), &old, &new, 8, "mig-flip").unwrap();
        assert_eq!(plan.added_approvals(), ["c"]);
        assert_eq!(plan.current_node(), Some("b"));
    }

    #[test]
    fn permits_approval_ahead_of_unstarted_step_and_preserves_committed_work() {
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("c", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "e"),
            ],
        );
        let state = approval_route_state(&old);
        assert_eq!(state.current_node(), Some("b"));
        let inserted = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("c", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "appr"),
                edge("e4", "appr", "c"),
                edge("e5", "c", "e"),
            ],
        );
        let plan = plan_migration(&state, &old, &inserted, 8, "mig-ahead").unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.current_node(), Some("b"));
        assert_eq!(plan.steps(), state.steps());
        assert_eq!(plan.steps()[0].output(), "out-a");
        let migrated = apply_migration(&state, &plan).unwrap();
        assert_eq!(migrated.current_node(), Some("b"));
        assert_eq!(migrated.steps(), state.steps());
        migrated.verify_document(&inserted).unwrap();
        let mut completed_changed = inserted.clone();
        completed_changed
            .nodes
            .iter_mut()
            .find(|node| node.id == "a")
            .unwrap()
            .config = Some(serde_json::json!({ "action": "submit", "schemaVersion": 2 }));
        assert_eq!(
            code(plan_migration(&state, &old, &completed_changed, 8, "mig-ahead")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let mut queued_changed = inserted.clone();
        queued_changed
            .nodes
            .iter_mut()
            .find(|node| node.id == "b")
            .unwrap()
            .config = Some(serde_json::json!({ "action": "submit", "schemaVersion": 2 }));
        assert_eq!(
            code(plan_migration(&state, &old, &queued_changed, 8, "mig-ahead")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let ahead_of_queued = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("b", NodeKind::Task),
                node("c", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "appr"),
                edge("e3", "appr", "b"),
                edge("e4", "b", "c"),
                edge("e5", "c", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &ahead_of_queued, 8, "mig-ahead")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_removed_completed_and_current_work_as_unknown() {
        let state = linear_state();
        let without_a = doc(
            vec![
                node("s", NodeKind::Start),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![edge("e1", "s", "b"), edge("e2", "b", "e")],
        );
        assert_eq!(
            code(plan_migration(&state, &linear(), &without_a, 8, "mig-1")),
            "GRAPH_MIGRATION_UNKNOWN_WORK"
        );
        let without_b = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![edge("e1", "s", "a"), edge("e2", "a", "e")],
        );
        assert_eq!(
            code(plan_migration(&state, &linear(), &without_b, 8, "mig-1")),
            "GRAPH_MIGRATION_UNKNOWN_WORK"
        );
    }

    #[test]
    fn denies_kind_changes_on_completed_and_current_steps() {
        let state = linear_state();
        let completed_as_approval = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Approval),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &linear(),
                &completed_as_approval,
                8,
                "mig-1"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let current_as_approval = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &linear(),
                &current_as_approval,
                8,
                "mig-1"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_changed_action_contract_on_executed_step_with_future_approval() {
        let state = linear_state();
        let mut old = linear();
        old.nodes
            .iter_mut()
            .find(|node| node.id == "a")
            .unwrap()
            .config = Some(serde_json::json!({ "action": "submit", "schemaVersion": 1 }));
        let mut unchanged = linear_approval();
        unchanged
            .nodes
            .iter_mut()
            .find(|node| node.id == "a")
            .unwrap()
            .config = Some(serde_json::json!({ "action": "submit", "schemaVersion": 1 }));
        let plan = plan_migration(&state, &old, &unchanged, 8, "mig-contract").unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        let mut changed = linear_approval();
        changed
            .nodes
            .iter_mut()
            .find(|node| node.id == "a")
            .unwrap()
            .config = Some(serde_json::json!({ "action": "submit", "schemaVersion": 2 }));
        assert_eq!(
            code(plan_migration(&state, &old, &changed, 8, "mig-contract")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_changed_config_on_current_step_with_future_approval() {
        let state = linear_state();
        let mut old = linear();
        old.nodes
            .iter_mut()
            .find(|node| node.id == "b")
            .unwrap()
            .config = Some(serde_json::json!({ "action": "submit", "schemaVersion": 1 }));
        let mut unchanged = linear_approval();
        unchanged
            .nodes
            .iter_mut()
            .find(|node| node.id == "b")
            .unwrap()
            .config = Some(serde_json::json!({ "action": "submit", "schemaVersion": 1 }));
        let plan = plan_migration(&state, &old, &unchanged, 8, "mig-current").unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.current_node(), Some("b"));
        let mut changed = linear_approval();
        changed
            .nodes
            .iter_mut()
            .find(|node| node.id == "b")
            .unwrap()
            .config = Some(serde_json::json!({ "action": "submit", "schemaVersion": 2 }));
        assert_eq!(
            code(plan_migration(&state, &old, &changed, 8, "mig-current")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn persisted_released_waiting_rejects_executed_and_pending_action_changes() {
        let released = linear_state();
        assert_eq!(released.status(), CheckpointStatus::Waiting);
        assert_eq!(released.lease_generation(), 1);
        let state = CheckpointState::parse(&released.encode().unwrap()).unwrap();
        assert_eq!(state, released);
        let action = |version: u32| {
            Some(serde_json::json!({ "action": "submit", "schemaVersion": version }))
        };
        let mut old = linear();
        let mut accepted = linear_approval();
        for document in [&mut old, &mut accepted] {
            for node_id in ["a", "b"] {
                document
                    .nodes
                    .iter_mut()
                    .find(|node| node.id == node_id)
                    .unwrap()
                    .config = action(1);
            }
        }
        let plan = plan_migration(&state, &old, &accepted, 8, "mig-released").unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.base_revision(), released.revision());
        let migrated = apply_migration(&state, &plan).unwrap();
        assert_eq!(migrated.status(), CheckpointStatus::Waiting);
        assert_eq!(migrated.revision(), released.revision() + 1);
        assert_eq!(migrated.lease_generation(), released.lease_generation());
        assert_eq!(migrated.current_node(), Some("b"));
        assert_eq!(migrated.steps(), state.steps());
        for node_id in ["a", "b"] {
            let mut changed = accepted.clone();
            changed
                .nodes
                .iter_mut()
                .find(|node| node.id == node_id)
                .unwrap()
                .config = action(2);
            assert_eq!(
                code(plan_migration(&state, &old, &changed, 8, "mig-released")),
                "GRAPH_MIGRATION_INCOMPATIBLE",
                "{node_id}"
            );
        }
    }

    #[test]
    fn released_waiting_loop_successor_preserves_executed_step() {
        let scope = scope();
        let action = |version: u32| {
            Some(serde_json::json!({ "action": "submit", "schemaVersion": version }))
        };
        let mut old = loop_doc(3, false);
        let mut accepted = loop_doc(3, true);
        for document in [&mut old, &mut accepted] {
            document
                .nodes
                .iter_mut()
                .find(|node| node.id == "t")
                .unwrap()
                .config = action(1);
        }
        let leased = CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "t")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap();
        let mut state = leased.add_loop(1, &scope, 1, "l", 3).unwrap();
        state = state
            .advance_loop(state.revision(), &scope, 1, "l", "lk1")
            .unwrap();
        let completed = state
            .complete_step(StepArgs {
                expected_revision: state.revision(),
                scope: &scope,
                lease_generation: 1,
                node_id: "t",
                key: "kt",
                output: "out-t",
                next_node: Some("l"),
            })
            .unwrap();
        let released = completed
            .release_lease(completed.revision(), &scope, completed.lease_generation())
            .unwrap();
        let reacquired = released.acquire_lease(released.revision(), &scope).unwrap();
        let released = reacquired
            .release_lease(reacquired.revision(), &scope, reacquired.lease_generation())
            .unwrap();
        assert_eq!(released.status(), CheckpointStatus::Waiting);
        assert_eq!(released.current_node(), Some("l"));
        assert_eq!(released.lease_generation(), 2);
        let state = CheckpointState::parse(&released.encode().unwrap()).unwrap();
        assert_eq!(state, released);
        let plan = plan_migration(&state, &old, &accepted, 8, "mig-released-loop").unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.current_node(), Some("l"));
        assert_eq!(plan.base_revision(), state.revision());
        assert_eq!(plan.steps(), state.steps());
        assert_eq!(plan.steps()[0].node_id(), "t");
        assert_eq!(plan.steps()[0].key(), "kt");
        assert_eq!(plan.steps()[0].output(), "out-t");
        assert_eq!(plan.loops(), state.loops());
        let migrated = apply_migration(&state, &plan).unwrap();
        assert_eq!(migrated.status(), CheckpointStatus::Waiting);
        assert_eq!(migrated.pin().graph_revision(), 8);
        assert_eq!(migrated.revision(), state.revision() + 1);
        assert_eq!(migrated.lease_generation(), state.lease_generation());
        assert_eq!(migrated.current_node(), Some("l"));
        assert_eq!(migrated.steps(), state.steps());
        assert_eq!(migrated.loops(), state.loops());
        migrated.verify_document(&accepted).unwrap();
        let mut changed = accepted.clone();
        changed
            .nodes
            .iter_mut()
            .find(|node| node.id == "t")
            .unwrap()
            .config = action(2);
        assert_eq!(
            code(plan_migration(&state, &old, &changed, 8, "mig-released-loop")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_substituting_completed_loop_body_back_edge() {
        let state = loop_state(1);
        assert_eq!(state.current_node(), Some("l"));
        let rewired = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("t", NodeKind::Task),
                loop_node("l", 3),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "t"),
                edge("e3", "t", "x"),
                back("e4", "x", "l"),
                edge("e5", "c", "l"),
                edge("e6", "l", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &loop_doc(3, false),
                &rewired,
                8,
                "mig-loop-back"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let plan = plan_migration(&state, &loop_doc(3, false), &loop_doc(3, false), 8, "mig-loop-back")
            .unwrap();
        assert_eq!(plan.current_node(), Some("l"));
        assert_eq!(plan.steps()[0].node_id(), "t");
    }

    #[test]
    fn denies_future_and_past_approval_relaxed_to_task() {
        let state = linear_state();
        assert_eq!(
            code(plan_migration(
                &state,
                &linear_approval(),
                &linear_relaxed(),
                8,
                "mig-relax"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let past_approval = doc(
            vec![
                node("s", NodeKind::Start),
                node("appr", NodeKind::Approval),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "appr"),
                edge("e2", "appr", "a"),
                edge("e3", "a", "b"),
                edge("e4", "b", "e"),
            ],
        );
        let relaxed_past = doc(
            vec![
                node("s", NodeKind::Start),
                node("appr", NodeKind::Task),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "appr"),
                edge("e2", "appr", "a"),
                edge("e3", "a", "b"),
                edge("e4", "b", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &past_approval,
                &relaxed_past,
                8,
                "mig-relax"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let added = plan_migration(&state, &linear(), &linear_approval(), 8, "mig-add").unwrap();
        assert_eq!(added.added_approvals(), ["appr"]);
    }

    #[test]
    fn denies_changed_config_on_pending_approval() {
        let state = linear_state();
        let mut old = linear_approval();
        old.nodes
            .iter_mut()
            .find(|node| node.id == "appr")
            .unwrap()
            .config = Some(serde_json::json!({ "approver": "lead", "quorum": 1 }));
        let unchanged = plan_migration(&state, &old, &old.clone(), 8, "mig-appr-cfg").unwrap();
        assert!(unchanged.added_approvals().is_empty());
        let mut changed = old.clone();
        changed
            .nodes
            .iter_mut()
            .find(|node| node.id == "appr")
            .unwrap()
            .config = Some(serde_json::json!({ "approver": "lead", "quorum": 2 }));
        assert_eq!(
            code(plan_migration(&state, &old, &changed, 8, "mig-appr-cfg")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_approval_relaxed_on_current_and_completed_work() {
        let scope = scope();
        let old = linear_approval();
        let state = CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope,
                lease_generation: 1,
                node_id: "b",
                key: "kb",
                output: "out-b",
                next_node: Some("appr"),
            })
            .unwrap()
            .release_lease(3, &scope, 1)
            .unwrap();
        assert_eq!(
            code(plan_migration(
                &state,
                &old,
                &linear_relaxed(),
                8,
                "mig-relax"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let state = CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope,
                lease_generation: 1,
                node_id: "b",
                key: "kb",
                output: "out-b",
                next_node: Some("appr"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 3,
                scope: &scope,
                lease_generation: 1,
                node_id: "appr",
                key: "kap",
                output: "out-appr",
                next_node: Some("e"),
            })
            .unwrap()
            .release_lease(4, &scope, 1)
            .unwrap();
        assert_eq!(
            code(plan_migration(
                &state,
                &old,
                &linear_relaxed(),
                8,
                "mig-relax"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn protects_pending_approval_scope_when_inserting_future_steps() {
        let scope = scope();
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "appr"),
                edge("e3", "appr", "x"),
                edge("e4", "x", "e"),
            ],
        );
        let state = CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("appr"),
            })
            .unwrap()
            .release_lease(2, &scope, 1)
            .unwrap();
        assert_eq!(state.current_node(), Some("appr"));
        let inserted_kept = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("n", NodeKind::Task),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "appr"),
                edge("e3", "appr", "n"),
                edge("e4", "n", "x"),
                edge("e5", "x", "e"),
            ],
        );
        let plan = plan_migration(&state, &old, &inserted_kept, 8, "mig-pending-scope").unwrap();
        assert!(plan.added_approvals().is_empty());
        assert_eq!(plan.current_node(), Some("appr"));
        let inserted_dropped = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("n", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "appr"),
                edge("e3", "appr", "n"),
                edge("e4", "n", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &old,
                &inserted_dropped,
                8,
                "mig-pending-scope"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_future_approval_removal_and_disconnection() {
        let state = linear_state();
        assert_eq!(
            code(plan_migration(
                &state,
                &linear_approval(),
                &linear(),
                8,
                "mig-rm"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let disconnected = doc(
            vec![
                node("s", NodeKind::Start),
                node("appr", NodeKind::Approval),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "appr"),
                edge("e2", "appr", "a"),
                edge("e3", "a", "b"),
                edge("e4", "b", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &linear_approval(),
                &disconnected,
                8,
                "mig-dc"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_skip_edge_bypassing_future_approval() {
        let state = linear_state();
        let skipped = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                cond("c"),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "appr"),
                edge("e5", "c", "e"),
                edge("e6", "appr", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &linear_approval(),
                &skipped,
                8,
                "mig-skip"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let converging = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                cond("c"),
                node("y", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "appr"),
                edge("e5", "c", "y"),
                edge("e6", "y", "appr"),
                edge("e7", "appr", "e"),
            ],
        );
        let rerouted = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                cond("c"),
                node("y", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "appr"),
                edge("e5", "c", "y"),
                edge("e6", "y", "e"),
                edge("e7", "appr", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &converging,
                &rerouted,
                8,
                "mig-skip"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn permits_future_insertions_around_existing_approval() {
        let state = linear_state();
        let same = plan_migration(
            &state,
            &linear_approval(),
            &linear_approval(),
            8,
            "mig-same",
        )
        .unwrap();
        assert!(same.added_approvals().is_empty());
        let before = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "x"),
                edge("e4", "x", "appr"),
                edge("e5", "appr", "e"),
            ],
        );
        let plan = plan_migration(&state, &linear_approval(), &before, 8, "mig-before").unwrap();
        assert!(plan.added_approvals().is_empty());
        let after = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "appr"),
                edge("e4", "appr", "x"),
                edge("e5", "x", "e"),
            ],
        );
        let plan = plan_migration(&state, &linear_approval(), &after, 8, "mig-after").unwrap();
        assert!(plan.added_approvals().is_empty());
        let added = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("appr2", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "appr"),
                edge("e4", "appr", "appr2"),
                edge("e5", "appr2", "e"),
            ],
        );
        let plan = plan_migration(&state, &linear_approval(), &added, 8, "mig-added").unwrap();
        assert_eq!(plan.added_approvals(), ["appr2"]);
    }

    #[test]
    fn denies_retroactive_insertions_before_the_current_step() {
        let state = linear_state();
        let past_approval = doc(
            vec![
                node("s", NodeKind::Start),
                node("appr", NodeKind::Approval),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "appr"),
                edge("e2", "appr", "a"),
                edge("e3", "a", "b"),
                edge("e4", "b", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &linear(),
                &past_approval,
                8,
                "mig-1"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let past_task = doc(
            vec![
                node("s", NodeKind::Start),
                node("z", NodeKind::Task),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "z"),
                edge("e2", "z", "a"),
                edge("e3", "a", "b"),
                edge("e4", "b", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &linear(), &past_task, 8, "mig-1")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_stale_target_revisions_and_invalid_keys() {
        let state = linear_state();
        for revision in [7, 3, 0] {
            assert_eq!(
                code(plan_migration(
                    &state,
                    &linear(),
                    &linear_approval(),
                    revision,
                    "mig-1"
                )),
                "GRAPH_MIGRATION_STALE_VERSION",
                "{revision}"
            );
        }
        for key in ["", "has space", "tab\tkey"] {
            assert_eq!(
                code(plan_migration(
                    &state,
                    &linear(),
                    &linear_approval(),
                    8,
                    key
                )),
                "GRAPH_MIGRATION_INPUT_INVALID",
                "{key:?}"
            );
        }
        let mut tampered = linear_approval();
        tampered.schema_version = 2;
        assert_eq!(
            code(plan_migration(&state, &linear(), &tampered, 8, "mig-1")),
            "GRAPH_VERSION_UNSUPPORTED"
        );
    }

    #[test]
    fn denies_pending_and_finished_checkpoints() {
        let scope = scope();
        let running = CheckpointState::for_document(scope.clone(), "graph-1", 7, &linear(), "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap();
        assert_eq!(
            code(plan_migration(
                &running,
                &linear(),
                &linear_approval(),
                8,
                "mig-1"
            )),
            "GRAPH_MIGRATION_PENDING"
        );
        let (_, plan) = planned();
        assert_eq!(
            code(apply_migration(&running, &plan)),
            "GRAPH_MIGRATION_PENDING"
        );
        let finished = running.finish(1, &scope, 1, "kf").unwrap();
        assert_eq!(
            code(plan_migration(
                &finished,
                &linear(),
                &linear_approval(),
                8,
                "mig-1"
            )),
            "GRAPH_MIGRATION_TERMINATED"
        );
        assert_eq!(
            code(apply_migration(&finished, &plan)),
            "GRAPH_MIGRATION_TERMINATED"
        );
    }

    fn loop_doc(limit: u32, approval: bool) -> GraphDocument {
        let mut gate = node("c", NodeKind::Condition);
        gate.config = Some(serde_json::json!({ "conditionId": "route-1" }));
        let mut iteration = node("l", NodeKind::Loop);
        iteration.config = Some(serde_json::json!({ "maxIterations": limit }));
        let (nodes, edges) = if approval {
            (
                vec![
                    node("s", NodeKind::Start),
                    gate,
                    node("t", NodeKind::Task),
                    iteration,
                    node("appr", NodeKind::Approval),
                    node("e", NodeKind::End),
                ],
                vec![
                    edge("e1", "s", "c"),
                    edge("e2", "c", "t"),
                    back("e3", "t", "l"),
                    edge("e4", "c", "l"),
                    edge("e5", "l", "appr"),
                    edge("e6", "appr", "e"),
                ],
            )
        } else {
            (
                vec![
                    node("s", NodeKind::Start),
                    gate,
                    node("t", NodeKind::Task),
                    iteration,
                    node("e", NodeKind::End),
                ],
                vec![
                    edge("e1", "s", "c"),
                    edge("e2", "c", "t"),
                    back("e3", "t", "l"),
                    edge("e4", "c", "l"),
                    edge("e5", "l", "e"),
                ],
            )
        };
        doc(nodes, edges)
    }

    fn loop_state(advances: u32) -> CheckpointState {
        let scope = scope();
        let mut state =
            CheckpointState::for_document(scope.clone(), "graph-1", 7, &loop_doc(3, false), "t")
                .unwrap()
                .acquire_lease(0, &scope)
                .unwrap()
                .add_loop(1, &scope, 1, "l", 3)
                .unwrap();
        for index in 0..advances {
            let key = format!("lk{}", index + 1);
            state = state
                .advance_loop(state.revision(), &scope, 1, "l", &key)
                .unwrap();
        }
        let completed = state
            .complete_step(StepArgs {
                expected_revision: state.revision(),
                scope: &scope,
                lease_generation: 1,
                node_id: "t",
                key: "kt",
                output: "out-t",
                next_node: Some("l"),
            })
            .unwrap();
        let revision = completed.revision();
        completed.release_lease(revision, &scope, 1).unwrap()
    }

    #[test]
    fn preserves_loop_state_and_adds_approval_after_the_loop() {
        let state = loop_state(1);
        let plan = plan_migration(
            &state,
            &loop_doc(3, false),
            &loop_doc(3, true),
            8,
            "mig-loop",
        )
        .unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.current_node(), Some("l"));
        assert_eq!(plan.loops(), state.loops());
        assert_eq!(plan.loops()[0].loop_id(), "l");
        assert_eq!(plan.loops()[0].iteration(), 1);
        assert_eq!(plan.loops()[0].limit(), 3);
        let migrated = apply_migration(&state, &plan).unwrap();
        assert_eq!(migrated.loops(), state.loops());
        assert_eq!(migrated.steps(), state.steps());
        assert_eq!(migrated.current_node(), Some("l"));
        assert_eq!(migrated.pin().graph_revision(), 8);
    }

    #[test]
    fn adds_approval_after_loop_when_current_is_in_loop_body() {
        let scope = scope();
        let leased =
            CheckpointState::for_document(scope.clone(), "graph-1", 7, &loop_doc(3, false), "t")
                .unwrap()
                .acquire_lease(0, &scope)
                .unwrap();
        let state = leased
            .release_lease(leased.revision(), &scope, leased.lease_generation())
            .unwrap();
        assert_eq!(state.current_node(), Some("t"));
        let plan = plan_migration(
            &state,
            &loop_doc(3, false),
            &loop_doc(3, true),
            8,
            "mig-loop-body",
        )
        .unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.current_node(), Some("t"));
        assert_eq!(plan.steps(), state.steps());
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("t", NodeKind::Task),
                loop_node("l", 3),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "t"),
                back("e3", "t", "l"),
                edge("e4", "c", "l"),
                edge("e5", "l", "x"),
                edge("e6", "x", "e"),
            ],
        );
        let flipped = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("t", NodeKind::Task),
                loop_node("l", 3),
                node("x", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "t"),
                back("e3", "t", "l"),
                edge("e4", "c", "l"),
                edge("e5", "l", "x"),
                edge("e6", "x", "e"),
            ],
        );
        let leased =
            CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "t")
                .unwrap()
                .acquire_lease(0, &scope)
                .unwrap();
        let state = leased
            .release_lease(leased.revision(), &scope, leased.lease_generation())
            .unwrap();
        let plan = plan_migration(&state, &old, &flipped, 8, "mig-loop-body-flip").unwrap();
        assert_eq!(plan.added_approvals(), ["x"]);
        assert_eq!(plan.current_node(), Some("t"));
        assert_eq!(plan.steps(), state.steps());
    }

    fn loop_body_state() -> CheckpointState {
        let scope = scope();
        let leased =
            CheckpointState::for_document(scope.clone(), "graph-1", 7, &loop_doc(3, true), "t")
                .unwrap()
                .acquire_lease(0, &scope)
                .unwrap();
        leased
            .release_lease(leased.revision(), &scope, leased.lease_generation())
            .unwrap()
    }

    #[test]
    fn denies_loop_body_approval_disconnection_and_skip() {
        let state = loop_body_state();
        let disconnected = doc(
            vec![
                node("s", NodeKind::Start),
                node("appr", NodeKind::Approval),
                cond("c"),
                node("t", NodeKind::Task),
                loop_node("l", 3),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "appr"),
                edge("e2", "appr", "c"),
                edge("e3", "c", "t"),
                back("e4", "t", "l"),
                edge("e5", "c", "l"),
                edge("e6", "l", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &loop_doc(3, true),
                &disconnected,
                8,
                "mig-loop-dc"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let skipped = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("t", NodeKind::Task),
                loop_node("l", 3),
                cond("x"),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "t"),
                back("e3", "t", "l"),
                edge("e4", "c", "l"),
                edge("e5", "l", "x"),
                edge("e6", "x", "appr"),
                edge("e7", "x", "e"),
                edge("e8", "appr", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &loop_doc(3, true),
                &skipped,
                8,
                "mig-loop-skip"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn permits_loop_insertions_around_existing_approval() {
        let state = loop_body_state();
        let before = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("t", NodeKind::Task),
                loop_node("l", 3),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "t"),
                back("e3", "t", "l"),
                edge("e4", "c", "l"),
                edge("e5", "l", "x"),
                edge("e6", "x", "appr"),
                edge("e7", "appr", "e"),
            ],
        );
        let plan =
            plan_migration(&state, &loop_doc(3, true), &before, 8, "mig-loop-before").unwrap();
        assert!(plan.added_approvals().is_empty());
        let after = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("t", NodeKind::Task),
                loop_node("l", 3),
                node("appr", NodeKind::Approval),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "t"),
                back("e3", "t", "l"),
                edge("e4", "c", "l"),
                edge("e5", "l", "appr"),
                edge("e6", "appr", "x"),
                edge("e7", "x", "e"),
            ],
        );
        let plan = plan_migration(&state, &loop_doc(3, true), &after, 8, "mig-loop-after").unwrap();
        assert!(plan.added_approvals().is_empty());
    }

    #[test]
    fn denies_loop_budget_shrunk_below_spent_iterations() {
        let state = loop_state(2);
        assert_eq!(
            code(plan_migration(
                &state,
                &loop_doc(3, false),
                &loop_doc(1, true),
                8,
                "mig-loop"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_loop_state_unknown_to_either_document() {
        let scope = scope();
        let state = CheckpointState::for_document(scope.clone(), "graph-1", 7, &linear(), "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .add_loop(1, &scope, 1, "ghost", 3)
            .unwrap()
            .release_lease(2, &scope, 1)
            .unwrap();
        assert_eq!(
            code(plan_migration(
                &state,
                &linear(),
                &linear_approval(),
                8,
                "mig-1"
            )),
            "GRAPH_MIGRATION_UNKNOWN_WORK"
        );
    }

    fn branch_doc(rewired: bool) -> GraphDocument {
        let mut gate = node("c", NodeKind::Condition);
        gate.config = Some(serde_json::json!({ "conditionId": "route-1" }));
        if rewired {
            doc(
                vec![
                    node("s", NodeKind::Start),
                    gate,
                    node("x", NodeKind::Task),
                    node("y", NodeKind::Task),
                    node("z", NodeKind::Task),
                    node("e", NodeKind::End),
                ],
                vec![
                    edge("e1", "s", "c"),
                    edge("e2", "c", "y"),
                    edge("e3", "c", "z"),
                    edge("e4", "y", "x"),
                    edge("e5", "x", "e"),
                    edge("e6", "z", "e"),
                ],
            )
        } else {
            doc(
                vec![
                    node("s", NodeKind::Start),
                    gate,
                    node("x", NodeKind::Task),
                    node("y", NodeKind::Task),
                    node("e", NodeKind::End),
                ],
                vec![
                    edge("e1", "s", "c"),
                    edge("e2", "c", "x"),
                    edge("e3", "c", "y"),
                    edge("e4", "x", "e"),
                    edge("e5", "y", "e"),
                ],
            )
        }
    }

    fn branch_state() -> CheckpointState {
        let scope = scope();
        CheckpointState::for_document(scope.clone(), "graph-1", 7, &branch_doc(false), "c")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "c",
                key: "kc",
                output: "out-c",
                next_node: Some("x"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope,
                lease_generation: 1,
                node_id: "x",
                key: "kx",
                output: "out-x",
                next_node: Some("e"),
            })
            .unwrap()
            .release_lease(3, &scope, 1)
            .unwrap()
    }

    #[test]
    fn denies_rewiring_of_an_already_taken_branch() {
        let state = branch_state();
        assert_eq!(
            code(plan_migration(
                &state,
                &branch_doc(false),
                &branch_doc(true),
                8,
                "mig-branch"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let plan = plan_migration(
            &state,
            &branch_doc(false),
            &branch_doc(false),
            8,
            "mig-branch",
        )
        .unwrap();
        assert!(plan.added_approvals().is_empty());
        assert_eq!(plan.steps().len(), 2);
        assert_eq!(plan.current_node(), Some("e"));
    }

    #[test]
    fn apply_denies_stale_pin_scope_and_revision() {
        let (_, plan) = planned();
        let scope = scope();
        let fresh =
            CheckpointState::for_document(scope.clone(), "graph-1", 7, &linear(), "a").unwrap();
        assert_eq!(
            code(apply_migration(&fresh, &plan)),
            "GRAPH_MIGRATION_REVISION_CONFLICT"
        );
        let foreign_graph =
            CheckpointState::for_document(scope.clone(), "graph-2", 7, &linear(), "a")
                .unwrap()
                .acquire_lease(0, &scope)
                .unwrap()
                .complete_step(StepArgs {
                    expected_revision: 1,
                    scope: &scope,
                    lease_generation: 1,
                    node_id: "a",
                    key: "ka",
                    output: "out-a",
                    next_node: Some("b"),
                })
                .unwrap()
                .release_lease(2, &scope, 1)
                .unwrap();
        assert_eq!(
            code(apply_migration(&foreign_graph, &plan)),
            "GRAPH_MIGRATION_STALE_VERSION"
        );
        let foreign_scope = CheckpointScope::new("tenant-2", "run-1").unwrap();
        let wrong_tenant =
            CheckpointState::for_document(foreign_scope.clone(), "graph-1", 7, &linear(), "a")
                .unwrap()
                .acquire_lease(0, &foreign_scope)
                .unwrap()
                .complete_step(StepArgs {
                    expected_revision: 1,
                    scope: &foreign_scope,
                    lease_generation: 1,
                    node_id: "a",
                    key: "ka",
                    output: "out-a",
                    next_node: Some("b"),
                })
                .unwrap()
                .release_lease(2, &foreign_scope, 1)
                .unwrap();
        assert_eq!(
            code(apply_migration(&wrong_tenant, &plan)),
            "GRAPH_MIGRATION_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn replay_is_idempotent_until_the_checkpoint_advances() {
        let (state, plan) = planned();
        let migrated = apply_migration(&state, &plan).unwrap();
        let replayed = apply_migration(&migrated, &plan).unwrap();
        assert_eq!(replayed, migrated);
        assert_eq!(replayed.revision(), migrated.revision());
        let scope = scope();
        let revision = migrated.revision();
        let leased = migrated.acquire_lease(revision, &scope).unwrap();
        let generation = leased.lease_generation();
        let advanced = leased
            .complete_step(StepArgs {
                expected_revision: revision + 1,
                scope: &scope,
                lease_generation: generation,
                node_id: "b",
                key: "kb",
                output: "out-b",
                next_node: Some("appr"),
            })
            .unwrap()
            .release_lease(revision + 2, &scope, generation)
            .unwrap();
        assert_eq!(
            code(apply_migration(&advanced, &plan)),
            "GRAPH_MIGRATION_REVISION_CONFLICT"
        );
    }

    #[test]
    fn plan_round_trips_and_forged_plans_are_rejected() {
        let (_, plan) = planned();
        let encoded = plan.encode().unwrap();
        assert_eq!(MigrationPlan::parse(&encoded).unwrap(), plan);
        let bad_version = encoded.replace("\"version\":1", "\"version\":99");
        assert_eq!(
            code(MigrationPlan::parse(&bad_version)),
            "GRAPH_VERSION_UNSUPPORTED"
        );
        let extra = encoded.replacen('{', "{\"extra\":true,", 1);
        assert_eq!(
            code(MigrationPlan::parse(&extra)),
            "GRAPH_MIGRATION_PLAN_INVALID"
        );
        let wrong_direction = encoded.replace("\"toRevision\":8", "\"toRevision\":7");
        assert_eq!(
            code(MigrationPlan::parse(&wrong_direction)),
            "GRAPH_MIGRATION_PLAN_INVALID"
        );
    }

    #[test]
    fn forged_added_approval_on_started_step_is_rejected() {
        let (_, plan) = planned();
        let encoded = plan.encode().unwrap();
        assert_eq!(MigrationPlan::parse(&encoded).unwrap(), plan);
        for started in ["a", "b"] {
            let forged = encoded.replacen(
                "\"addedApprovals\":[\"appr\"]",
                &format!("\"addedApprovals\":[\"{started}\"]"),
                1,
            );
            assert_ne!(forged, encoded, "{started}");
            assert_eq!(
                code(MigrationPlan::parse(&forged)),
                "GRAPH_MIGRATION_PLAN_INVALID",
                "{started}"
            );
        }
        let scope = scope();
        let leased =
            CheckpointState::for_document(scope.clone(), "graph-1", 7, &loop_doc(3, false), "t")
                .unwrap()
                .acquire_lease(0, &scope)
                .unwrap();
        let state = leased
            .add_loop(1, &scope, 1, "l", 3)
            .unwrap()
            .advance_loop(2, &scope, 1, "l", "lk1")
            .unwrap()
            .release_lease(3, &scope, 1)
            .unwrap();
        assert_eq!(state.current_node(), Some("t"));
        assert!(state.steps().is_empty());
        let plan =
            plan_migration(&state, &loop_doc(3, false), &loop_doc(3, true), 8, "mig-loop-f")
                .unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        let forged = plan
            .encode()
            .unwrap()
            .replacen("\"addedApprovals\":[\"appr\"]", "\"addedApprovals\":[\"l\"]", 1);
        assert_eq!(
            code(MigrationPlan::parse(&forged)),
            "GRAPH_MIGRATION_PLAN_INVALID"
        );
    }

    fn split_node(id: &str, join: &str) -> GraphNode {
        let mut gate = node(id, NodeKind::Split);
        gate.config = Some(serde_json::json!({ "join": join }));
        gate
    }

    fn parallel_old() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                split_node("sp", "j"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sp"),
                edge("e2", "sp", "a"),
                edge("e3", "sp", "b"),
                edge("e4", "a", "j"),
                edge("e5", "b", "j"),
                edge("e6", "j", "appr"),
                edge("e7", "appr", "e"),
            ],
        )
    }

    fn parallel_state() -> CheckpointState {
        let scope = scope();
        CheckpointState::for_document(scope.clone(), "graph-1", 7, &parallel_old(), "s")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "s",
                key: "ks",
                output: "out-s",
                next_node: Some("sp"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope,
                lease_generation: 1,
                node_id: "sp",
                key: "ksp",
                output: "out-sp",
                next_node: Some("a"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 3,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .release_lease(4, &scope, 1)
            .unwrap()
    }

    fn parallel_branch_changed() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                split_node("sp", "j"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("c", NodeKind::Task),
                node("j", NodeKind::Join),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sp"),
                edge("e2", "sp", "a"),
                edge("e9", "sp", "c"),
                edge("e4", "a", "b"),
                edge("e5", "b", "j"),
                edge("e8", "c", "j"),
                edge("e6", "j", "appr"),
                edge("e7", "appr", "e"),
            ],
        )
    }

    #[test]
    fn denies_executed_split_branch_and_join_changes_but_preserves_safe_paths() {
        let state = parallel_state();
        let same = plan_migration(&state, &parallel_old(), &parallel_old(), 8, "mig-par").unwrap();
        assert!(same.added_approvals().is_empty());
        assert_eq!(same.steps(), state.steps());
        assert_eq!(same.current_node(), Some("b"));
        let migrated = apply_migration(&state, &same).unwrap();
        assert_eq!(migrated.steps(), state.steps());
        migrated.verify_document(&parallel_old()).unwrap();
        assert_eq!(
            code(plan_migration(
                &state,
                &parallel_old(),
                &parallel_branch_changed(),
                8,
                "mig-par"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let join_changed = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("sp", "j2"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j2", NodeKind::Join),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sp"),
                edge("e2", "sp", "a"),
                edge("e3", "sp", "b"),
                edge("e4", "a", "j2"),
                edge("e5", "b", "j2"),
                edge("e6", "j2", "appr"),
                edge("e7", "appr", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &parallel_old(),
                &join_changed,
                8,
                "mig-par"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let approval_in_branch = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("sp", "j"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("appr2", NodeKind::Approval),
                node("j", NodeKind::Join),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sp"),
                edge("e2", "sp", "a"),
                edge("e3", "sp", "b"),
                edge("e4", "a", "j"),
                edge("e5", "b", "appr2"),
                edge("e8", "appr2", "j"),
                edge("e6", "j", "appr"),
                edge("e7", "appr", "e"),
            ],
        );
        let plan =
            plan_migration(&state, &parallel_old(), &approval_in_branch, 8, "mig-par").unwrap();
        assert_eq!(plan.added_approvals(), ["appr2"]);
        assert_eq!(plan.steps(), state.steps());
    }

    #[test]
    fn denies_current_split_topology_change_and_future_split_insertion_only() {
        let scope = scope();
        let at_split =
            CheckpointState::for_document(scope.clone(), "graph-1", 7, &parallel_old(), "s")
                .unwrap()
                .acquire_lease(0, &scope)
                .unwrap()
                .complete_step(StepArgs {
                    expected_revision: 1,
                    scope: &scope,
                    lease_generation: 1,
                    node_id: "s",
                    key: "ks",
                    output: "out-s",
                    next_node: Some("sp"),
                })
                .unwrap()
                .release_lease(2, &scope, 1)
                .unwrap();
        assert_eq!(
            code(plan_migration(
                &at_split,
                &parallel_old(),
                &parallel_branch_changed(),
                8,
                "mig-par"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let future_split = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j"),
                node("x", NodeKind::Task),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "x"),
                edge("e5", "sp", "y"),
                edge("e6", "x", "j"),
                edge("e7", "y", "j"),
                edge("e8", "j", "appr"),
                edge("e9", "appr", "e"),
            ],
        );
        let plan = plan_migration(
            &linear_state(),
            &linear(),
            &future_split,
            8,
            "mig-future-par",
        )
        .unwrap();
        assert_eq!(plan.added_approvals(), ["appr"]);
        assert_eq!(plan.current_node(), Some("b"));
    }

    fn subflow_node(id: &str, workflow: &str, version: u32, digest: char) -> GraphNode {
        let mut gate = node(id, NodeKind::Subflow);
        gate.config = Some(serde_json::json!({
            "workflowId": workflow,
            "version": version,
            "digest": digest.to_string().repeat(64),
        }));
        gate
    }

    fn subflow_doc(workflow: &str, version: u32, digest: char, approval: bool) -> GraphDocument {
        let mut nodes = vec![
            node("s", NodeKind::Start),
            node("a", NodeKind::Task),
            subflow_node("sf", workflow, version, digest),
            node("b", NodeKind::Task),
        ];
        let mut edges = vec![
            edge("e1", "s", "a"),
            edge("e2", "a", "sf"),
            edge("e3", "sf", "b"),
        ];
        if approval {
            nodes.push(node("appr", NodeKind::Approval));
            edges.push(edge("e4", "b", "appr"));
            edges.push(edge("e5", "appr", "e"));
        } else {
            edges.push(edge("e4", "b", "e"));
        }
        nodes.push(node("e", NodeKind::End));
        doc(nodes, edges)
    }

    fn subflow_completed_state() -> CheckpointState {
        let scope = scope();
        CheckpointState::for_document(
            scope.clone(),
            "graph-1",
            7,
            &subflow_doc("w-child", 1, '0', false),
            "a",
        )
        .unwrap()
        .acquire_lease(0, &scope)
        .unwrap()
        .complete_step(StepArgs {
            expected_revision: 1,
            scope: &scope,
            lease_generation: 1,
            node_id: "a",
            key: "ka",
            output: "out-a",
            next_node: Some("sf"),
        })
        .unwrap()
        .complete_step(StepArgs {
            expected_revision: 2,
            scope: &scope,
            lease_generation: 1,
            node_id: "sf",
            key: "ksf",
            output: "out-sf",
            next_node: Some("b"),
        })
        .unwrap()
        .release_lease(3, &scope, 1)
        .unwrap()
    }

    fn subflow_current_state() -> CheckpointState {
        let scope = scope();
        CheckpointState::for_document(
            scope.clone(),
            "graph-1",
            7,
            &subflow_doc("w-child", 1, '0', false),
            "a",
        )
        .unwrap()
        .acquire_lease(0, &scope)
        .unwrap()
        .complete_step(StepArgs {
            expected_revision: 1,
            scope: &scope,
            lease_generation: 1,
            node_id: "a",
            key: "ka",
            output: "out-a",
            next_node: Some("sf"),
        })
        .unwrap()
        .release_lease(2, &scope, 1)
        .unwrap()
    }

    #[test]
    fn denies_changed_child_reference_on_completed_and_current_subflow() {
        let completed = subflow_completed_state();
        let unchanged = plan_migration(
            &completed,
            &subflow_doc("w-child", 1, '0', false),
            &subflow_doc("w-child", 1, '0', true),
            8,
            "mig-subflow",
        )
        .unwrap();
        assert_eq!(unchanged.added_approvals(), ["appr"]);
        assert_eq!(unchanged.current_node(), Some("b"));
        assert_eq!(unchanged.steps(), completed.steps());
        for changed in [
            subflow_doc("w-other", 1, '0', false),
            subflow_doc("w-child", 2, '0', false),
            subflow_doc("w-child", 1, '1', false),
        ] {
            assert_eq!(
                code(plan_migration(
                    &completed,
                    &subflow_doc("w-child", 1, '0', false),
                    &changed,
                    8,
                    "mig-subflow"
                )),
                "GRAPH_MIGRATION_INCOMPATIBLE"
            );
        }
        let current = subflow_current_state();
        let unchanged_current = plan_migration(
            &current,
            &subflow_doc("w-child", 1, '0', false),
            &subflow_doc("w-child", 1, '0', true),
            8,
            "mig-subflow",
        )
        .unwrap();
        assert_eq!(unchanged_current.current_node(), Some("sf"));
        assert_eq!(
            code(plan_migration(
                &current,
                &subflow_doc("w-child", 1, '0', false),
                &subflow_doc("w-child", 1, '1', false),
                8,
                "mig-subflow"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_changed_child_reference_on_unresolved_subflow_frame() {
        let scope = scope();
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("b", NodeKind::Task),
                subflow_node("sf", "w-child", 1, '0'),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "b"),
                edge("e3", "c", "sf"),
                edge("e4", "b", "e"),
                edge("e5", "sf", "e"),
            ],
        );
        let state = CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "c")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "c",
                key: "kc",
                output: "out-c",
                next_node: Some("b"),
            })
            .unwrap()
            .release_lease(2, &scope, 1)
            .unwrap();
        let unchanged = plan_migration(&state, &old, &old.clone(), 8, "mig-subflow").unwrap();
        assert_eq!(unchanged.steps(), state.steps());
        assert_eq!(unchanged.current_node(), Some("b"));
        let changed = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("b", NodeKind::Task),
                subflow_node("sf", "w-child", 1, '1'),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "b"),
                edge("e3", "c", "sf"),
                edge("e4", "b", "e"),
                edge("e5", "sf", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &changed, 8, "mig-subflow")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let sibling = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("b", NodeKind::Task),
                subflow_node("sf", "w-child", 1, '0'),
                subflow_node("sf2", "w-child", 1, '0'),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "b"),
                edge("e3", "c", "sf"),
                edge("e4", "c", "sf2"),
                edge("e5", "b", "e"),
                edge("e6", "sf", "e"),
                edge("e7", "sf2", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &sibling, 8, "mig-subflow")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn permits_safe_future_subflow_nodes() {
        let state = linear_state();
        let future_old = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                subflow_node("sf", "w-child", 1, '0'),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sf"),
                edge("e4", "sf", "e"),
            ],
        );
        let future_new = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                subflow_node("sf", "w-other", 2, '1'),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sf"),
                edge("e4", "sf", "e"),
            ],
        );
        let plan = plan_migration(&state, &future_old, &future_new, 8, "mig-subflow").unwrap();
        assert_eq!(plan.current_node(), Some("b"));
        assert_eq!(plan.steps(), state.steps());
        assert!(plan.added_approvals().is_empty());
        let inserted = plan_migration(&state, &linear(), &future_old, 8, "mig-subflow").unwrap();
        assert_eq!(inserted.current_node(), Some("b"));
        assert!(inserted.added_approvals().is_empty());
        let past_new = doc(
            vec![
                node("s", NodeKind::Start),
                subflow_node("sf", "w-child", 1, '0'),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sf"),
                edge("e2", "sf", "a"),
                edge("e3", "a", "b"),
                edge("e4", "b", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &linear(),
                &past_new,
                8,
                "mig-subflow"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    fn approval_route_state(old: &GraphDocument) -> CheckpointState {
        let scope = scope();
        CheckpointState::for_document(scope.clone(), "graph-1", 7, old, "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .release_lease(2, &scope, 1)
            .unwrap()
    }

    fn approval_route_old() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                cond("c"),
                node("x", NodeKind::Task),
                node("y", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "x"),
                edge("e5", "c", "y"),
                edge("e6", "x", "appr"),
                edge("e7", "y", "e"),
                edge("e8", "appr", "e"),
            ],
        )
    }

    #[test]
    fn denies_rewiring_live_predecessor_around_existing_approval() {
        let old = approval_route_old();
        let state = approval_route_state(&old);
        let same = plan_migration(&state, &old, &old.clone(), 8, "mig-route").unwrap();
        assert!(same.added_approvals().is_empty());
        assert_eq!(same.current_node(), Some("b"));
        assert_eq!(same.steps(), state.steps());
        let inserted = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                cond("c"),
                node("x", NodeKind::Task),
                node("n", NodeKind::Task),
                node("y", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "x"),
                edge("e5", "c", "y"),
                edge("e6", "x", "n"),
                edge("e7", "n", "appr"),
                edge("e8", "y", "e"),
                edge("e9", "appr", "e"),
            ],
        );
        let plan = plan_migration(&state, &old, &inserted, 8, "mig-route").unwrap();
        assert!(plan.added_approvals().is_empty());
        assert_eq!(plan.current_node(), Some("b"));
        assert_eq!(plan.steps(), state.steps());
        let rewired = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                cond("c"),
                node("x", NodeKind::Task),
                node("y", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "x"),
                edge("e5", "c", "y"),
                edge("e6", "x", "e"),
                edge("e7", "y", "appr"),
                edge("e8", "appr", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &rewired, 8, "mig-route")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_bypass_into_post_approval_work_without_approval() {
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                cond("c"),
                node("y", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "appr"),
                edge("e5", "c", "y"),
                edge("e6", "y", "appr"),
                edge("e7", "appr", "x"),
                edge("e8", "x", "e"),
            ],
        );
        let state = approval_route_state(&old);
        let same = plan_migration(&state, &old, &old.clone(), 8, "mig-post").unwrap();
        assert!(same.added_approvals().is_empty());
        assert_eq!(same.steps(), state.steps());
        let inserted = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                cond("c"),
                node("y", NodeKind::Task),
                node("n", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "appr"),
                edge("e5", "c", "y"),
                edge("e6", "y", "n"),
                edge("e7", "n", "appr"),
                edge("e8", "appr", "x"),
                edge("e9", "x", "e"),
            ],
        );
        let plan = plan_migration(&state, &old, &inserted, 8, "mig-post").unwrap();
        assert!(plan.added_approvals().is_empty());
        assert_eq!(plan.current_node(), Some("b"));
        let rewired = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                cond("c"),
                node("y", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "c"),
                edge("e4", "c", "appr"),
                edge("e5", "c", "y"),
                edge("e6", "y", "x"),
                edge("e7", "x", "appr"),
                edge("e8", "appr", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &rewired, 8, "mig-post")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_completed_replay_and_approval_routed_through_completed_node() {
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "a"),
                edge("e3", "c", "b"),
                edge("e4", "a", "appr"),
                edge("e5", "b", "x"),
                edge("e6", "x", "appr"),
                edge("e7", "appr", "e"),
            ],
        );
        let scope = scope();
        let state = CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .release_lease(2, &scope, 1)
            .unwrap();
        let same = plan_migration(&state, &old, &old.clone(), 8, "mig-replay").unwrap();
        assert!(same.added_approvals().is_empty());
        assert_eq!(same.current_node(), Some("b"));
        assert_eq!(same.steps(), state.steps());
        let rewired = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "a"),
                edge("e3", "c", "b"),
                edge("e4", "b", "a"),
                edge("e5", "a", "appr"),
                edge("e6", "appr", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &rewired, 8, "mig-replay")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn denies_retroactive_approval_before_current_through_loop_cycle() {
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                loop_node("l", 3),
                node("y", NodeKind::Task),
                cond("k"),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "l"),
                edge("e3", "c", "y"),
                edge("e4", "l", "y"),
                edge("e5", "y", "k"),
                edge("e6", "k", "x"),
                edge("e7", "k", "e"),
                back("e8", "x", "l"),
            ],
        );
        let scope = scope();
        let leased = CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "k")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap();
        let state = leased
            .release_lease(leased.revision(), &scope, leased.lease_generation())
            .unwrap();
        assert_eq!(state.current_node(), Some("k"));
        let inserted = doc(
            vec![
                node("s", NodeKind::Start),
                cond("c"),
                loop_node("l", 3),
                node("appr", NodeKind::Approval),
                node("y", NodeKind::Task),
                cond("k"),
                node("x", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "l"),
                edge("e3", "c", "y"),
                edge("e4", "l", "appr"),
                edge("e5", "appr", "y"),
                edge("e6", "y", "k"),
                edge("e7", "k", "x"),
                edge("e8", "k", "e"),
                back("e9", "x", "l"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &inserted, 8, "mig-retro")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let mut flipped = old.clone();
        flipped
            .nodes
            .iter_mut()
            .find(|node| node.id == "y")
            .unwrap()
            .kind = NodeKind::Approval;
        assert_eq!(
            code(plan_migration(&state, &old, &flipped, 8, "mig-retro")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }

    #[test]
    fn inserted_branch_approval_cannot_skip_existing_branch_approval() {
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j"),
                cond("c1"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "c1"),
                edge("e5", "sp", "y"),
                edge("e6", "c1", "appr"),
                edge("e7", "c1", "x"),
                edge("e8", "x", "appr"),
                edge("e9", "appr", "j"),
                edge("e10", "y", "j"),
                edge("e11", "j", "e"),
            ],
        );
        let state = approval_route_state(&old);
        assert_eq!(state.current_node(), Some("b"));
        let same = plan_migration(&state, &old, &old.clone(), 8, "mig-branch-appr").unwrap();
        assert!(same.added_approvals().is_empty());
        let on_path = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j"),
                cond("c1"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("appr2", NodeKind::Approval),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "c1"),
                edge("e5", "sp", "y"),
                edge("e6", "c1", "appr2"),
                edge("e7", "c1", "x"),
                edge("e8", "x", "appr"),
                edge("e9", "appr", "j"),
                edge("e10", "y", "j"),
                edge("e11", "j", "e"),
                edge("e12", "appr2", "appr"),
            ],
        );
        let plan = plan_migration(&state, &old, &on_path, 8, "mig-branch-appr").unwrap();
        assert_eq!(plan.added_approvals(), ["appr2"]);
        let bypass = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j"),
                cond("c1"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("appr2", NodeKind::Approval),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "c1"),
                edge("e5", "sp", "y"),
                edge("e6", "c1", "appr"),
                edge("e7", "c1", "x"),
                edge("e8", "x", "appr"),
                edge("e9", "appr", "j"),
                edge("e10", "y", "j"),
                edge("e11", "j", "e"),
                edge("e12", "c1", "appr2"),
                edge("e13", "appr2", "j"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &bypass, 8, "mig-branch-appr")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let renamed_bypass = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j2"),
                cond("c1"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("appr2", NodeKind::Approval),
                node("y", NodeKind::Task),
                node("j2", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "c1"),
                edge("e5", "sp", "y"),
                edge("e6", "c1", "appr"),
                edge("e7", "c1", "x"),
                edge("e8", "x", "appr"),
                edge("e9", "appr", "j2"),
                edge("e10", "y", "j2"),
                edge("e11", "j2", "e"),
                edge("e12", "c1", "appr2"),
                edge("e13", "appr2", "j2"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &renamed_bypass, 8, "mig-branch-appr")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let renamed_on_path = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j2"),
                cond("c1"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("appr2", NodeKind::Approval),
                node("y", NodeKind::Task),
                node("j2", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "c1"),
                edge("e5", "sp", "y"),
                edge("e6", "c1", "appr"),
                edge("e7", "c1", "x"),
                edge("e8", "x", "appr"),
                edge("e9", "appr", "j2"),
                edge("e10", "y", "j2"),
                edge("e11", "j2", "e"),
                edge("e12", "c1", "appr2"),
                edge("e13", "appr2", "appr"),
            ],
        );
        let renamed_plan =
            plan_migration(&state, &old, &renamed_on_path, 8, "mig-branch-appr").unwrap();
        assert_eq!(renamed_plan.added_approvals(), ["appr2"]);
        let replaced_bypass = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j"),
                cond("c2"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("appr2", NodeKind::Approval),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "c2"),
                edge("e5", "sp", "y"),
                edge("e6", "c2", "x"),
                edge("e7", "c2", "appr2"),
                edge("e8", "appr2", "j"),
                edge("e9", "x", "appr"),
                edge("e10", "appr", "j"),
                edge("e11", "y", "j"),
                edge("e12", "j", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &replaced_bypass, 8, "mig-branch-appr")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let replaced_on_path = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j"),
                cond("c2"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("appr2", NodeKind::Approval),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "c2"),
                edge("e5", "sp", "y"),
                edge("e6", "c2", "x"),
                edge("e7", "c2", "appr2"),
                edge("e8", "appr2", "appr"),
                edge("e9", "x", "appr"),
                edge("e10", "appr", "j"),
                edge("e11", "y", "j"),
                edge("e12", "j", "e"),
            ],
        );
        let replaced_plan =
            plan_migration(&state, &old, &replaced_on_path, 8, "mig-branch-appr").unwrap();
        assert_eq!(replaced_plan.added_approvals(), ["appr2"]);
        let renamed_post_join_bypass = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j"),
                cond("c2"),
                node("x2", NodeKind::Task),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                cond("cz"),
                node("appr", NodeKind::Approval),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "c2"),
                edge("e5", "sp", "y"),
                edge("e6", "c2", "x2"),
                edge("e7", "c2", "j"),
                edge("e8", "x2", "j"),
                edge("e9", "y", "j"),
                edge("e10", "j", "cz"),
                edge("e11", "cz", "appr"),
                edge("e12", "cz", "e"),
                edge("e13", "appr", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &old,
                &renamed_post_join_bypass,
                8,
                "mig-branch-appr"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let scope = scope();
        let at_x = CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("b"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 2,
                scope: &scope,
                lease_generation: 1,
                node_id: "b",
                key: "kb",
                output: "out-b",
                next_node: Some("sp"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 3,
                scope: &scope,
                lease_generation: 1,
                node_id: "sp",
                key: "ksp",
                output: "out-sp",
                next_node: Some("c1"),
            })
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 4,
                scope: &scope,
                lease_generation: 1,
                node_id: "c1",
                key: "kc1",
                output: "out-c1",
                next_node: Some("x"),
            })
            .unwrap()
            .release_lease(5, &scope, 1)
            .unwrap();
        assert_eq!(at_x.current_node(), Some("x"));
        let dormant = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                split_node("sp", "j"),
                cond("c1"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("appr2", NodeKind::Approval),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "b"),
                edge("e3", "b", "sp"),
                edge("e4", "sp", "c1"),
                edge("e5", "sp", "y"),
                edge("e6", "c1", "appr"),
                edge("e7", "c1", "x"),
                edge("e8", "x", "appr"),
                edge("e9", "appr", "j"),
                edge("e10", "y", "j"),
                edge("e11", "j", "e"),
                edge("e12", "c1", "appr2"),
                edge("e13", "appr2", "j"),
            ],
        );
        let dormant_plan = plan_migration(&at_x, &old, &dormant, 8, "mig-branch-appr").unwrap();
        assert_eq!(dormant_plan.current_node(), Some("x"));
        assert_eq!(dormant_plan.steps(), at_x.steps());
        assert!(dormant_plan.added_approvals().is_empty());
    }

    #[test]
    fn inserted_branch_approval_dissolved_split_stays_mandatory() {
        let old = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                cond("k"),
                split_node("sp", "j"),
                cond("c1"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("z", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "k"),
                edge("e3", "k", "sp"),
                edge("e4", "k", "z"),
                edge("e5", "sp", "c1"),
                edge("e6", "sp", "y"),
                edge("e7", "c1", "x"),
                edge("e8", "c1", "appr"),
                edge("e9", "x", "appr"),
                edge("e10", "appr", "j"),
                edge("e11", "y", "j"),
                edge("e12", "j", "e"),
                edge("e13", "z", "e"),
            ],
        );
        let scope = scope();
        let state = CheckpointState::for_document(scope.clone(), "graph-1", 7, &old, "a")
            .unwrap()
            .acquire_lease(0, &scope)
            .unwrap()
            .complete_step(StepArgs {
                expected_revision: 1,
                scope: &scope,
                lease_generation: 1,
                node_id: "a",
                key: "ka",
                output: "out-a",
                next_node: Some("k"),
            })
            .unwrap()
            .release_lease(2, &scope, 1)
            .unwrap();
        assert_eq!(state.current_node(), Some("k"));
        let dissolved = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                cond("k"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("z", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "k"),
                edge("e3", "k", "x"),
                edge("e4", "k", "z"),
                edge("e5", "x", "appr"),
                edge("e6", "appr", "e"),
                edge("e7", "z", "e"),
            ],
        );
        let plan = plan_migration(&state, &old, &dissolved, 8, "mig-branch-appr").unwrap();
        assert_eq!(plan.current_node(), Some("k"));
        assert_eq!(plan.steps(), state.steps());
        assert!(plan.added_approvals().is_empty());
        let dissolved_bypass = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                cond("k"),
                cond("c1"),
                node("x", NodeKind::Task),
                node("appr", NodeKind::Approval),
                node("appr2", NodeKind::Approval),
                node("z", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "k"),
                edge("e3", "k", "c1"),
                edge("e4", "k", "z"),
                edge("e5", "c1", "x"),
                edge("e6", "c1", "appr2"),
                edge("e7", "appr2", "e"),
                edge("e8", "x", "appr"),
                edge("e9", "appr", "e"),
                edge("e10", "z", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &dissolved_bypass, 8, "mig-branch-appr")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let dissolved_post_join_bypass = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                cond("k"),
                node("x", NodeKind::Task),
                cond("cz"),
                node("appr", NodeKind::Approval),
                node("z", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "k"),
                edge("e3", "k", "x"),
                edge("e4", "k", "z"),
                edge("e5", "x", "cz"),
                edge("e6", "cz", "appr"),
                edge("e7", "cz", "e"),
                edge("e8", "appr", "e"),
                edge("e9", "z", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(
                &state,
                &old,
                &dissolved_post_join_bypass,
                8,
                "mig-branch-appr"
            )),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
        let unanchored = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                cond("k"),
                split_node("sp", "j"),
                node("n1", NodeKind::Task),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("appr", NodeKind::Approval),
                node("z", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "k"),
                edge("e3", "k", "sp"),
                edge("e4", "k", "z"),
                edge("e5", "sp", "n1"),
                edge("e6", "sp", "y"),
                edge("e7", "n1", "j"),
                edge("e8", "y", "j"),
                edge("e9", "j", "appr"),
                edge("e10", "appr", "e"),
                edge("e11", "z", "e"),
            ],
        );
        let unanchored_plan =
            plan_migration(&state, &old, &unanchored, 8, "mig-branch-appr").unwrap();
        assert!(unanchored_plan.added_approvals().is_empty());
        let unanchored_bypass = doc(
            vec![
                node("s", NodeKind::Start),
                node("a", NodeKind::Task),
                cond("k"),
                split_node("sp", "j"),
                cond("c1"),
                node("x", NodeKind::Task),
                node("y", NodeKind::Task),
                node("j", NodeKind::Join),
                node("appr", NodeKind::Approval),
                node("z", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "a"),
                edge("e2", "a", "k"),
                edge("e3", "k", "sp"),
                edge("e4", "k", "z"),
                edge("e5", "sp", "c1"),
                edge("e6", "sp", "y"),
                edge("e7", "c1", "x"),
                edge("e8", "c1", "j"),
                edge("e9", "x", "j"),
                edge("e10", "y", "j"),
                edge("e11", "j", "e"),
                edge("e12", "z", "appr"),
                edge("e13", "appr", "e"),
            ],
        );
        assert_eq!(
            code(plan_migration(&state, &old, &unanchored_bypass, 8, "mig-branch-appr")),
            "GRAPH_MIGRATION_INCOMPATIBLE"
        );
    }
}
