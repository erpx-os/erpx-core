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
const MAX_NUMBER_SIGNIFICANT_DIGITS: usize = 17;
const MAX_EXACT_FLOAT_INTEGER: f64 = 9_007_199_254_740_992.0;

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
            if number.is_i64() || number.is_u64() {
                Ok(())
            } else if let Some(value) = number.as_f64() {
                if value.is_finite()
                    && !(value != 0.0 && value.abs() < f64::MIN_POSITIVE)
                    && !(value.fract() == 0.0 && value.abs() >= MAX_EXACT_FLOAT_INTEGER)
                {
                    Ok(())
                } else {
                    Err(invalid())
                }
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

enum Frame {
    Array,
    Object {
        keys: HashSet<String>,
        expecting_key: bool,
    },
}

fn hex4(bytes: &[u8]) -> Option<u32> {
    u32::from_str_radix(std::str::from_utf8(bytes.get(..4)?).ok()?, 16).ok()
}

fn decode_key(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => {
                index += 1;
                let escaped = *bytes.get(index)?;
                index += 1;
                match escaped {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = hex4(bytes.get(index..index + 4)?)?;
                        index += 4;
                        if (0xd800..0xdc00).contains(&code) {
                            if bytes.get(index) != Some(&b'\\')
                                || bytes.get(index + 1) != Some(&b'u')
                            {
                                return None;
                            }
                            let low = hex4(bytes.get(index + 2..index + 6)?)?;
                            if !(0xdc00..0xe000).contains(&low) {
                                return None;
                            }
                            index += 6;
                            let combined =
                                0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                            out.push(char::from_u32(combined)?);
                        } else if (0xdc00..0xe000).contains(&code) {
                            return None;
                        } else {
                            out.push(char::from_u32(code)?);
                        }
                    }
                    _ => return None,
                }
            }
            b'"' => return None,
            _ => {
                let ch = raw.get(index..)?.chars().next()?;
                out.push(ch);
                index += ch.len_utf8();
            }
        }
    }
    Some(out)
}

fn norm(token: &str) -> Option<(bool, String, i64)> {
    let negative = token.starts_with('-');
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let (mantissa, exponent_part) = match unsigned.find(|c| c == 'e' || c == 'E') {
        Some(at) => (&unsigned[..at], &unsigned[at + 1..]),
        None => (unsigned, "0"),
    };
    let exponent: i64 = exponent_part.parse().ok()?;
    let (int_part, frac_part) = match mantissa.split_once('.') {
        Some((int_part, frac_part)) => (int_part, frac_part),
        None => (mantissa, ""),
    };
    let mut digits = String::with_capacity(int_part.len() + frac_part.len());
    digits.push_str(int_part);
    digits.push_str(frac_part);
    if digits.bytes().all(|byte| byte == b'0') {
        return Some((false, "0".to_owned(), 0));
    }
    let frac_len = i64::try_from(frac_part.len()).ok()?;
    let mut exp10 = exponent.checked_sub(frac_len)?;
    let digits = digits.trim_start_matches('0');
    let trimmed = digits.trim_end_matches('0');
    let trailing = i64::try_from(digits.len() - trimmed.len()).ok()?;
    exp10 = exp10.checked_add(trailing)?;
    Some((negative, trimmed.to_owned(), exp10))
}

fn check_number_token(token: &str) -> Result<(), BusinessError> {
    let negative = token.starts_with('-');
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let exponent = unsigned.find(|c| c == 'e' || c == 'E');
    let mantissa = exponent.map_or(unsigned, |at| &unsigned[..at]);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let significant = digits.trim_start_matches('0').trim_end_matches('0');
    if significant.is_empty() {
        if let Some(at) = exponent {
            let exponent_value: i64 =
                unsigned[at + 1..].parse().map_err(|_| invalid())?;
            let frac_len = mantissa.split_once('.').map_or(0, |(_, frac)| frac.len());
            if exponent_value >= frac_len as i64 {
                return Err(invalid());
            }
        }
        return Ok(());
    }
    if exponent.is_none() && !mantissa.contains('.') {
        let limit = if negative {
            "9223372036854775808"
        } else {
            "18446744073709551615"
        };
        let normalized = digits.trim_start_matches('0');
        if normalized.len() > limit.len()
            || (normalized.len() == limit.len() && normalized > limit)
        {
            return Err(invalid());
        }
        return Ok(());
    }
    if significant.len() > MAX_NUMBER_SIGNIFICANT_DIGITS {
        return Err(invalid());
    }
    let value: f64 = token.parse().map_err(|_| invalid())?;
    if !value.is_finite()
        || value.abs() < f64::MIN_POSITIVE
        || (value.fract() == 0.0 && value.abs() >= MAX_EXACT_FLOAT_INTEGER)
    {
        return Err(invalid());
    }
    if norm(token) != norm(&value.to_string()) {
        return Err(invalid());
    }
    let mut exponent_value = 0i64;
    if let Some(at) = exponent {
        exponent_value = unsigned[at + 1..].parse().map_err(|_| invalid())?;
    }
    let frac_len = mantissa.split_once('.').map_or(0, |(_, frac)| frac.len());
    if exponent_value >= frac_len as i64 {
        return Err(invalid());
    }
    Ok(())
}

