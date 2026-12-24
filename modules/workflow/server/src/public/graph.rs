pub use crate::domain::graph_condition::{
    ConditionFieldPolicy, ConditionLimits, GraphCondition, GraphConditionError, condition_holds,
    validate_condition,
};
use crate::domain::graph_document::MAX_ID_CHARS;
pub use crate::domain::graph_document::{
    EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind, SubflowPin,
};
use erpx_platform_shared_server::public::BusinessError;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GraphError {
    Document(BusinessError),
    Condition(GraphConditionError),
    Binding(&'static str),
}

impl GraphError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Document(error) => error.code,
            Self::Condition(GraphConditionError::FieldDenied(_)) => "GRAPH_FIELD_DENIED",
            Self::Condition(_) => "GRAPH_CONDITION_INVALID",
            Self::Binding(_) => "GRAPH_CONDITION_BINDING_INVALID",
        }
    }
}

fn binding_error(reason: &'static str) -> GraphError {
    GraphError::Binding(reason)
}

impl From<BusinessError> for GraphError {
    fn from(error: BusinessError) -> Self {
        Self::Document(error)
    }
}

impl From<GraphConditionError> for GraphError {
    fn from(error: GraphConditionError) -> Self {
        Self::Condition(error)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompiledGraph {
    document: GraphDocument,
    conditions: Vec<(String, GraphCondition)>,
}

impl CompiledGraph {
    pub fn document(&self) -> &GraphDocument {
        &self.document
    }

    pub fn conditions(&self) -> &[(String, GraphCondition)] {
        &self.conditions
    }

    pub fn condition(&self, id: &str) -> Option<&GraphCondition> {
        self.conditions
            .iter()
            .find(|(condition_id, _)| condition_id == id)
            .map(|(_, condition)| condition)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConditionBinding<'a> {
    pub id: &'a str,
    pub json: &'a str,
}

pub fn validate_graph_bytes(bytes: &[u8]) -> Result<GraphDocument, GraphError> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        GraphError::Document(BusinessError::invalid(
            "GRAPH_DOCUMENT_INVALID",
            "Provide a valid versioned workflow graph document.",
        ))
    })?;
    let document = GraphDocument::parse(text)?;
    document.validate()?;
    Ok(document)
}

