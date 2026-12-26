use erpx_ui::graph_editor::{
    GRAPH_MAX_CONFIG_CHARS, GRAPH_MAX_EDGES, GRAPH_MAX_NODES, GRAPH_SCHEMA_VERSION,
    GraphDocumentView, GraphEdgeKind, GraphEdgeView, GraphNodeKind, GraphNodeView,
    GraphWireDocument, GraphWireEdge, GraphWireNode, graph_layout,
};
use serde_json::{Map, Number, Value};
use std::collections::HashSet;

const MAX_CFG_DEPTH: usize = 8;
const MAX_CFG_NODES: usize = 256;
const MAX_CFG_TEXT: usize = 1024;
const MAX_CFG_KEY: usize = 128;
const MAX_LOOP: u64 = 100_000;
const MAX_EXACT_FLOAT_INTEGER: f64 = 9_007_199_254_740_992.0;
const MAX_VERSION: u64 = 9_007_199_254_740_991;
const MAX_SIG_DIGITS: usize = 17;

fn keys_ok(map: &Map<String, Value>, allowed: &[&str]) -> Result<(), String> {
    for key in map.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unsupported graph field: {key}"));
        }
    }
    Ok(())
}

fn id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn scope_ok(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
}

fn opt_txt<'a>(map: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("graph field {key} must be a string")),
    }
}

fn req_txt<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    opt_txt(map, key)?.ok_or_else(|| format!("missing graph field: {key}"))
}

fn opt_cfg<'a>(map: &'a Map<String, Value>) -> Result<Option<&'a Value>, String> {
    match map.get("config") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => Ok(Some(value)),
    }
}

fn chk_num(number: &Number) -> Result<(), String> {
    if number.is_i64() || number.is_u64() {
        return Ok(());
    }
    let Some(value) = number.as_f64() else {
        return Err("invalid graph config number".to_owned());
    };
    if value.is_finite()
        && !(value != 0.0 && value.abs() < f64::MIN_POSITIVE)
        && !(value.fract() == 0.0 && value.abs() >= MAX_EXACT_FLOAT_INTEGER)
    {
        Ok(())
    } else {
        Err("invalid graph config number".to_owned())
    }
}

fn chk_val(value: &Value, depth: usize, budget: &mut usize) -> Result<(), String> {
    if depth > MAX_CFG_DEPTH || *budget == 0 {
        return Err("invalid graph config".to_owned());
    }
    *budget -= 1;
    match value {
        Value::Null | Value::Bool(_) => Ok(()),
        Value::Number(number) => chk_num(number),
        Value::String(text) => {
            if text.chars().count() <= MAX_CFG_TEXT && !text.contains('\0') {
                Ok(())
            } else {
                Err("invalid graph config text".to_owned())
            }
        }
        Value::Array(items) => {
            for item in items {
                chk_val(item, depth + 1, budget)?;
            }
            Ok(())
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                let scripted = ["script", "expression", "eval", "code"]
                    .iter()
                    .any(|blocked| key.trim().eq_ignore_ascii_case(blocked));
                if key.is_empty() || key.chars().count() > MAX_CFG_KEY || scripted {
                    return Err("invalid graph config key".to_owned());
                }
                chk_val(item, depth + 1, budget)?;
            }
            Ok(())
        }
    }
}

fn chk_cfg(value: &Value) -> Result<(), String> {
    let mut budget = MAX_CFG_NODES;
    chk_val(value, 0, &mut budget)
}

fn chk_loop(id: &str, config: &Value) -> Result<(), String> {
    let fields = config
        .as_object()
        .ok_or_else(|| format!("config for {id} must be a JSON object"))?;
    let mut limit: Option<u64> = None;
    for (key, value) in fields {
        if key == "maxIterations" {
            limit = Some(
                value
                    .as_u64()
                    .ok_or_else(|| format!("invalid loop limit for {id}"))?,
            );
        } else if key.trim().eq_ignore_ascii_case("maxiterations") {
            return Err(format!("invalid loop limit for {id}"));
        }
    }
    let limit = limit.ok_or_else(|| format!("missing loop limit for {id}"))?;
    if limit == 0 || limit > MAX_LOOP {
        return Err(format!("invalid loop limit for {id}"));
    }
    Ok(())
}

fn chk_split(id: &str, config: &Value) -> Result<(), String> {
    let fields = config
        .as_object()
        .ok_or_else(|| format!("config for {id} must be a JSON object"))?;
    if fields.len() != 1 {
        return Err(format!("invalid split config for {id}"));
    }
    let join = fields
        .get("join")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("invalid split config for {id}"))?;
    if !id_ok(join) || join == id {
        return Err(format!("invalid split config for {id}"));
    }
    Ok(())
}