fn check_text(text: &str) -> Result<(), BusinessError> {
    let bytes = text.as_bytes();
    let mut index = 0usize;
    let mut stack: Vec<Frame> = Vec::new();
    while index < bytes.len() {
        let byte = bytes[index];
        if matches!(byte, b'{' | b'[') && stack.len() >= 128 {
            return Err(invalid());
        }
        match byte {
            b'"' => {
                let start = index + 1;
                let mut end = start;
                loop {
                    if end >= bytes.len() {
                        return Err(invalid());
                    }
                    match bytes[end] {
                        b'\\' => end += 2,
                        b'"' => break,
                        _ => end += 1,
                    }
                }
                let key = decode_key(&text[start..end]).ok_or_else(invalid)?;
                if let Some(Frame::Object {
                    keys,
                    expecting_key,
                }) = stack.last_mut()
                {
                    if *expecting_key {
                        if !keys.insert(key) {
                            return Err(invalid());
                        }
                        *expecting_key = false;
                    }
                }
                index = end + 1;
            }
            b'{' => {
                stack.push(Frame::Object {
                    keys: HashSet::new(),
                    expecting_key: true,
                });
                index += 1;
            }
            b'}' => {
                match stack.pop() {
                    Some(Frame::Object { .. }) => index += 1,
                    _ => return Err(invalid()),
                }
            }
            b'[' => {
                stack.push(Frame::Array);
                index += 1;
            }
            b']' => {
                match stack.pop() {
                    Some(Frame::Array) => index += 1,
                    _ => return Err(invalid()),
                }
            }
            b',' => {
                if let Some(Frame::Object { expecting_key, .. }) = stack.last_mut() {
                    *expecting_key = true;
                }
                index += 1;
            }
            b'-' | b'0'..=b'9' => {
                let start = index;
                if byte == b'-' {
                    index += 1;
                }
                if index >= bytes.len() || !bytes[index].is_ascii_digit() {
                    return Err(invalid());
                }
                while index < bytes.len() && bytes[index].is_ascii_digit() {
                    index += 1;
                }
                if index < bytes.len() && bytes[index] == b'.' {
                    index += 1;
                    if index >= bytes.len() || !bytes[index].is_ascii_digit() {
                        return Err(invalid());
                    }
                    while index < bytes.len() && bytes[index].is_ascii_digit() {
                        index += 1;
                    }
                }
                if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
                    index += 1;
                    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
                        index += 1;
                    }
                    if index >= bytes.len() || !bytes[index].is_ascii_digit() {
                        return Err(invalid());
                    }
                    while index < bytes.len() && bytes[index].is_ascii_digit() {
                        index += 1;
                    }
                }
                check_number_token(&text[start..index])?;
            }
            _ => {
                index += 1;
            }
        }
    }
    Ok(())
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

fn check_split_config<'a>(node_id: &str, config: &'a Value) -> Result<&'a str, BusinessError> {
    check_object_config(config)?;
    let fields = config.as_object().ok_or_else(invalid)?;
    if fields.len() != 1 {
        return Err(invalid());
    }
    let join = fields.get("join").ok_or_else(invalid)?;
    let join = join.as_str().ok_or_else(invalid)?;
    if !valid_id(join) || join == node_id {
        return Err(invalid());
    }
    Ok(join)
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

