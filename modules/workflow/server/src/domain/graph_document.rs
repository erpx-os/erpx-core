use super::graph_loop::LoopState;
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_NODES: usize = 512;
pub const MAX_EDGES: usize = 2048;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_LABEL_CHARS: usize = 512;
pub const MAX_CONFIG_DEPTH: usize = 8;
pub const MAX_CONFIG_NODES: usize = 256;
pub const MAX_CONFIG_TEXT_CHARS: usize = 1024;
pub const MAX_CONFIG_KEY_CHARS: usize = 128;

const SCRIPT_KEYS: [&str; 4] = ["script", "expression", "eval", "code"];

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_DOCUMENT_INVALID",
        "Provide a valid versioned workflow graph document.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph schema version.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn valid_label(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= MAX_LABEL_CHARS
        && !value.chars().any(char::is_control)
}

fn check_config(value: &Value) -> Result<(), BusinessError> {
    let mut budget = MAX_CONFIG_NODES;
    check_value(value, 0, &mut budget)
}

fn check_value(value: &Value, depth: usize, budget: &mut usize) -> Result<(), BusinessError> {
    if depth > MAX_CONFIG_DEPTH || *budget == 0 {
        return Err(invalid());
    }
    *budget -= 1;
    match value {
        Value::Null | Value::Bool(_) => Ok(()),
        Value::Number(number) => {
            if number.as_f64().is_some_and(|v| v.is_finite()) {
                Ok(())
            } else {
                Err(invalid())
            }
        }
        Value::String(text) => {
            if text.chars().count() <= MAX_CONFIG_TEXT_CHARS && !text.contains('\0') {
                Ok(())
            } else {
                Err(invalid())
            }
        }
        Value::Array(items) => {
            for item in items {
                check_value(item, depth + 1, budget)?;
            }
            Ok(())
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                if key.is_empty()
                    || key.chars().count() > MAX_CONFIG_KEY_CHARS
                    || SCRIPT_KEYS
                        .iter()
                        .any(|blocked| key.trim().eq_ignore_ascii_case(blocked))
                {
                    return Err(invalid());
                }
                check_value(item, depth + 1, budget)?;
            }
            Ok(())
        }
    }
}

fn check_object_config(config: &Value) -> Result<(), BusinessError> {
    if !config.is_object() {
        return Err(invalid());
    }
    check_config(config)
}