fn chk_obj_cfg(kind: GraphNodeKind, id: &str, config: &Value) -> Result<(), String> {
    if !config.is_object() {
        return Err(format!("config for {id} must be a JSON object"));
    }
    chk_cfg(config)?;
    match kind {
        GraphNodeKind::Loop => chk_loop(id, config),
        GraphNodeKind::Split => chk_split(id, config),
        _ => Ok(()),
    }
}

fn cfg_for(
    kind: GraphNodeKind,
    id: &str,
    config: Option<&Value>,
) -> Result<Option<String>, String> {
    match kind {
        GraphNodeKind::Start | GraphNodeKind::End | GraphNodeKind::Join => {
            if config.is_some() {
                Err(format!("config is not allowed for {id}"))
            } else {
                Ok(None)
            }
        }
        GraphNodeKind::Condition | GraphNodeKind::Loop | GraphNodeKind::Split => {
            let config = config.ok_or_else(|| format!("missing config for {id}"))?;
            chk_obj_cfg(kind, id, config)?;
            serde_json::to_string(config)
                .map(Some)
                .map_err(|_| "invalid graph config".to_owned())
        }
        GraphNodeKind::Task | GraphNodeKind::Approval => match config {
            None => Ok(None),
            Some(config) => {
                chk_obj_cfg(kind, id, config)?;
                serde_json::to_string(config)
                    .map(Some)
                    .map_err(|_| "invalid graph config".to_owned())
            }
        },
    }
}

fn edge_cfg(config: Option<&Value>) -> Result<Option<String>, String> {
    match config {
        None => Ok(None),
        Some(config) => {
            if !config.is_object() {
                return Err("edge config must be a JSON object".to_owned());
            }
            chk_cfg(config)?;
            serde_json::to_string(config)
                .map(Some)
                .map_err(|_| "invalid graph config".to_owned())
        }
    }
}

fn chk_env(map: &Map<String, Value>) -> Result<(), String> {
    keys_ok(
        map,
        &[
            "product",
            "workflow",
            "version",
            "pointerVersion",
            "document",
            "canPublish",
        ],
    )?;
    for key in ["product", "workflow"] {
        let valid = map.get(key).and_then(Value::as_str).is_some_and(scope_ok);
        if !valid {
            return Err(format!("invalid graph scope field: {key}"));
        }
    }
    for key in ["version", "pointerVersion"] {
        let valid = map
            .get(key)
            .and_then(Value::as_u64)
            .is_some_and(|value| (1..=MAX_VERSION).contains(&value));
        if !valid {
            return Err(format!("invalid graph revision field: {key}"));
        }
    }
    if let Some(value) = map.get("canPublish")
        && !value.is_boolean()
    {
        return Err("invalid graph scope field: canPublish".to_owned());
    }
    Ok(())
}

fn doc_of(value: &Value) -> Result<&Value, String> {
    let map = value
        .as_object()
        .ok_or_else(|| "graph document must be an object".to_owned())?;
    match map.get("document") {
        Some(document) => {
            chk_env(map)?;
            Ok(document)
        }
        None => Ok(value),
    }
}

fn over_cfg(config: &Option<String>) -> bool {
    config
        .as_ref()
        .is_some_and(|text| text.chars().count() > GRAPH_MAX_CONFIG_CHARS)
}

fn small_cfg(node: &GraphWireNode) -> Result<String, String> {
    if node.kind != GraphNodeKind::Split {
        return Ok("{}".to_owned());
    }
    let text = node.config.as_deref().unwrap_or("{}");
    let value: Value = serde_json::from_str(text).map_err(|_| "invalid graph config".to_owned())?;
    let join = value
        .get("join")
        .and_then(Value::as_str)
        .ok_or_else(|| "invalid graph config".to_owned())?;
    let mut fields = Map::new();
    let _ = fields.insert("join".to_owned(), Value::String(join.to_owned()));
    serde_json::to_string(&Value::Object(fields)).map_err(|_| "invalid graph config".to_owned())
}

fn raw_view(wire: &GraphWireDocument) -> GraphDocumentView {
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
    GraphDocumentView {
        schema_version: wire.schema_version,
        nodes,
        edges,
    }
}

fn view_of(wire: GraphWireDocument) -> Result<GraphDocumentView, String> {
    match GraphDocumentView::from_wire(wire.clone()) {
        Ok(view) => Ok(view),
        Err(error) => {
            let oversized = wire.nodes.iter().any(|node| over_cfg(&node.config))
                || wire.edges.iter().any(|edge| over_cfg(&edge.config));
            if !oversized {
                return Err(error.to_string());
            }
            let mut small = wire.clone();
            for node in &mut small.nodes {
                if over_cfg(&node.config) {
                    node.config = Some(small_cfg(node)?);
                }
            }
            for edge in &mut small.edges {
                if over_cfg(&edge.config) {
                    edge.config = Some("{}".to_owned());
                }
            }
            GraphDocumentView::from_wire(small).map_err(|error| error.to_string())?;
            Ok(raw_view(&wire))
        }
    }
}