pub fn compile_condition(
    json: &str,
    policy: &ConditionFieldPolicy,
    limits: &ConditionLimits,
) -> Result<GraphCondition, GraphError> {
    let condition = GraphCondition::parse_json(json, limits)?;
    validate_condition(&condition, policy, limits)?;
    Ok(condition)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MAX_ID_CHARS
        && !id.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn condition_ids(document: &GraphDocument) -> Result<Vec<String>, GraphError> {
    let mut ids = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for node in &document.nodes {
        if node.kind != NodeKind::Condition {
            continue;
        }
        let id = node
            .config
            .as_ref()
            .and_then(|config| config.get("conditionId"))
            .and_then(|value| value.as_str())
            .filter(|id| valid_id(id))
            .ok_or_else(|| binding_error("condition_id"))?;
        if !seen.insert(id) {
            return Err(binding_error("duplicate"));
        }
        ids.push(id.to_string());
    }
    Ok(ids)
}

pub fn compile_graph(
    bytes: &[u8],
    bindings: &[ConditionBinding<'_>],
    policy: &ConditionFieldPolicy,
    limits: &ConditionLimits,
) -> Result<CompiledGraph, GraphError> {
    let document = validate_graph_bytes(bytes)?;
    let required = condition_ids(&document)?;
    let required_set: HashSet<&str> = required.iter().map(String::as_str).collect();
    let mut by_id: HashMap<&str, &str> = HashMap::with_capacity(required.len());
    let mut total = 0usize;
    for binding in bindings {
        if !valid_id(binding.id) {
            return Err(binding_error("condition_id"));
        }
        if !required_set.contains(binding.id) {
            return Err(binding_error("unused"));
        }
        if by_id.insert(binding.id, binding.json).is_some() {
            return Err(binding_error("duplicate"));
        }
        total = total
            .checked_add(binding.id.len())
            .and_then(|sum| sum.checked_add(binding.json.len()))
            .ok_or(GraphError::Condition(GraphConditionError::LimitExceeded(
                "total_bytes",
            )))?;
        if total > limits.max_total_bytes {
            return Err(GraphError::Condition(GraphConditionError::LimitExceeded(
                "total_bytes",
            )));
        }
    }
    for id in &required {
        if !by_id.contains_key(id.as_str()) {
            return Err(binding_error("missing"));
        }
    }
    let mut compiled = Vec::with_capacity(required.len());
    for id in &required {
        let json = by_id[id.as_str()];
        compiled.push((id.clone(), compile_condition(json, policy, limits)?));
    }
    Ok(CompiledGraph {
        document,
        conditions: compiled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_document::{EdgeKind, GraphEdge, GraphNode, SCHEMA_VERSION};
    use serde_json::json;

    const AMT: &str = "{\"kind\":\"compare\",\"field\":\"amt\",\
        \"operator\":\"greaterThanOrEqual\",\"value\":42}";

    fn node(id: &str, kind: NodeKind) -> GraphNode {
        GraphNode {
            id: id.into(),
            kind,
            label: None,
            config: None,
        }
    }

    fn edge(id: &str, from: &str, to: &str, kind: EdgeKind) -> GraphEdge {
        GraphEdge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind,
            label: None,
            config: None,
        }
    }

    fn valid() -> GraphDocument {
        let mut gate = node("c", NodeKind::Condition);
        gate.config = Some(json!({ "conditionId": "route-1" }));
        let mut iteration = node("l", NodeKind::Loop);
        iteration.config = Some(json!({ "maxIterations": 3 }));
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                gate,
                node("t", NodeKind::Task),
                iteration,
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c", EdgeKind::Next),
                edge("e2", "c", "t", EdgeKind::Next),
                edge("e3", "t", "l", EdgeKind::Back),
                edge("e4", "c", "l", EdgeKind::Next),
                edge("e5", "l", "e", EdgeKind::Next),
            ],
        )
        .unwrap()
    }

    fn raw(document: &GraphDocument) -> Vec<u8> {
        serde_json::to_string(document).unwrap().into_bytes()
    }

    fn bad_loop() -> Vec<u8> {
        let mut document = valid();
        document.nodes[3].config = Some(json!({ "maxIterations": 0 }));
        raw(&document)
    }

    fn policy() -> ConditionFieldPolicy {
        ConditionFieldPolicy::new(&["amt", "st"]).with_denied(&["secret"])
    }

    fn limits() -> ConditionLimits {
        ConditionLimits::default()
    }

    fn code<T: std::fmt::Debug>(result: Result<T, GraphError>) -> &'static str {
        result.unwrap_err().code()
    }

    fn denied(field: &str) -> GraphError {
        GraphError::Condition(GraphConditionError::FieldDenied(field.to_string()))
    }

    #[test]
    fn accepts_valid_graph_bytes_with_bounded_loop() {
        let document = validate_graph_bytes(&raw(&valid())).unwrap();
        assert_eq!(document, valid());
        assert_eq!(document.schema_version, SCHEMA_VERSION);
        assert_eq!(document.node("l").unwrap().kind, NodeKind::Loop);
    }

    #[test]
    fn rejects_invalid_graph_bytes() {
        assert_eq!(
            code(validate_graph_bytes(&bad_loop())),
            "GRAPH_DOCUMENT_INVALID"
        );
        assert_eq!(
            code(validate_graph_bytes(&[0xff, 0xfe])),
            "GRAPH_DOCUMENT_INVALID"
        );
        assert_eq!(
            code(validate_graph_bytes(b"not json")),
            "GRAPH_DOCUMENT_INVALID"
        );
        assert_eq!(code(validate_graph_bytes(b"")), "GRAPH_DOCUMENT_INVALID");
        let text = String::from_utf8(raw(&valid()))
            .unwrap()
            .replace("\"schemaVersion\":1", "\"schemaVersion\":2");
        assert_eq!(
            code(validate_graph_bytes(text.as_bytes())),
            "GRAPH_VERSION_UNSUPPORTED"
        );
    }

    #[test]
    fn compiles_allowed_condition() {
        assert_eq!(
            compile_condition(AMT, &policy(), &limits()),
            Ok(GraphCondition::parse_json(AMT, &limits()).unwrap())
        );
        let nested = "{\"kind\":\"and\",\"children\":[\
            {\"kind\":\"not\",\"child\":{\"kind\":\"compare\",\"field\":\"amt\",\
            \"operator\":\"lessThan\",\"value\":42}},\
            {\"kind\":\"in\",\"field\":\"st\",\"values\":[\"paid\",\"open\"]}]}";
        assert!(compile_condition(nested, &policy(), &limits()).is_ok());
    }

    #[test]
    fn rejects_hidden_fields_under_nested_negation() {
        let nested = "{\"kind\":\"not\",\"child\":{\"kind\":\"and\",\"children\":[\
            {\"kind\":\"literal\",\"value\":true},\
            {\"kind\":\"not\",\"child\":{\"kind\":\"compare\",\"field\":\"secret\",\
            \"operator\":\"equal\",\"value\":1}}]}}";
        assert_eq!(
            compile_condition(nested, &policy(), &limits()),
            Err(denied("secret"))
        );
        let listed = "{\"kind\":\"in\",\"field\":\"secret\",\"values\":[1]}";
        assert_eq!(
            compile_condition(listed, &policy(), &limits()),
            Err(denied("secret"))
        );
        let null_check = "{\"kind\":\"not\",\"child\":{\"kind\":\"isNull\",\
            \"field\":\"secret\",\"negated\":false}}";
        assert_eq!(
            compile_condition(null_check, &policy(), &limits()),
            Err(denied("secret"))
        );
        assert_eq!(
            code(compile_condition(nested, &policy(), &limits())),
            "GRAPH_FIELD_DENIED"
        );
    }

    #[test]
    fn rejects_unlisted_fields_and_denied_even_when_allowed() {
        let unlisted =
            "{\"kind\":\"compare\",\"field\":\"note\",\"operator\":\"equal\",\"value\":\"open\"}";
        assert_eq!(
            code(compile_condition(unlisted, &policy(), &limits())),
            "GRAPH_FIELD_DENIED"
        );
        let both = ConditionFieldPolicy::new(&["amt"]).with_denied(&["amt"]);
        assert_eq!(
            code(compile_condition(AMT, &both, &limits())),
            "GRAPH_FIELD_DENIED"
        );
    }

    #[test]
    fn rejects_malformed_conditions_and_compiles_literal_with_empty_policy() {
        for input in [
            "not json",
            "",
            "{\"kind\":\"unknown\",\"value\":true}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"eval\",\"value\":42}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\
             \"value\":42,\"script\":\"run()\"}",
            "{\"kind\":\"not\",\"child\":{\"kind\":\"literal\",\"value\":true},\
             \"expression\":\"x\"}",
        ] {
            assert_eq!(
                code(compile_condition(input, &policy(), &limits())),
                "GRAPH_CONDITION_INVALID",
                "{input}"
            );
        }
        let empty = ConditionFieldPolicy::new(&[]);
        assert_eq!(
            compile_condition("{\"kind\":\"literal\",\"value\":true}", &empty, &limits()),
            Ok(GraphCondition::Literal(true))
        );
        assert_eq!(
            code(compile_condition(AMT, &empty, &limits())),
            "GRAPH_FIELD_DENIED"
        );
    }

    fn bind<'a>(id: &'a str, json: &'a str) -> ConditionBinding<'a> {
        ConditionBinding { id, json }
    }

    fn valid_two() -> GraphDocument {
        let mut first = node("c", NodeKind::Condition);
        first.config = Some(json!({ "conditionId": "route-1" }));
        let mut second = node("x", NodeKind::Condition);
        second.config = Some(json!({ "conditionId": "route-2" }));
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                first,
                second,
                node("t", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "c", EdgeKind::Next),
                edge("e2", "c", "x", EdgeKind::Next),
                edge("e3", "c", "t", EdgeKind::Next),
                edge("e4", "x", "t", EdgeKind::Next),
                edge("e5", "x", "e", EdgeKind::Next),
                edge("e6", "t", "e", EdgeKind::Next),
            ],
        )
        .unwrap()
    }

    fn plain() -> GraphDocument {
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t", EdgeKind::Next),
                edge("e2", "t", "e", EdgeKind::Next),
            ],
        )
        .unwrap()
    }

    #[test]
    fn compile_condition_validates_policy_without_evaluating() {
        let mismatched = "{\"kind\":\"compare\",\"field\":\"amt\",\
            \"operator\":\"equal\",\"value\":\"42\"}";
        assert!(compile_condition(mismatched, &policy(), &limits()).is_ok());
    }

    #[test]
    fn compile_graph_validates_document_before_conditions() {
        let compiled = compile_graph(
            &raw(&valid()),
            &[bind("route-1", AMT)],
            &policy(),
            &limits(),
        )
        .unwrap();
        assert_eq!(compiled.document(), &valid());
        assert_eq!(
            compiled.condition("route-1"),
            Some(&GraphCondition::parse_json(AMT, &limits()).unwrap())
        );
        assert_eq!(compiled.condition("ghost"), None);
        assert_eq!(compiled.conditions().len(), 1);
        assert_eq!(compiled.conditions()[0].0, "route-1");
        let hidden = "{\"kind\":\"not\",\"child\":{\"kind\":\"compare\",\"field\":\"secret\",\
             \"operator\":\"equal\",\"value\":1}}";
        assert_eq!(
            code(compile_graph(
                &bad_loop(),
                &[bind("route-1", hidden)],
                &policy(),
                &limits()
            )),
            "GRAPH_DOCUMENT_INVALID"
        );
        assert_eq!(
            code(compile_graph(
                &raw(&valid()),
                &[bind("route-1", "not json")],
                &policy(),
                &limits()
            )),
            "GRAPH_CONDITION_INVALID"
        );
        assert_eq!(
            code(compile_graph(
                &raw(&valid()),
                &[bind("route-1", hidden)],
                &policy(),
                &limits()
            )),
            "GRAPH_FIELD_DENIED"
        );
    }

    #[test]
    fn compile_graph_binds_by_id_not_position() {
        let paid =
            "{\"kind\":\"compare\",\"field\":\"st\",\"operator\":\"equal\",\"value\":\"paid\"}";
        let compiled = compile_graph(
            &raw(&valid_two()),
            &[bind("route-2", paid), bind("route-1", AMT)],
            &policy(),
            &limits(),
        )
        .unwrap();
        assert_eq!(
            compiled.condition("route-1"),
            Some(&GraphCondition::parse_json(AMT, &limits()).unwrap())
        );
        assert_eq!(
            compiled.condition("route-2"),
            Some(&GraphCondition::parse_json(paid, &limits()).unwrap())
        );
        assert_eq!(compiled.conditions().len(), 2);
        assert_eq!(compiled.conditions()[0].0, "route-1");
        assert_eq!(compiled.conditions()[1].0, "route-2");
    }

    #[test]
    fn compile_graph_rejects_missing_duplicate_and_unused_bindings() {
        let bytes = raw(&valid());
        assert_eq!(
            compile_graph(&bytes, &[], &policy(), &limits()),
            Err(GraphError::Binding("missing"))
        );
        assert_eq!(
            code(compile_graph(&bytes, &[], &policy(), &limits())),
            "GRAPH_CONDITION_BINDING_INVALID"
        );
        assert_eq!(
            compile_graph(
                &bytes,
                &[bind("route-1", AMT), bind("route-1", AMT)],
                &policy(),
                &limits()
            ),
            Err(GraphError::Binding("duplicate"))
        );
        assert_eq!(
            compile_graph(
                &bytes,
                &[bind("route-1", AMT), bind("ghost", AMT)],
                &policy(),
                &limits()
            ),
            Err(GraphError::Binding("unused"))
        );
        assert_eq!(
            compile_graph(&bytes, &[bind("ghost", AMT)], &policy(), &limits()),
            Err(GraphError::Binding("unused"))
        );
        for id in ["", "has space", "tab\tid"] {
            assert_eq!(
                code(compile_graph(
                    &bytes,
                    &[bind(id, AMT)],
                    &policy(),
                    &limits()
                )),
                "GRAPH_CONDITION_BINDING_INVALID",
                "{id:?}"
            );
        }
        let long_id = "x".repeat(crate::domain::graph_document::MAX_ID_CHARS + 1);
        assert_eq!(
            code(compile_graph(
                &bytes,
                &[bind(&long_id, AMT)],
                &policy(),
                &limits()
            )),
            "GRAPH_CONDITION_BINDING_INVALID"
        );
    }

    #[test]
    fn compile_graph_rejects_bad_condition_ids_in_document() {
        for config in [
            json!({}),
            json!({ "conditionId": 42 }),
            json!({ "conditionId": "" }),
            json!({ "conditionId": "has space" }),
            json!({ "ConditionId": "route-1" }),
            json!({ "conditionId": null }),
        ] {
            let mut document = valid();
            document.nodes[1].config = Some(config.clone());
            assert_eq!(
                compile_graph(
                    &raw(&document),
                    &[bind("route-1", AMT)],
                    &policy(),
                    &limits()
                ),
                Err(GraphError::Binding("condition_id")),
                "{config}"
            );
        }
        let mut document = valid_two();
        document.nodes[2].config = Some(json!({ "conditionId": "route-1" }));
        assert_eq!(
            compile_graph(
                &raw(&document),
                &[bind("route-1", AMT)],
                &policy(),
                &limits()
            ),
            Err(GraphError::Binding("duplicate"))
        );
    }

    #[test]
    fn compile_graph_enforces_total_binding_size() {
        let bytes = raw(&valid());
        let total = AMT.len() + "route-1".len();
        let exact = ConditionLimits {
            max_total_bytes: total,
            ..ConditionLimits::default()
        };
        assert!(compile_graph(&bytes, &[bind("route-1", AMT)], &policy(), &exact).is_ok());
        let under = ConditionLimits {
            max_total_bytes: total - 1,
            ..ConditionLimits::default()
        };
        assert_eq!(
            compile_graph(&bytes, &[bind("route-1", AMT)], &policy(), &under),
            Err(GraphError::Condition(GraphConditionError::LimitExceeded(
                "total_bytes"
            )))
        );
        assert_eq!(
            code(compile_graph(
                &bytes,
                &[bind("route-1", AMT)],
                &policy(),
                &under
            )),
            "GRAPH_CONDITION_INVALID"
        );
    }

    #[test]
    fn compile_graph_without_condition_nodes_needs_no_bindings() {
        let bytes = raw(&plain());
        let compiled = compile_graph(&bytes, &[], &policy(), &limits()).unwrap();
        assert!(compiled.conditions().is_empty());
        assert_eq!(compiled.condition("route-1"), None);
        assert_eq!(
            compile_graph(&bytes, &[bind("route-1", AMT)], &policy(), &limits()),
            Err(GraphError::Binding("unused"))
        );
    }

    fn sub_digest() -> String {
        "a".repeat(64)
    }

    fn subflow_doc() -> GraphDocument {
        let mut subflow = node("sub", NodeKind::Subflow);
        subflow.config = Some(json!({
            "workflowId": "w-child",
            "version": 1,
            "digest": sub_digest(),
        }));
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                subflow,
                node("e", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "sub", EdgeKind::Next),
                edge("e2", "sub", "e", EdgeKind::Next),
            ],
        )
        .unwrap()
    }

    fn expected_pin() -> SubflowPin {
        SubflowPin {
            workflow_id: "w-child".into(),
            version: 1,
            digest: sub_digest(),
        }
    }

    #[test]
    fn public_validated_graph_roundtrip_preserves_subflow_pin() {
        let document = subflow_doc();
        let encoded = document.encode().unwrap();
        let parsed = validate_graph_bytes(encoded.as_bytes()).unwrap();
        assert_eq!(parsed, document);
        assert_eq!(validate_graph_bytes(&raw(&document)).unwrap(), document);
        let pin: SubflowPin = parsed.subflow_pin("sub").unwrap();
        let canonical: crate::domain::graph_document::SubflowPin = pin.clone();
        assert_eq!(pin, expected_pin());
        assert_eq!(canonical, expected_pin());
        assert_eq!(parsed.subflow_pin("s"), None);
        assert_eq!(parsed.subflow_pin("ghost"), None);
        let compiled = compile_graph(&raw(&document), &[], &policy(), &limits()).unwrap();
        assert_eq!(compiled.document(), &document);
        assert_eq!(compiled.document().subflow_pin("sub"), Some(expected_pin()));
    }

    #[test]
    fn public_validated_graph_denies_malformed_child_pin() {
        let dig = sub_digest();
        let upper = "A".repeat(64);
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
            Some(json!({ "WorkflowId": "w-child", "version": 1, "digest": dig })),
            Some(json!({ "workflowId": "", "version": 1, "digest": dig })),
            Some(json!({ "workflowId": "has space", "version": 1, "digest": dig })),
            Some(json!({ "workflowId": 7, "version": 1, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": 0, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": -1, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": 1.0, "digest": dig })),
            Some(json!({ "workflowId": "w-child", "version": "1", "digest": dig })),
            Some(json!({
                "workflowId": "w-child", "version": 4294967296u64, "digest": dig
            })),
            Some(json!({
                "workflowId": "w-child", "version": 1, "digest": "a".repeat(63)
            })),
            Some(json!({
                "workflowId": "w-child", "version": 1, "digest": "a".repeat(65)
            })),
            Some(json!({ "workflowId": "w-child", "version": 1, "digest": upper })),
            Some(json!({
                "workflowId": "w-child", "version": 1, "digest": "g".repeat(64)
            })),
            Some(json!({ "workflowId": "w-child", "version": 1, "digest": 42 })),
        ] {
            let mut document = subflow_doc();
            document.nodes[1].config = config.clone();
            assert_eq!(
                code(validate_graph_bytes(&raw(&document))),
                "GRAPH_DOCUMENT_INVALID",
                "{config:?}"
            );
            assert_eq!(
                code(compile_graph(&raw(&document), &[], &policy(), &limits())),
                "GRAPH_DOCUMENT_INVALID",
                "{config:?}"
            );
            assert_eq!(document.subflow_pin("sub"), None, "{config:?}");
        }
    }
}