fn check_loop_config(node_id: &str, config: &Value) -> Result<(), BusinessError> {
    check_object_config(config)?;
    let fields = config.as_object().ok_or_else(invalid)?;
    let mut limit: Option<u64> = None;
    for (key, value) in fields {
        if key == "maxIterations" {
            limit = Some(value.as_u64().ok_or_else(invalid)?);
        } else if key.trim().eq_ignore_ascii_case("maxiterations") {
            return Err(invalid());
        }
    }
    let limit = limit.ok_or_else(invalid)?;
    let limit = u32::try_from(limit).map_err(|_| invalid())?;
    LoopState::new(node_id, limit).map_err(|_| invalid())?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NodeKind {
    Start,
    End,
    Task,
    Approval,
    Condition,
    Loop,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EdgeKind {
    Next,
    Back,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GraphNode {
    pub id: String,
    pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GraphEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct GraphDocument {
    pub schema_version: u32,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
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

impl GraphDocument {
    pub fn new(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>) -> Result<Self, BusinessError> {
        let document = Self {
            schema_version: SCHEMA_VERSION,
            nodes,
            edges,
        };
        document.validate()?;
        Ok(document)
    }

    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        if value.len() > MAX_BYTES {
            return Err(invalid());
        }
        let document: Self = serde_json::from_str(value).map_err(|_| invalid())?;
        document.validate()?;
        Ok(document)
    }

    pub fn encode(&self) -> Result<String, BusinessError> {
        self.validate()?;
        let encoded = serde_json::to_string(self).map_err(|_| invalid())?;
        if encoded.len() > MAX_BYTES {
            return Err(invalid());
        }
        Ok(encoded)
    }

    pub fn node(&self, id: &str) -> Option<&GraphNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        if self.nodes.is_empty() || self.nodes.len() > MAX_NODES || self.edges.len() > MAX_EDGES {
            return Err(invalid());
        }
        let mut ids: HashSet<&str> = HashSet::new();
        let mut by_id: HashMap<&str, &GraphNode> = HashMap::new();
        let mut starts = 0usize;
        let mut ends: Vec<&str> = Vec::new();
        for node in &self.nodes {
            if !valid_id(&node.id) || !ids.insert(node.id.as_str()) {
                return Err(invalid());
            }
            if let Some(label) = &node.label {
                if !valid_label(label) {
                    return Err(invalid());
                }
            }
            match node.kind {
                NodeKind::Start => {
                    starts += 1;
                    if node.config.is_some() {
                        return Err(invalid());
                    }
                }
                NodeKind::End => {
                    ends.push(node.id.as_str());
                    if node.config.is_some() {
                        return Err(invalid());
                    }
                }
                NodeKind::Condition => {
                    let config = node.config.as_ref().ok_or_else(invalid)?;
                    check_object_config(config)?;
                }
                NodeKind::Loop => {
                    let config = node.config.as_ref().ok_or_else(invalid)?;
                    check_loop_config(&node.id, config)?;
                }
                NodeKind::Task | NodeKind::Approval => {
                    if let Some(config) = &node.config {
                        check_object_config(config)?;
                    }
                }
            }
            by_id.insert(node.id.as_str(), node);
        }
        if starts != 1 || ends.is_empty() {
            return Err(invalid());
        }
        let start = self
            .nodes
            .iter()
            .find(|node| node.kind == NodeKind::Start)
            .map(|node| node.id.as_str())
            .ok_or_else(invalid)?;
        let mut outgoing: HashMap<&str, Vec<&str>> =
            by_id.keys().map(|id| (*id, Vec::new())).collect();
        let mut incoming: HashMap<&str, Vec<&str>> =
            by_id.keys().map(|id| (*id, Vec::new())).collect();
        let mut edge_ids: HashSet<&str> = HashSet::new();
        let mut seen_edges: HashSet<(&str, &str, EdgeKind)> = HashSet::new();
        for edge in &self.edges {
            if !valid_id(&edge.id) || !edge_ids.insert(edge.id.as_str()) {
                return Err(invalid());
            }
            if let Some(label) = &edge.label {
                if !valid_label(label) {
                    return Err(invalid());
                }
            }
            if let Some(config) = &edge.config {
                check_object_config(config)?;
            }
            if edge.from == edge.to {
                return Err(invalid());
            }
            let source = by_id.get(edge.from.as_str()).ok_or_else(invalid)?;
            let target = by_id.get(edge.to.as_str()).ok_or_else(invalid)?;
            if !seen_edges.insert((edge.from.as_str(), edge.to.as_str(), edge.kind)) {
                return Err(invalid());
            }
            if edge.kind == EdgeKind::Back && target.kind != NodeKind::Loop {
                return Err(invalid());
            }
            if source.kind == NodeKind::End || target.kind == NodeKind::Start {
                return Err(invalid());
            }
            if let Some(list) = outgoing.get_mut(edge.from.as_str()) {
                list.push(edge.to.as_str());
            }
            if let Some(list) = incoming.get_mut(edge.to.as_str()) {
                list.push(edge.from.as_str());
            }
        }
        let forward = reachable(&outgoing, &[start]);
        let backward = reachable(&incoming, &ends);
        if forward.len() != self.nodes.len() || backward.len() != self.nodes.len() {
            return Err(invalid());
        }
        let mut in_next: HashMap<&str, usize> = by_id.keys().map(|id| (*id, 0)).collect();
        let mut in_back: HashMap<&str, usize> = by_id.keys().map(|id| (*id, 0)).collect();
        let mut out_next: HashMap<&str, usize> = by_id.keys().map(|id| (*id, 0)).collect();
        let mut out_back: HashMap<&str, usize> = by_id.keys().map(|id| (*id, 0)).collect();
        let mut next_out: HashMap<&str, Vec<&str>> =
            by_id.keys().map(|id| (*id, Vec::new())).collect();
        for edge in &self.edges {
            match edge.kind {
                EdgeKind::Next => {
                    *out_next.get_mut(edge.from.as_str()).ok_or_else(invalid)? += 1;
                    *in_next.get_mut(edge.to.as_str()).ok_or_else(invalid)? += 1;
                    next_out
                        .get_mut(edge.from.as_str())
                        .ok_or_else(invalid)?
                        .push(edge.to.as_str());
                }
                EdgeKind::Back => {
                    *out_back.get_mut(edge.from.as_str()).ok_or_else(invalid)? += 1;
                    *in_back.get_mut(edge.to.as_str()).ok_or_else(invalid)? += 1;
                }
            }
        }
        for node in &self.nodes {
            let id = node.id.as_str();
            let valid_ports = match node.kind {
                NodeKind::Start => out_next[id] == 1 && out_back[id] == 0,
                NodeKind::End => out_next[id] == 0 && out_back[id] == 0,
                NodeKind::Task | NodeKind::Approval => out_next[id] + out_back[id] == 1,
                NodeKind::Condition => out_next[id] >= 2 && out_back[id] == 0,
                NodeKind::Loop => {
                    in_next[id] == 1 && in_back[id] == 1 && out_next[id] == 1 && out_back[id] == 0
                }
            };
            if !valid_ports {
                return Err(invalid());
            }
        }
        let mut indegree = in_next;
        let mut queue: VecDeque<&str> = indegree
            .iter()
            .filter(|(_, degree)| **degree == 0)
            .map(|(id, _)| *id)
            .collect();
        let mut visited = 0usize;
        while let Some(current) = queue.pop_front() {
            visited += 1;
            if let Some(next) = next_out.get(current) {
                for &target in next {
                    let degree = indegree.get_mut(target).ok_or_else(invalid)?;
                    *degree -= 1;
                    if *degree == 0 {
                        queue.push_back(target);
                    }
                }
            }
        }
        if visited != self.nodes.len() {
            return Err(invalid());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    fn valid() -> GraphDocument {
        let mut condition = node("c", NodeKind::Condition);
        condition.config = Some(json!({ "conditionId": "route-1" }));
        let mut iteration = node("l", NodeKind::Loop);
        iteration.config = Some(json!({ "maxIterations": 3 }));
        let mut body = GraphEdge {
            id: "e3".into(),
            from: "t".into(),
            to: "l".into(),
            kind: EdgeKind::Back,
            label: None,
            config: None,
        };
        body.label = Some("retry".into());
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                condition,
                node("t", NodeKind::Task),
                iteration,
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "t"),
                body,
                edge("e4", "c", "l"),
                edge("e5", "l", "e"),
            ],
        )
        .unwrap()
    }

    fn code(document: &GraphDocument) -> &'static str {
        document.validate().unwrap_err().code
    }

    #[test]
    fn round_trip_preserves_typed_graph() {
        let document = valid();
        let encoded = document.encode().unwrap();
        assert!(encoded.starts_with("{\"schemaVersion\":1,\"nodes\":"));
        assert_eq!(GraphDocument::parse(&encoded).unwrap(), document);
        assert_eq!(document.node("l").unwrap().kind, NodeKind::Loop);
        assert_eq!(document.node("ghost"), None);
    }

    #[test]
    fn rejects_unsupported_version() {
        let encoded = valid()
            .encode()
            .unwrap()
            .replace("\"schemaVersion\":1", "\"schemaVersion\":2");
        let error = GraphDocument::parse(&encoded).unwrap_err();
        assert_eq!(error.code, "GRAPH_VERSION_UNSUPPORTED");
        let mut document = valid();
        document.schema_version = 0;
        assert_eq!(code(&document), "GRAPH_VERSION_UNSUPPORTED");
    }

    #[test]
    fn rejects_unknown_fields_and_bad_shapes() {
        let encoded = valid().encode().unwrap();
        let extra = encoded.replacen('{', "{\"extra\":true,", 1);
        assert_eq!(
            GraphDocument::parse(&extra).unwrap_err().code,
            "GRAPH_DOCUMENT_INVALID"
        );
        assert_eq!(
            GraphDocument::parse("{\"schemaVersion\":1,\"nodes\":[]}")
                .unwrap_err()
                .code,
            "GRAPH_DOCUMENT_INVALID"
        );
        assert_eq!(
            GraphDocument::parse("not json").unwrap_err().code,
            "GRAPH_DOCUMENT_INVALID"
        );
    }

    #[test]
    fn rejects_duplicate_and_dangling_refs() {
        let mut document = valid();
        document.nodes.push(node("t", NodeKind::Approval));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges.push(edge("e2", "s", "e"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges.push(edge("e9", "s", "ghost"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges.push(edge("e9", "s", "c"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn rejects_start_end_shape_violations() {
        let mut document = valid();
        document.nodes.push(node("s2", NodeKind::Start));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.nodes.retain(|n| n.kind != NodeKind::End);
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges.push(edge("e9", "t", "s"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges.push(edge("e9", "e", "t"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn rejects_unreachable_and_dead_end_nodes() {
        let mut document = valid();
        document.nodes.push(node("orphan", NodeKind::Task));
        document.edges.push(edge("e9", "orphan", "e"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.nodes.push(node("dead", NodeKind::Task));
        document.edges.push(edge("e9", "c", "dead"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn rejects_self_edge_and_back_edge_to_non_loop() {
        let mut document = valid();
        document.edges.push(edge("e9", "t", "t"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges[1].kind = EdgeKind::Back;
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn rejects_config_shape_and_script_keys() {
        let mut document = valid();
        document.nodes[1].config = None;
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.nodes[3].config = Some(json!([1, 2]));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.nodes[0].config = Some(json!({ "label": "start" }));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.nodes[2].config = Some(json!({ "nested": { "script": "run()" } }));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges[0].config = Some(json!({ "expression": "x > 1" }));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut deep = json!(1);
        for _ in 0..(MAX_CONFIG_DEPTH + 4) {
            deep = json!([deep]);
        }
        let mut document = valid();
        document.nodes[2].config = Some(json!({ "payload": deep }));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn rejects_invalid_ids_and_labels() {
        let bad_ids = [
            String::new(),
            "has space".to_owned(),
            "tab\tid".to_owned(),
            "x".repeat(MAX_ID_CHARS + 1),
        ];
        for bad in bad_ids {
            let mut document = valid();
            document.nodes[2].id = bad;
            assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        }
        let mut document = valid();
        document.nodes[2].label = Some("  ".into());
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges[0].label = Some("y".repeat(MAX_LABEL_CHARS + 1));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn enforces_strict_limits() {
        let mut nodes = vec![node("s", NodeKind::Start), node("e", NodeKind::End)];
        for i in 0..MAX_NODES {
            nodes.push(node(&format!("n{i}"), NodeKind::Task));
        }
        let document = GraphDocument {
            schema_version: SCHEMA_VERSION,
            nodes,
            edges: vec![edge("e1", "s", "e")],
        };
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges = (0..=MAX_EDGES)
            .map(|i| edge(&format!("x{i}"), "s", "c"))
            .collect();
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let oversized = " ".repeat(MAX_BYTES + 1);
        assert_eq!(
            GraphDocument::parse(&oversized).unwrap_err().code,
            "GRAPH_DOCUMENT_INVALID"
        );
    }

    fn doc(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>) -> GraphDocument {
        GraphDocument {
            schema_version: SCHEMA_VERSION,
            nodes,
            edges,
        }
    }

    #[test]
    fn rejects_next_cycle_even_when_exit_is_reachable() {
        let mut condition = node("c", NodeKind::Condition);
        condition.config = Some(json!({ "conditionId": "route-1" }));
        let document = doc(
            vec![
                node("s", NodeKind::Start),
                condition,
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "a"),
                edge("e3", "a", "b"),
                edge("e4", "b", "c"),
                edge("e5", "c", "e"),
            ],
        );
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn accepts_bounded_cycle_through_back_edge() {
        let mut condition = node("c", NodeKind::Condition);
        condition.config = Some(json!({ "conditionId": "route-1" }));
        let mut gate = node("x", NodeKind::Condition);
        gate.config = Some(json!({ "conditionId": "route-2" }));
        let mut iteration = node("l", NodeKind::Loop);
        iteration.config = Some(json!({ "maxIterations": 5 }));
        let body = GraphEdge {
            id: "e3".into(),
            from: "t".into(),
            to: "l".into(),
            kind: EdgeKind::Back,
            label: None,
            config: None,
        };
        let document = doc(
            vec![
                node("s", NodeKind::Start),
                condition,
                gate,
                node("t", NodeKind::Task),
                iteration,
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "l"),
                edge("e4", "c", "t"),
                edge("e5", "l", "x"),
                edge("e6", "x", "t"),
                edge("e7", "x", "e"),
                body,
            ],
        );
        assert!(document.validate().is_ok());
    }

    #[test]
    fn rejects_loop_without_valid_bound() {
        for config in [
            json!({}),
            json!({ "maxIterations": 0 }),
            json!({ "maxIterations": 100001 }),
            json!({ "maxIterations": "3" }),
            json!({ "maxIterations": 3.0 }),
            json!({ "maxIterations": -1 }),
            json!({ "MAXITERATIONS": 3 }),
            json!({ "MaxIterations": 3 }),
            json!({ "maxIterations": 3, "MAXITERATIONS": 9 }),
        ] {
            let mut document = valid();
            document.nodes[3].config = Some(config);
            assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        }
        for limit in [1, 100000] {
            let mut document = valid();
            document.nodes[3].config = Some(json!({ "maxIterations": limit }));
            assert!(document.validate().is_ok());
        }
    }

    #[test]
    fn rejects_invalid_loop_and_start_ports() {
        let mut document = valid();
        document.edges[2].kind = EdgeKind::Next;
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges.push(edge("e9", "l", "t"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges.retain(|edge| edge.id != "e4");
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges.push(edge("e9", "s", "t"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges.push(edge("e9", "t", "e"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn rejects_case_variant_executable_keys() {
        for config in [
            json!({ "Script": "run()" }),
            json!({ "SCRIPT": "run()" }),
            json!({ "sCrIpT": "run()" }),
            json!({ "Expression": "x > 1" }),
            json!({ "EVAL": "run()" }),
            json!({ "Code": "run()" }),
            json!({ " Script ": "run()" }),
        ] {
            let mut document = valid();
            document.nodes[2].config = Some(config);
            assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        }
        let mut document = valid();
        document.nodes[2].config = Some(json!({ "nested": { "Eval": 1 } }));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = valid();
        document.edges[0].config = Some(json!({ "CODE": "x = 1" }));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }
}