fn chk_parallel(wire: &GraphWireDocument) -> Result<(), String> {
    for node in &wire.nodes {
        if node.kind != GraphNodeKind::Split {
            continue;
        }
        let Some(text) = &node.config else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            continue;
        };
        let Some(join) = value.get("join").and_then(Value::as_str) else {
            continue;
        };
        for edge in &wire.edges {
            if edge.kind == GraphEdgeKind::Next && edge.from == node.id && edge.to == join {
                return Err(format!("invalid graph parallel scope for {}", node.id));
            }
        }
    }
    Ok(())
}

fn dec_doc(value: &Value) -> Result<GraphDocumentView, String> {
    let map = value
        .as_object()
        .ok_or_else(|| "graph document must be an object".to_owned())?;
    keys_ok(map, &["schemaVersion", "nodes", "edges"])?;
    let version = map
        .get("schemaVersion")
        .ok_or_else(|| "unsupported graph schema version: missing".to_owned())?;
    if !matches!(version, Value::Number(n) if n.as_u64() == Some(u64::from(GRAPH_SCHEMA_VERSION))) {
        return Err("unsupported graph schema version".to_owned());
    }
    let raw_nodes = map
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| "graph nodes must be an array".to_owned())?;
    if raw_nodes.len() > GRAPH_MAX_NODES {
        return Err("graph exceeds the maximum node count".to_owned());
    }
    let raw_edges = map
        .get("edges")
        .and_then(Value::as_array)
        .ok_or_else(|| "graph edges must be an array".to_owned())?;
    if raw_edges.len() > GRAPH_MAX_EDGES {
        return Err("graph exceeds the maximum edge count".to_owned());
    }
    let mut nodes: Vec<GraphWireNode> = Vec::with_capacity(raw_nodes.len());
    for raw in raw_nodes {
        let node = raw
            .as_object()
            .ok_or_else(|| "graph node must be an object".to_owned())?;
        keys_ok(node, &["id", "kind", "label", "config"])?;
        let id = req_txt(node, "id")?;
        let kind_text = req_txt(node, "kind")?;
        let kind = GraphNodeKind::from_wire(kind_text)
            .ok_or_else(|| format!("unsupported graph node kind: {kind_text}"))?;
        nodes.push(GraphWireNode {
            id: id.to_owned(),
            kind,
            label: opt_txt(node, "label")?.map(str::to_owned),
            config: cfg_for(kind, id, opt_cfg(node)?)?,
        });
    }
    let mut edges: Vec<GraphWireEdge> = Vec::with_capacity(raw_edges.len());
    for raw in raw_edges {
        let edge = raw
            .as_object()
            .ok_or_else(|| "graph edge must be an object".to_owned())?;
        keys_ok(edge, &["id", "from", "to", "kind", "label", "config"])?;
        let kind_text = req_txt(edge, "kind")?;
        let kind = GraphEdgeKind::from_wire(kind_text)
            .ok_or_else(|| format!("unsupported graph edge kind: {kind_text}"))?;
        edges.push(GraphWireEdge {
            id: req_txt(edge, "id")?.to_owned(),
            from: req_txt(edge, "from")?.to_owned(),
            to: req_txt(edge, "to")?.to_owned(),
            kind,
            label: opt_txt(edge, "label")?.map(str::to_owned),
            config: edge_cfg(opt_cfg(edge)?)?,
        });
    }
    let wire = GraphWireDocument {
        schema_version: GRAPH_SCHEMA_VERSION,
        nodes,
        edges,
    };
    chk_parallel(&wire)?;
    view_of(wire)
}

fn dec(value: &Value) -> Result<GraphDocumentView, String> {
    dec_doc(doc_of(value)?)
}

fn strip_nulls(map: &mut Map<String, Value>) {
    for key in ["label", "config"] {
        if map.get(key) == Some(&Value::Null) {
            drop(map.remove(key));
        }
    }
}