fn check_subflow_config<'a>(
    config: &'a Value,
) -> Result<(&'a str, u32, &'a str), BusinessError> {
    check_object_config(config)?;
    let fields = config.as_object().ok_or_else(invalid)?;
    if fields.len() != 3 {
        return Err(invalid());
    }
    let workflow = fields.get("workflowId").ok_or_else(invalid)?;
    let workflow = workflow.as_str().ok_or_else(invalid)?;
    if !valid_id(workflow) {
        return Err(invalid());
    }
    let version = fields.get("version").ok_or_else(invalid)?;
    let version = version.as_u64().ok_or_else(invalid)?;
    let version = u32::try_from(version).map_err(|_| invalid())?;
    if version == 0 {
        return Err(invalid());
    }
    let digest = fields.get("digest").ok_or_else(invalid)?;
    let digest = digest.as_str().ok_or_else(invalid)?;
    if !valid_digest(digest) {
        return Err(invalid());
    }
    Ok((workflow, version, digest))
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
    Split,
    Join,
    Subflow,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubflowPin {
    pub workflow_id: String,
    pub version: u32,
    pub digest: String,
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

fn check_parallel<'a>(
    nodes: &HashMap<&'a str, &'a GraphNode>,
    edges: &[GraphEdge],
    next_out: &HashMap<&'a str, Vec<&'a str>>,
    split_join: &HashMap<&'a str, &'a str>,
    join_split: &HashMap<&'a str, &'a str>,
) -> Result<(), BusinessError> {
    let mut owner: HashMap<&str, (&str, &str)> = HashMap::new();
    for (split, join) in split_join.iter() {
        let split = *split;
        let join = *join;
        let heads = next_out.get(split).ok_or_else(invalid)?;
        if heads.len() < 2 {
            return Err(invalid());
        }
        let mut distinct: HashSet<&str> = HashSet::new();
        for head in heads {
            if !distinct.insert(*head) {
                return Err(invalid());
            }
        }
        for &head in heads {
            if head == join {
                return Err(invalid());
            }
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
                let node = nodes.get(current).ok_or_else(invalid)?;
                match node.kind {
                    NodeKind::Task | NodeKind::Approval | NodeKind::Condition | NodeKind::Subflow => {}
                    _ => return Err(invalid()),
                }
                if let Some(next) = next_out.get(current) {
                    for &target in next {
                        if visited.insert(target) {
                            queue.push_back(target);
                        }
                    }
                }
            }
            if !converged {
                return Err(invalid());
            }
            for &member in visited.iter() {
                if member == join {
                    continue;
                }
                if owner.insert(member, (split, head)).is_some() {
                    return Err(invalid());
                }
            }
        }
    }
    for edge in edges {
        let from_owner = owner.get(edge.from.as_str()).copied();
        let to_owner = owner.get(edge.to.as_str()).copied();
        match edge.kind {
            EdgeKind::Next => {
                if let Some((split, head)) = to_owner {
                    let allowed = from_owner == Some((split, head))
                        || (edge.from.as_str() == split && edge.to.as_str() == head);
                    if !allowed {
                        return Err(invalid());
                    }
                }
                if let Some((split, head)) = from_owner {
                    let join = split_join.get(split).ok_or_else(invalid)?;
                    if edge.to.as_str() != *join && to_owner != Some((split, head)) {
                        return Err(invalid());
                    }
                }
                if nodes.get(edge.to.as_str()).map(|node| node.kind) == Some(NodeKind::Join) {
                    let split = join_split.get(edge.to.as_str()).ok_or_else(invalid)?;
                    let allowed = edge.from.as_str() == *split
                        || from_owner.map(|(owner_split, _)| owner_split) == Some(*split);
                    if !allowed {
                        return Err(invalid());
                    }
                }
            }
            EdgeKind::Back => {
                if from_owner.is_some() || to_owner.is_some() {
                    return Err(invalid());
                }
            }
        }
    }
    Ok(())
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
        check_text(value)?;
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

    pub fn entry(&self) -> Option<&str> {
        let mut entry: Option<&str> = None;
        for node in &self.nodes {
            if node.kind == NodeKind::Start {
                if entry.is_some() {
                    return None;
                }
                entry = Some(node.id.as_str());
            }
        }
        entry
    }

    pub fn join_target(&self, split_id: &str) -> Option<&str> {
        let node = self.node(split_id)?;
        if node.kind != NodeKind::Split {
            return None;
        }
        node.config.as_ref()?.get("join")?.as_str()
    }

    pub fn subflow_pin(&self, node_id: &str) -> Option<SubflowPin> {
        let node = self.node(node_id)?;
        if node.kind != NodeKind::Subflow {
            return None;
        }
        let (workflow, version, digest) = check_subflow_config(node.config.as_ref()?).ok()?;
        Some(SubflowPin {
            workflow_id: workflow.to_owned(),
            version,
            digest: digest.to_owned(),
        })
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
        let mut split_join: HashMap<&str, &str> = HashMap::new();
        let mut join_split: HashMap<&str, &str> = HashMap::new();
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
                NodeKind::Split => {
                    let config = node.config.as_ref().ok_or_else(invalid)?;
                    let join = check_split_config(&node.id, config)?;
                    split_join.insert(node.id.as_str(), join);
                }
                NodeKind::Join => {
                    if node.config.is_some() {
                        return Err(invalid());
                    }
                }
                NodeKind::Subflow => {
                    let config = node.config.as_ref().ok_or_else(invalid)?;
                    check_subflow_config(config)?;
                }
            }
            by_id.insert(node.id.as_str(), node);
        }
        if starts != 1 || ends.is_empty() {
            return Err(invalid());
        }
        for (split, join) in split_join.iter() {
            if by_id.get(*join).map(|node| node.kind) != Some(NodeKind::Join) {
                return Err(invalid());
            }
            if join_split.insert(*join, *split).is_some() {
                return Err(invalid());
            }
        }
        for node in &self.nodes {
            if node.kind == NodeKind::Join && !join_split.contains_key(node.id.as_str()) {
                return Err(invalid());
            }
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
                NodeKind::Task | NodeKind::Approval | NodeKind::Subflow => {
                    out_next[id] + out_back[id] == 1
                }
                NodeKind::Condition => out_next[id] >= 2 && out_back[id] == 0,
                NodeKind::Loop => {
                    in_next[id] == 1 && in_back[id] == 1 && out_next[id] == 1 && out_back[id] == 0
                }
                NodeKind::Split => out_next[id] >= 2 && out_back[id] == 0,
                NodeKind::Join => {
                    in_next[id] >= 2 && in_back[id] == 0 && out_next[id] == 1 && out_back[id] == 0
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
        check_parallel(&by_id, &self.edges, &next_out, &split_join, &join_split)?;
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

    fn split_node(id: &str, join: &str) -> GraphNode {
        let mut split = node(id, NodeKind::Split);
        split.config = Some(json!({ "join": join }));
        split
    }

    fn sub_digest() -> String {
        "a".repeat(64)
    }

    fn subflow_node(id: &str) -> GraphNode {
        let mut subflow = node(id, NodeKind::Subflow);
        subflow.config = Some(json!({
            "workflowId": "w-child",
            "version": 1,
            "digest": sub_digest(),
        }));
        subflow
    }

    fn subflow_doc() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                subflow_node("sub"),
                node("e", NodeKind::End),
            ],
            vec![edge("e1", "s", "sub"), edge("e2", "sub", "e")],
        )
    }

    fn parallel() -> GraphDocument {
        doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                node("a", NodeKind::Task),
                node("a2", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "a"),
                edge("e3", "p", "b"),
                edge("e4", "a", "a2"),
                edge("e5", "a2", "j"),
                edge("e6", "b", "j"),
                edge("e7", "j", "e"),
            ],
        )
    }

    #[test]
    fn accepts_parallel_split_join() {
        let document = parallel();
        assert!(document.validate().is_ok());
        let encoded = document.encode().unwrap();
        assert!(encoded.contains("\"kind\":\"split\""));
        assert!(encoded.contains("\"kind\":\"join\""));
        assert_eq!(GraphDocument::parse(&encoded).unwrap(), document);
        assert_eq!(document.join_target("p"), Some("j"));
        assert_eq!(document.join_target("a"), None);
        assert_eq!(document.join_target("ghost"), None);
        let mut gate = node("a", NodeKind::Condition);
        gate.config = Some(json!({ "conditionId": "route-1" }));
        let branched = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                gate,
                node("a1", NodeKind::Task),
                node("a2", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "a"),
                edge("e3", "p", "b"),
                edge("e4", "a", "a1"),
                edge("e5", "a", "a2"),
                edge("e6", "a1", "j"),
                edge("e7", "a2", "j"),
                edge("e8", "b", "j"),
                edge("e9", "j", "e"),
            ],
        );
        assert!(branched.validate().is_ok());
        let sequential = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p1", "j1"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j1", NodeKind::Join),
                split_node("p2", "j2"),
                node("c", NodeKind::Task),
                node("d", NodeKind::Task),
                node("j2", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p1"),
                edge("e2", "p1", "a"),
                edge("e3", "p1", "b"),
                edge("e4", "a", "j1"),
                edge("e5", "b", "j1"),
                edge("e6", "j1", "p2"),
                edge("e7", "p2", "c"),
                edge("e8", "p2", "d"),
                edge("e9", "c", "j2"),
                edge("f1", "d", "j2"),
                edge("f2", "j2", "e"),
            ],
        );
        assert!(sequential.validate().is_ok());
    }

    #[test]
    fn rejects_direct_split_to_join() {
        let direct = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "j"),
                edge("e3", "p", "b"),
                edge("e4", "b", "j"),
                edge("e5", "j", "e"),
            ],
        );
        assert_eq!(code(&direct), "GRAPH_DOCUMENT_INVALID");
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
    fn rejects_split_join_configs() {
        for config in [
            None,
            Some(json!({})),
            Some(json!({ "Join": "j" })),
            Some(json!({ "JOIN": "j" })),
            Some(json!({ "join": "j", "extra": 1 })),
            Some(json!({ "join": 1 })),
            Some(json!({ "join": "" })),
            Some(json!({ "join": "has space" })),
            Some(json!({ "join": "ghost" })),
            Some(json!({ "join": "a" })),
            Some(json!({ "join": "p" })),
            Some(json!({ "join": "e" })),
            Some(json!({ "join": "j " })),
            Some(json!({ "join": ["j"] })),
            Some(json!(["j"])),
            Some(json!({ "join": "j", "script": "run()" })),
        ] {
            let mut document = parallel();
            document.nodes[1].config = config;
            assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        }
        for config in [
            json!({}),
            json!({ "join": "p" }),
            json!([]),
            json!({ "label": "join" }),
        ] {
            let mut document = parallel();
            document.nodes[5].config = Some(config);
            assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        }
    }

    #[test]
    fn rejects_unmatched_split_join() {
        let shared = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p1", "j"),
                split_node("p2", "j"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p1"),
                edge("e2", "p1", "a"),
                edge("e3", "p1", "b"),
                edge("e4", "a", "j"),
                edge("e5", "b", "j"),
                edge("e6", "j", "e"),
            ],
        );
        assert_eq!(code(&shared), "GRAPH_DOCUMENT_INVALID");
        let mut orphan = parallel();
        orphan.nodes.push(node("j2", NodeKind::Join));
        for edge in &mut orphan.edges {
            if edge.id == "e7" {
                edge.to = "j2".into();
            }
        }
        orphan.edges.push(edge("e8", "j2", "e"));
        assert_eq!(code(&orphan), "GRAPH_DOCUMENT_INVALID");
        let mut gate = node("a", NodeKind::Condition);
        gate.config = Some(json!({ "conditionId": "route-1" }));
        let leak = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                gate,
                node("a1", NodeKind::Task),
                node("a2", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "a"),
                edge("e3", "p", "b"),
                edge("e4", "a", "a1"),
                edge("e5", "a", "a2"),
                edge("e6", "a1", "j"),
                edge("e7", "a2", "j"),
                edge("e8", "b", "e"),
                edge("e9", "j", "e"),
            ],
        );
        assert_eq!(code(&leak), "GRAPH_DOCUMENT_INVALID");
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

    #[test]
    fn rejects_cross_branch_and_foreign_edges() {
        let cross = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                node("a", NodeKind::Task),
                node("a2", NodeKind::Task),
                node("b", NodeKind::Task),
                node("c", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "a"),
                edge("e3", "p", "b"),
                edge("e4", "p", "c"),
                edge("e5", "a", "a2"),
                edge("e6", "a2", "b"),
                edge("e7", "b", "j"),
                edge("e8", "c", "j"),
                edge("e9", "j", "e"),
            ],
        );
        assert_eq!(code(&cross), "GRAPH_DOCUMENT_INVALID");
        let mut gate = node("c", NodeKind::Condition);
        gate.config = Some(json!({ "conditionId": "route-1" }));
        let foreign_head = doc(
            vec![
                node("s", NodeKind::Start),
                gate.clone(),
                split_node("p", "j"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "p"),
                edge("e3", "c", "a"),
                edge("e4", "p", "a"),
                edge("e5", "p", "b"),
                edge("e6", "a", "j"),
                edge("e7", "b", "j"),
                edge("e8", "j", "e"),
            ],
        );
        assert_eq!(code(&foreign_head), "GRAPH_DOCUMENT_INVALID");
        let foreign_join = doc(
            vec![
                node("s", NodeKind::Start),
                gate,
                split_node("p", "j"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c"),
                edge("e2", "c", "p"),
                edge("e3", "c", "j"),
                edge("e4", "p", "a"),
                edge("e5", "p", "b"),
                edge("e6", "a", "j"),
                edge("e7", "b", "j"),
                edge("e8", "j", "e"),
            ],
        );
        assert_eq!(code(&foreign_join), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn rejects_split_join_ports() {
        let single = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                node("a", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "a"),
                edge("e3", "a", "j"),
                edge("e4", "j", "e"),
            ],
        );
        assert_eq!(code(&single), "GRAPH_DOCUMENT_INVALID");
        let mut document = parallel();
        document.edges.push(edge("e9", "p", "a"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = parallel();
        document.edges.push(edge("e9", "j", "b"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = parallel();
        document.edges.retain(|edge| edge.id != "e7");
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn accepts_sequential_and_parallel_subflow() {
        let document = subflow_doc();
        assert!(document.validate().is_ok());
        let encoded = document.encode().unwrap();
        assert!(encoded.contains("\"kind\":\"subflow\""));
        assert!(encoded.contains("\"workflowId\":\"w-child\""));
        assert_eq!(GraphDocument::parse(&encoded).unwrap(), document);
        assert_eq!(
            document.subflow_pin("sub"),
            Some(SubflowPin {
                workflow_id: "w-child".into(),
                version: 1,
                digest: sub_digest(),
            })
        );
        assert_eq!(document.subflow_pin("s"), None);
        assert_eq!(document.subflow_pin("ghost"), None);
        let mut document = subflow_doc();
        document.nodes[1].config = Some(json!({
            "workflowId": "w-child",
            "version": u32::MAX,
            "digest": sub_digest(),
        }));
        assert!(document.validate().is_ok());
        let branched = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                subflow_node("sub"),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "sub"),
                edge("e3", "p", "b"),
                edge("e4", "sub", "j"),
                edge("e5", "b", "j"),
                edge("e6", "j", "e"),
            ],
        );
        assert!(branched.validate().is_ok());
    }

    #[test]
    fn rejects_subflow_pin_configs() {
        let dig = concat!(
            "aaaaaaaaaaaaaaaa",
            "aaaaaaaaaaaaaaaa",
            "aaaaaaaaaaaaaaaa",
            "aaaaaaaaaaaaaaaa"
        );
        let short = "a".repeat(63);
        let long = "a".repeat(65);
        let upper = "A".repeat(64);
        let nonhex = "g".repeat(64);
        let long_id = "x".repeat(MAX_ID_CHARS + 1);
        for config in [
            None,
            Some(json!([])),
            Some(json!({})),
            Some(json!({ "version": 1, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": 1 })),
            Some(json!({
                "workflowId": "w-child", "version": 1, "digest": dig, "tenantId": "company-1"
            })),
            Some(json!({
                "workflowId": "w-child", "version": 1, "digest": dig, "privilege": "viewer"
            })),
            Some(json!({
                "workflowId": "w-child", "version": 1, "digest": dig, "inputBindings": []
            })),
            Some(json!({
                "workflowId": "w-child", "version": 1, "digest": dig, "script": "run()"
            })),
            Some(json!({ "WorkflowId": "w-child", "version": 1, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "VERSION": 1, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": 1, "Digest": dig })),
            Some(json!({ "workflow_id": "w-child", "version": 1, "digest": dig })),
            Some(json!({ "workflowId": "", "version": 1, "digest": dig })),
            Some(json!({ "workflowId": "has space", "version": 1, "digest": dig })),
            Some(json!({ "workflowId": "w-child ", "version": 1, "digest": dig })),
            Some(json!({ "workflowId": long_id, "version": 1, "digest": dig })),
            Some(json!({ "workflowId": 7, "version": 1, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": 0, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": -1, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": 1.0, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": "1", "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": 4294967296u64, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": 1, "digest": short })),
            Some(json!({ "workflowId": "w-child", "version": 1, "digest": long })),
            Some(json!({ "workflowId": "w-child", "version": 1, "digest": upper })),
            Some(json!({ "workflowId": "w-child", "version": 1, "digest": nonhex })),
            Some(json!({ "workflowId": "w-child", "version": 1, "digest": 7 })),
        ] {
            let mut document = subflow_doc();
            document.nodes[1].config = config;
            assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
            assert_eq!(document.subflow_pin("sub"), None);
        }
        let encoded = subflow_doc().encode().unwrap();
        let cased = encoded.replace("\"workflowId\":\"w-child\"", "\"WorkflowId\":\"w-child\"");
        assert_eq!(
            GraphDocument::parse(&cased).unwrap_err().code,
            "GRAPH_DOCUMENT_INVALID"
        );
        let uppered = encoded.replacen(&sub_digest(), &"A".repeat(64), 1);
        assert_eq!(
            GraphDocument::parse(&uppered).unwrap_err().code,
            "GRAPH_DOCUMENT_INVALID"
        );
    }

    #[test]
    fn rejects_subflow_ports() {
        let mut document = subflow_doc();
        document.edges.retain(|edge| edge.id != "e2");
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        let mut document = subflow_doc();
        document.nodes.push(node("e2", NodeKind::End));
        document.edges.push(edge("e3", "sub", "e2"));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn rejects_unsupported_branch_shapes() {
        let end_head = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                node("a", NodeKind::Task),
                node("b", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "a"),
                edge("e3", "p", "b"),
                edge("e4", "p", "e"),
                edge("e5", "a", "j"),
                edge("e6", "b", "j"),
                edge("e7", "j", "e"),
            ],
        );
        assert_eq!(code(&end_head), "GRAPH_DOCUMENT_INVALID");
        let nested = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p1", "j1"),
                split_node("p2", "j2"),
                node("b", NodeKind::Task),
                node("c", NodeKind::Task),
                node("d", NodeKind::Task),
                node("j2", NodeKind::Join),
                node("j1", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p1"),
                edge("e2", "p1", "p2"),
                edge("e3", "p1", "b"),
                edge("e4", "p2", "c"),
                edge("e5", "p2", "d"),
                edge("e6", "c", "j2"),
                edge("e7", "d", "j2"),
                edge("e8", "j2", "j1"),
                edge("e9", "b", "j1"),
                edge("f1", "j1", "e"),
            ],
        );
        assert_eq!(code(&nested), "GRAPH_DOCUMENT_INVALID");
        let mut iteration = node("l", NodeKind::Loop);
        iteration.config = Some(json!({ "maxIterations": 3 }));
        let mut body = edge("e6", "t", "l");
        body.kind = EdgeKind::Back;
        let looped = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                iteration,
                node("t", NodeKind::Task),
                node("b", NodeKind::Task),
                node("c", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "l"),
                edge("e3", "p", "b"),
                edge("e4", "p", "c"),
                edge("e5", "l", "t"),
                body,
                edge("e7", "b", "j"),
                edge("e8", "c", "j"),
                edge("e9", "j", "e"),
            ],
        );
        assert_eq!(code(&looped), "GRAPH_DOCUMENT_INVALID");
        let cyclic = doc(
            vec![
                node("s", NodeKind::Start),
                split_node("p", "j"),
                node("a", NodeKind::Task),
                node("c", NodeKind::Task),
                node("b", NodeKind::Task),
                node("d", NodeKind::Task),
                node("j", NodeKind::Join),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "p"),
                edge("e2", "p", "a"),
                edge("e3", "p", "b"),
                edge("e4", "p", "d"),
                edge("e5", "a", "c"),
                edge("e6", "c", "a"),
                edge("e7", "b", "j"),
                edge("e8", "d", "j"),
                edge("e9", "j", "e"),
            ],
        );
        assert_eq!(code(&cyclic), "GRAPH_DOCUMENT_INVALID");
    }

    #[test]
    fn entry_derives_from_unique_start() {
        assert_eq!(valid().entry(), Some("s"));
        let mut document = valid();
        document.nodes[0].id = "begin".into();
        document.edges[0].from = "begin".into();
        assert_eq!(document.entry(), Some("begin"));
        let encoded = document.encode().unwrap();
        assert!(encoded.starts_with("{\"schemaVersion\":1,\"nodes\":"));
        assert!(!encoded.contains("\"entry\""));
        assert_eq!(
            GraphDocument::parse(&encoded).unwrap().entry(),
            Some("begin")
        );
        let mut document = valid();
        document.nodes.push(node("s2", NodeKind::Start));
        assert_eq!(document.entry(), None);
        let mut document = valid();
        document.nodes.retain(|n| n.kind != NodeKind::Start);
        assert_eq!(document.entry(), None);
    }

    fn with_amount(token: &str) -> String {
        let mut configured =
            String::from("{\"id\":\"t\",\"kind\":\"task\",\"config\":{\"amount\":");
        configured.push_str(token);
        configured.push_str("}}");
        valid()
            .encode()
            .unwrap()
            .replace("{\"id\":\"t\",\"kind\":\"task\"}", &configured)
    }

    fn amount(document: &GraphDocument) -> &Value {
        document
            .node("t")
            .unwrap()
            .config
            .as_ref()
            .unwrap()
            .get("amount")
            .unwrap()
    }

    #[test]
    fn bounds_scanner_depth_before_deserialization() {
        let nested = |n| format!("{}0{}", "[".repeat(n), "]".repeat(n));
        assert!(check_text(&nested(128)).is_ok());
        assert!(check_text(&nested(129)).is_err());
        assert!(check_text(&"{".repeat(512 * 1024)).is_err());
    }

    #[test]
    fn rejects_lossy_number_tokens() {
        for token in [
            "18446744073709551616",
            "-9223372036854775809",
            "0.1234567890123456789",
            "1e400",
            "1e-400",
            "9007199254740992.0",
            "12345678901234567890.0",
        ] {
            let raw = with_amount(token);
            assert_eq!(
                GraphDocument::parse(&raw).unwrap_err().code,
                "GRAPH_DOCUMENT_INVALID"
            );
        }
    }

    #[test]
    fn accepts_exact_number_tokens() {
        let document = GraphDocument::parse(&with_amount("18446744073709551615")).unwrap();
        assert_eq!(amount(&document).as_u64(), Some(u64::MAX));
        let document = GraphDocument::parse(&with_amount("-9223372036854775808")).unwrap();
        assert_eq!(amount(&document).as_i64(), Some(i64::MIN));
        let document = GraphDocument::parse(&with_amount("0.1")).unwrap();
        assert_eq!(amount(&document).as_f64(), Some(0.1));
        assert_eq!(
            GraphDocument::parse(&document.encode().unwrap()).unwrap(),
            document
        );
        assert!(GraphDocument::parse(&with_amount("9007199254740991.0")).is_ok());
        assert!(GraphDocument::parse(&with_amount("0.0")).is_ok());
        assert!(GraphDocument::parse(&with_amount("1e-2")).is_ok());
        assert!(GraphDocument::parse(&with_amount("1.50e1")).is_ok());
        assert!(GraphDocument::parse(&with_amount("120e-1")).is_ok());
        let raw = valid().encode().unwrap().replace(
            "{\"id\":\"t\",\"kind\":\"task\"}",
            "{\"id\":\"t\",\"kind\":\"task\",\"config\":{\"amount\":\"18446744073709551616\"}}",
        );
        assert!(GraphDocument::parse(&raw).is_ok());
    }

    #[test]
    fn rejects_lossy_config_numbers() {
        for config in [
            json!({ "amount": 1e20 }),
            json!({ "amount": 9007199254740992.0 }),
        ] {
            let mut document = valid();
            document.nodes[2].config = Some(config);
            assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        }
        let mut amount: serde_json::Map<String, Value> = serde_json::Map::new();
        amount.insert(
            "amount".into(),
            serde_json::Number::from_f64(f64::MIN_POSITIVE / 2.0)
                .unwrap()
                .into(),
        );
        let mut document = valid();
        document.nodes[2].config = Some(Value::Object(amount));
        assert_eq!(code(&document), "GRAPH_DOCUMENT_INVALID");
        for config in [
            json!({ "amount": 0.1 }),
            json!({ "amount": 0.0 }),
            json!({ "amount": u64::MAX }),
            json!({ "amount": i64::MIN }),
        ] {
            let mut document = valid();
            document.nodes[2].config = Some(config);
            assert!(document.validate().is_ok());
        }
    }

    #[test]
    fn rejects_ambiguous_number_tokens() {
        for token in [
            "1e2",
            "1E2",
            "1.5e1",
            "0.5e2",
            "1.0e2",
            "5e0",
            "0e5",
            "0.0e5",
            "0.10000000000000001",
            "2.5000000000000001",
        ] {
            assert_eq!(
                GraphDocument::parse(&with_amount(token)).unwrap_err().code,
                "GRAPH_DOCUMENT_INVALID"
            );
        }
    }

    fn with_config(config: &str) -> String {
        let mut configured =
            String::from("{\"id\":\"t\",\"kind\":\"task\",\"config\":");
        configured.push_str(config);
        configured.push('}');
        valid()
            .encode()
            .unwrap()
            .replace("{\"id\":\"t\",\"kind\":\"task\"}", &configured)
    }

    #[test]
    fn rejects_duplicate_config_keys() {
        for config in [
            r#"{"amount":1,"amount":2}"#,
            r#"{"amount":1,"am\u006funt":2}"#,
            r#"{"nested":{"x":1,"x":2}}"#,
            r#"{"items":[{"x":1,"x":2}]}"#,
        ] {
            assert_eq!(
                GraphDocument::parse(&with_config(config)).unwrap_err().code,
                "GRAPH_DOCUMENT_INVALID"
            );
        }
        let raw = valid().encode().unwrap().replace(
            "{\"maxIterations\":3}",
            "{\"maxIterations\":0,\"maxIterations\":3}",
        );
        assert_eq!(
            GraphDocument::parse(&raw).unwrap_err().code,
            "GRAPH_DOCUMENT_INVALID"
        );
        assert!(GraphDocument::parse(&with_config(r#"{"amount":1,"Amount":2}"#)).is_ok());
    }
}