fn canon(value: &Value) -> Value {
    let mut out = value.clone();
    for field in ["nodes", "edges"] {
        if let Some(items) = out.get_mut(field).and_then(Value::as_array_mut) {
            for item in items {
                if let Some(map) = item.as_object_mut() {
                    strip_nulls(map);
                }
            }
        }
    }
    out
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

fn dec_key(raw: &str) -> Option<String> {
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
                            let combined = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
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

fn norm_tok(token: &str) -> Option<(bool, String, i64)> {
    let negative = token.starts_with('-');
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let (mantissa, exponent_part) = match unsigned.find(['e', 'E']) {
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

fn bad_tok() -> String {
    "invalid graph config".to_owned()
}

fn chk_tok(token: &str) -> Result<(), String> {
    let negative = token.starts_with('-');
    let unsigned = token.strip_prefix('-').unwrap_or(token);
    let exponent = unsigned.find(['e', 'E']);
    let mantissa = exponent.map_or(unsigned, |at| &unsigned[..at]);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let significant = digits.trim_start_matches('0').trim_end_matches('0');
    if significant.is_empty() {
        if let Some(at) = exponent {
            let exponent_value: i64 = unsigned[at + 1..].parse().map_err(|_| bad_tok())?;
            let frac_len = mantissa.split_once('.').map_or(0, |(_, frac)| frac.len());
            if exponent_value >= frac_len as i64 {
                return Err(bad_tok());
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
        if normalized.len() > limit.len() || (normalized.len() == limit.len() && normalized > limit)
        {
            return Err(bad_tok());
        }
        return Ok(());
    }
    if significant.len() > MAX_SIG_DIGITS {
        return Err(bad_tok());
    }
    let value: f64 = token.parse().map_err(|_| bad_tok())?;
    if !value.is_finite()
        || value.abs() < f64::MIN_POSITIVE
        || (value.fract() == 0.0 && value.abs() >= MAX_EXACT_FLOAT_INTEGER)
    {
        return Err(bad_tok());
    }
    if norm_tok(token) != norm_tok(&value.to_string()) {
        return Err(bad_tok());
    }
    let mut exponent_value = 0i64;
    if let Some(at) = exponent {
        exponent_value = unsigned[at + 1..].parse().map_err(|_| bad_tok())?;
    }
    let frac_len = mantissa.split_once('.').map_or(0, |(_, frac)| frac.len());
    if exponent_value >= frac_len as i64 {
        return Err(bad_tok());
    }
    Ok(())
}

fn chk_text(text: &str) -> Result<(), String> {
    let bytes = text.as_bytes();
    let mut index = 0usize;
    let mut stack: Vec<Frame> = Vec::new();
    while index < bytes.len() {
        let byte = bytes[index];
        if matches!(byte, b'{' | b'[') && stack.len() >= 128 {
            return Err(bad_tok());
        }
        match byte {
            b'"' => {
                let start = index + 1;
                let mut end = start;
                loop {
                    if end >= bytes.len() {
                        return Err(bad_tok());
                    }
                    match bytes[end] {
                        b'\\' => end += 2,
                        b'"' => break,
                        _ => end += 1,
                    }
                }
                let key = dec_key(&text[start..end]).ok_or_else(bad_tok)?;
                if let Some(Frame::Object {
                    keys,
                    expecting_key,
                }) = stack.last_mut()
                    && *expecting_key
                {
                    if !keys.insert(key) {
                        return Err(bad_tok());
                    }
                    *expecting_key = false;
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
            b'}' => match stack.pop() {
                Some(Frame::Object { .. }) => index += 1,
                _ => return Err(bad_tok()),
            },
            b'[' => {
                stack.push(Frame::Array);
                index += 1;
            }
            b']' => match stack.pop() {
                Some(Frame::Array) => index += 1,
                _ => return Err(bad_tok()),
            },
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
                    return Err(bad_tok());
                }
                while index < bytes.len() && bytes[index].is_ascii_digit() {
                    index += 1;
                }
                if index < bytes.len() && bytes[index] == b'.' {
                    index += 1;
                    if index >= bytes.len() || !bytes[index].is_ascii_digit() {
                        return Err(bad_tok());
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
                        return Err(bad_tok());
                    }
                    while index < bytes.len() && bytes[index].is_ascii_digit() {
                        index += 1;
                    }
                }
                chk_tok(&text[start..index])?;
            }
            _ => {
                index += 1;
            }
        }
    }
    Ok(())
}

fn parse_cfg(kind: GraphNodeKind, id: &str, text: &str) -> Result<Value, String> {
    chk_text(text).map_err(|error| format!("invalid config for {id}: {error}"))?;
    let value = erpx_client::wire::json_value(text)
        .map_err(|error| format!("invalid config for {id}: {error}"))?;
    chk_obj_cfg(kind, id, &value)?;
    Ok(value)
}

fn parse_edge_cfg(id: &str, text: &str) -> Result<Value, String> {
    chk_text(text).map_err(|error| format!("invalid config for {id}: {error}"))?;
    let value = erpx_client::wire::json_value(text)
        .map_err(|error| format!("invalid config for {id}: {error}"))?;
    if !value.is_object() {
        return Err(format!("config for {id} must be a JSON object"));
    }
    chk_cfg(&value)?;
    Ok(value)
}

fn enc_node(node: &GraphWireNode) -> Result<Value, String> {
    let mut map = Map::new();
    let _ = map.insert("id".to_owned(), Value::String(node.id.clone()));
    let _ = map.insert(
        "kind".to_owned(),
        Value::String(node.kind.wire().to_owned()),
    );
    if let Some(label) = &node.label {
        let _ = map.insert("label".to_owned(), Value::String(label.clone()));
    }
    if let Some(config) = &node.config {
        let _ = map.insert("config".to_owned(), parse_cfg(node.kind, &node.id, config)?);
    }
    Ok(Value::Object(map))
}

fn enc_edge(edge: &GraphWireEdge) -> Result<Value, String> {
    let mut map = Map::new();
    let _ = map.insert("id".to_owned(), Value::String(edge.id.clone()));
    let _ = map.insert("from".to_owned(), Value::String(edge.from.clone()));
    let _ = map.insert("to".to_owned(), Value::String(edge.to.clone()));
    let _ = map.insert(
        "kind".to_owned(),
        Value::String(edge.kind.wire().to_owned()),
    );
    if let Some(label) = &edge.label {
        let _ = map.insert("label".to_owned(), Value::String(label.clone()));
    }
    if let Some(config) = &edge.config {
        let _ = map.insert("config".to_owned(), parse_edge_cfg(&edge.id, config)?);
    }
    Ok(Value::Object(map))
}

fn enc(wire: &GraphWireDocument) -> Result<Value, String> {
    if wire.schema_version != GRAPH_SCHEMA_VERSION {
        return Err(format!(
            "unsupported graph schema version: {}",
            wire.schema_version
        ));
    }
    view_of(wire.clone())?;
    chk_parallel(wire)?;
    let nodes: Vec<Value> = wire.nodes.iter().map(enc_node).collect::<Result<_, _>>()?;
    let edges: Vec<Value> = wire.edges.iter().map(enc_edge).collect::<Result<_, _>>()?;
    let mut map = Map::new();
    let _ = map.insert(
        "schemaVersion".to_owned(),
        Value::Number(Number::from(wire.schema_version)),
    );
    let _ = map.insert("nodes".to_owned(), Value::Array(nodes));
    let _ = map.insert("edges".to_owned(), Value::Array(edges));
    Ok(Value::Object(map))
}

fn canon_wire(wire: &GraphWireDocument) -> Result<GraphWireDocument, String> {
    let mut out = wire.clone();
    for node in &mut out.nodes {
        if let Some(config) = &node.config {
            let value = parse_cfg(node.kind, &node.id, config)?;
            node.config =
                Some(serde_json::to_string(&value).map_err(|_| "invalid graph config".to_owned())?);
        }
    }
    for edge in &mut out.edges {
        if let Some(config) = &edge.config {
            let value = parse_edge_cfg(&edge.id, config)?;
            edge.config =
                Some(serde_json::to_string(&value).map_err(|_| "invalid graph config".to_owned())?);
        }
    }
    Ok(out)
}

pub fn decode(value: &Value) -> Result<GraphDocumentView, String> {
    let document = doc_of(value)?;
    let view = dec_doc(document)?;
    if enc(&view.wire())? != canon(document) {
        return Err("graph document round trip mismatch".to_owned());
    }
    Ok(view)
}

pub fn encode(wire: &GraphWireDocument) -> Result<Value, String> {
    let value = enc(wire)?;
    if dec(&value)?.wire() != canon_wire(wire)? {
        return Err("graph document round trip mismatch".to_owned());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        json!({
            "schemaVersion": 1,
            "nodes": [
                {"id": "s", "kind": "start"},
                {"id": "c", "kind": "condition", "config": {"conditionId": "route-1"}},
                {"id": "t", "kind": "task"},
                {"id": "l", "kind": "loop", "config": {"maxIterations": 3}},
                {"id": "e", "kind": "end"}
            ],
            "edges": [
                {"id": "e1", "from": "s", "to": "c", "kind": "next"},
                {"id": "e2", "from": "c", "to": "t", "kind": "next"},
                {"id": "e3", "from": "t", "to": "l", "kind": "back", "label": "retry"},
                {"id": "e4", "from": "c", "to": "l", "kind": "next"},
                {"id": "e5", "from": "l", "to": "e", "kind": "next"}
            ]
        })
    }

    fn split() -> Value {
        json!({
            "schemaVersion": 1,
            "nodes": [
                {"id": "s", "kind": "start"},
                {"id": "sp", "kind": "split", "config": {"join": "j"}},
                {"id": "a", "kind": "task"},
                {"id": "b", "kind": "task"},
                {"id": "j", "kind": "join"},
                {"id": "e", "kind": "end"}
            ],
            "edges": [
                {"id": "e1", "from": "s", "to": "sp", "kind": "next"},
                {"id": "e2", "from": "sp", "to": "a", "kind": "next"},
                {"id": "e3", "from": "sp", "to": "b", "kind": "next"},
                {"id": "e4", "from": "a", "to": "j", "kind": "next"},
                {"id": "e5", "from": "b", "to": "j", "kind": "next"},
                {"id": "e6", "from": "j", "to": "e", "kind": "next"}
            ]
        })
    }

    fn at<'a>(doc: &'a mut Value, field: &str, id: &str) -> &'a mut Map<String, Value> {
        doc[field]
            .as_array_mut()
            .expect("array")
            .iter_mut()
            .find(|item| item["id"].as_str() == Some(id))
            .expect("item")
            .as_object_mut()
            .expect("object")
    }

    fn put(map: &mut Map<String, Value>, key: &str, value: Value) {
        drop(map.insert(key.to_owned(), value));
    }

    fn wnode<'a>(wire: &'a mut GraphWireDocument, id: &str) -> &'a mut GraphWireNode {
        wire.nodes
            .iter_mut()
            .find(|node| node.id == id)
            .expect("wire node")
    }

    fn deep() -> Value {
        let mut value = json!(1);
        for _ in 0..12 {
            value = json!([value]);
        }
        value
    }

    fn bad(value: &Value) {
        assert!(decode(value).is_err(), "{value}");
    }

    #[test]
    fn round_trip_valid_document() {
        let view = decode(&doc()).expect("valid document");
        assert_eq!(view.nodes.len(), 5);
        assert_eq!(
            view.node("l").expect("loop").config.as_deref(),
            Some("{\"maxIterations\":3}")
        );
        assert_eq!(
            view.node("c").expect("condition").config.as_deref(),
            Some("{\"conditionId\":\"route-1\"}")
        );
        assert_eq!(encode(&view.wire()).expect("valid wire"), doc());
    }

    #[test]
    fn round_trip_preserves_config_values() {
        let mut value = doc();
        put(
            at(&mut value, "nodes", "t"),
            "config",
            json!({"assignee": "ops", "limit": 2, "ratio": 1.5, "flag": true, "note": null}),
        );
        put(at(&mut value, "nodes", "t"), "label", json!("Review"));
        put(
            at(&mut value, "edges", "e1"),
            "config",
            json!({"slaHours": 4}),
        );
        let view = decode(&value).expect("valid document");
        assert_eq!(encode(&view.wire()).expect("valid wire"), value);
    }

    #[test]
    fn round_trip_split_join_document() {
        let view = decode(&split()).expect("valid split document");
        assert_eq!(encode(&view.wire()).expect("valid wire"), split());
    }

    #[test]
    fn explicit_null_optionals_decode_as_absent() {
        let mut value = doc();
        put(at(&mut value, "nodes", "t"), "label", Value::Null);
        put(at(&mut value, "nodes", "t"), "config", Value::Null);
        let view = decode(&value).expect("null optionals");
        let out = encode(&view.wire()).expect("valid wire");
        let task = out["nodes"][2].as_object().expect("task object");
        assert!(task.get("label").is_none());
        assert!(task.get("config").is_none());
    }

    #[test]
    fn envelope_decodes_its_document() {
        let bare = decode(&doc()).expect("bare document");
        let mut envelope = json!({
            "product": "finance",
            "workflow": "approve",
            "version": 3,
            "pointerVersion": 7,
            "canPublish": true,
            "document": doc()
        });
        assert_eq!(decode(&envelope).expect("envelope"), bare);
        assert!(
            envelope
                .as_object_mut()
                .expect("envelope")
                .remove("canPublish")
                .is_some()
        );
        assert_eq!(decode(&envelope).expect("envelope"), bare);
    }

    #[test]
    fn rejects_subflow_nodes() {
        let digest = "a".repeat(64);
        let mut value = doc();
        let task = at(&mut value, "nodes", "t");
        put(task, "kind", json!("subflow"));
        put(
            task,
            "config",
            json!({"workflowId": "child", "version": 2, "digest": digest}),
        );
        let error = decode(&value).expect_err("subflow must fail closed");
        assert!(error.contains("subflow"), "{error}");
    }

    #[test]
    fn rejects_invalid_documents() {
        let mut cases: Vec<Value> = Vec::new();
        let mut value = doc();
        value["schemaVersion"] = json!(2);
        cases.push(value);
        let mut value = doc();
        value["schemaVersion"] = json!(1.0);
        cases.push(value);
        let mut value = doc();
        assert!(
            value
                .as_object_mut()
                .expect("document")
                .remove("edges")
                .is_some()
        );
        cases.push(value);
        let mut value = doc();
        value["extra"] = json!(true);
        cases.push(value);
        let mut value = doc();
        value["nodes"] = json!({});
        cases.push(value);
        let mut value = doc();
        value["nodes"] = json!([]);
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "nodes", "t"), "bogus", json!(1));
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "edges", "e1"), "bogus", json!(1));
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "nodes", "t"), "kind", json!("bogus"));
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "edges", "e1"), "kind", json!("sideways"));
        cases.push(value);
        let mut value = doc();
        assert!(at(&mut value, "nodes", "t").remove("id").is_some());
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "nodes", "t"), "id", json!("has space"));
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "nodes", "t"), "id", json!("s"));
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "edges", "e5"), "to", json!("ghost"));
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "nodes", "t"), "label", json!("  "));
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "nodes", "t"), "label", json!(7));
        cases.push(value);
        for value in &mut cases {
            bad(value);
        }
    }

    #[test]
    fn rejects_invalid_configs() {
        let mut cases: Vec<Value> = Vec::new();
        let mut value = doc();
        put(at(&mut value, "nodes", "t"), "config", json!([1, 2]));
        cases.push(value);
        let mut value = doc();
        put(at(&mut value, "nodes", "s"), "config", json!({"x": 1}));
        cases.push(value);
        let mut value = doc();
        assert!(at(&mut value, "nodes", "c").remove("config").is_some());
        cases.push(value);
        for config in [
            json!({}),
            json!({"maxIterations": 0}),
            json!({"maxIterations": 100001}),
            json!({"maxIterations": 3.0}),
            json!({"maxIterations": 3, "MAXITERATIONS": 9}),
        ] {
            let mut value = doc();
            put(at(&mut value, "nodes", "l"), "config", config);
            cases.push(value);
        }
        let mut value = split();
        assert!(at(&mut value, "nodes", "sp").remove("config").is_some());
        cases.push(value);
        let mut value = split();
        put(
            at(&mut value, "nodes", "sp"),
            "config",
            json!({"join": "j", "mode": "all"}),
        );
        cases.push(value);
        let mut value = split();
        put(
            at(&mut value, "nodes", "sp"),
            "config",
            json!({"join": "ghost"}),
        );
        cases.push(value);
        let mut value = split();
        put(at(&mut value, "nodes", "sp"), "config", json!({"join": 7}));
        cases.push(value);
        let mut value = doc();
        put(
            at(&mut value, "nodes", "t"),
            "config",
            json!({"nested": {"script": "run()"}}),
        );
        cases.push(value);
        let mut value = doc();
        put(
            at(&mut value, "edges", "e1"),
            "config",
            json!({" Expression ": "x > 1"}),
        );
        cases.push(value);
        let mut value = doc();
        let long = "x".repeat(1025);
        put(
            at(&mut value, "nodes", "t"),
            "config",
            json!({"note": long}),
        );
        cases.push(value);
        let mut value = doc();
        put(
            at(&mut value, "nodes", "t"),
            "config",
            json!({"payload": deep()}),
        );
        cases.push(value);
        let mut value = doc();
        put(
            at(&mut value, "nodes", "t"),
            "config",
            json!({"big": 9007199254740992.0}),
        );
        cases.push(value);
        for value in &mut cases {
            bad(value);
        }
    }

    #[test]
    fn rejects_invalid_envelopes_and_shapes() {
        bad(&json!([]));
        bad(&json!(null));
        bad(&json!("graph"));
        bad(&json!({"product": "finance"}));
        let mut cases: Vec<Value> = Vec::new();
        for (key, value) in [
            ("bogus", json!(1)),
            ("canPublish", json!("yes")),
            ("pointerVersion", json!(-1)),
            ("pointerVersion", json!(1.5)),
            ("version", json!("3")),
            ("product", json!(7)),
            ("product", json!("")),
            ("workflow", json!("has control \u{1}")),
        ] {
            let mut envelope = json!({
                "product": "finance",
                "workflow": "approve",
                "version": 3,
                "pointerVersion": 7,
                "canPublish": true,
                "document": doc()
            });
            envelope[key] = value;
            cases.push(envelope);
        }
        for key in ["product", "workflow", "version", "pointerVersion"] {
            let mut envelope = json!({
                "product": "finance",
                "workflow": "approve",
                "version": 3,
                "pointerVersion": 7,
                "canPublish": true,
                "document": doc()
            });
            assert!(
                envelope
                    .as_object_mut()
                    .expect("envelope")
                    .remove(key)
                    .is_some()
            );
            cases.push(envelope);
        }
        for (key, value) in [
            ("version", json!(0)),
            ("version", json!(9_007_199_254_740_992u64)),
            ("pointerVersion", json!(0)),
            ("pointerVersion", json!(9_007_199_254_740_992u64)),
        ] {
            let mut envelope = json!({
                "product": "finance",
                "workflow": "approve",
                "version": 3,
                "pointerVersion": 7,
                "canPublish": true,
                "document": doc()
            });
            envelope[key] = value;
            cases.push(envelope);
        }
        for value in &mut cases {
            bad(value);
        }
    }

    #[test]
    fn rejects_invalid_wire_documents() {
        let base = || decode(&doc()).expect("valid document").wire();
        let mut cases: Vec<GraphWireDocument> = Vec::new();
        let mut wire = base();
        wire.schema_version = 2;
        cases.push(wire);
        let mut wire = base();
        wnode(&mut wire, "t").config = Some("not json".to_owned());
        cases.push(wire);
        let mut wire = base();
        wnode(&mut wire, "t").config = Some("[1,2]".to_owned());
        cases.push(wire);
        let mut wire = base();
        wnode(&mut wire, "t").config = Some("{\"script\":\"x\"}".to_owned());
        cases.push(wire);
        let mut wire = base();
        wnode(&mut wire, "t").config = Some("{\"a\":1,\"a\":2}".to_owned());
        cases.push(wire);
        for config in [
            "{}",
            "{\"maxIterations\":0}",
            "{\"maxIterations\":100001}",
            "{\"maxIterations\":3.0}",
            "{\"maxIterations\":3,\"MAXITERATIONS\":9}",
        ] {
            let mut wire = base();
            wnode(&mut wire, "l").config = Some(config.to_owned());
            cases.push(wire);
        }
        let mut wire = base();
        wnode(&mut wire, "c").config = None;
        cases.push(wire);
        let mut wire = base();
        wire.edges[0].config = Some("oops".to_owned());
        cases.push(wire);
        for wire in &cases {
            assert!(encode(wire).is_err(), "{wire:?}");
        }
    }

    #[test]
    fn rejects_server_illegal_number_tokens_on_encode() {
        let base = || decode(&doc()).expect("valid document").wire();
        for config in [
            "{\"ratio\":1e2}",
            "{\"ratio\":0.1234567890123456789}",
            "{\"n\":99999999999999999999999}",
            "{\"n\":0e1}",
        ] {
            let mut wire = base();
            wnode(&mut wire, "t").config = Some(config.to_owned());
            assert!(encode(&wire).is_err(), "{config}");
        }
        let mut wire = base();
        wire.edges[0].config = Some("{\"sla\":1e2}".to_owned());
        assert!(encode(&wire).is_err());
        let mut wire = base();
        wnode(&mut wire, "t").config = Some("{\"ratio\":1.5e-1}".to_owned());
        let out = encode(&wire).expect("server-valid token");
        assert_eq!(&out["nodes"][2]["config"], &json!({"ratio": 0.15}));
    }

    #[test]
    fn rejects_split_head_equal_to_join() {
        let value = json!({
            "schemaVersion": 1,
            "nodes": [
                {"id": "s", "kind": "start"},
                {"id": "sp", "kind": "split", "config": {"join": "j"}},
                {"id": "a", "kind": "task"},
                {"id": "j", "kind": "join"},
                {"id": "e", "kind": "end"}
            ],
            "edges": [
                {"id": "e1", "from": "s", "to": "sp", "kind": "next"},
                {"id": "e2", "from": "sp", "to": "a", "kind": "next"},
                {"id": "e3", "from": "sp", "to": "j", "kind": "next"},
                {"id": "e4", "from": "a", "to": "j", "kind": "next"},
                {"id": "e5", "from": "j", "to": "e", "kind": "next"}
            ]
        });
        bad(&value);
        let mut wire = decode(&split()).expect("valid split document").wire();
        wire.nodes.retain(|node| node.id != "b");
        wire.edges.retain(|edge| edge.id != "e4");
        for edge in &mut wire.edges {
            if edge.id == "e3" {
                edge.to = "j".to_owned();
            }
            if edge.id == "e5" {
                edge.from = "a".to_owned();
            }
        }
        assert!(encode(&wire).is_err());
    }

    #[test]
    fn oversized_server_valid_config_decodes() {
        let mut value = doc();
        let mut fields = Map::new();
        for index in 0..20 {
            let _ = fields.insert(format!("k{index}"), Value::String("x".repeat(1000)));
        }
        put(
            at(&mut value, "nodes", "t"),
            "config",
            Value::Object(fields),
        );
        let view = decode(&value).expect("oversized server-valid config");
        assert_eq!(encode(&view.wire()).expect("valid wire"), value);
        let mut broken = value.clone();
        broken["edges"][4]["to"] = json!("ghost");
        bad(&broken);
    }

    #[test]
    fn encode_canonicalizes_config_text() {
        let mut wire = decode(&doc()).expect("valid document").wire();
        wnode(&mut wire, "t").config = Some("{ \"b\" : 1, \"a\" : 2 }".to_owned());
        let out = encode(&wire).expect("valid wire");
        assert_eq!(&out["nodes"][2]["config"], &json!({"a": 2, "b": 1}));
        wnode(&mut wire, "t").config = Some("{\"z\":[1,true,null],\"a\":\"x\"}".to_owned());
        let back = decode(&encode(&wire).expect("valid wire"))
            .expect("valid document")
            .wire();
        assert_eq!(
            back.nodes[2].config.as_deref(),
            Some("{\"a\":\"x\",\"z\":[1,true,null]}")
        );
    }
}
