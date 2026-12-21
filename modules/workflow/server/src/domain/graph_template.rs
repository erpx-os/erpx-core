use super::graph_action::{
    compile_actions, ActionBinding, ActionCataloguePort, CompiledActions, GraphActionError,
};
use super::graph_document::{GraphDocument, NodeKind};
use super::routing_attention::FlowKind;
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_NAME_CHARS: usize = 512;
pub const MAX_CAPABILITIES: usize = 512;

const MAX_SCAN_DEPTH: usize = 64;
const SCRIPT_KEYS: [&str; 4] = ["script", "expression", "eval", "code"];
const SECRET_EXACT: [&str; 28] = [
    "script",
    "expression",
    "eval",
    "code",
    "secret",
    "password",
    "passwd",
    "pwd",
    "token",
    "authtoken",
    "accesstoken",
    "refreshtoken",
    "sessiontoken",
    "bearertoken",
    "apikey",
    "apisecret",
    "credential",
    "credentials",
    "privatekey",
    "secretkey",
    "accesskey",
    "clientsecret",
    "signingkey",
    "signingsecret",
    "encryptionkey",
    "databaseurl",
    "connectionstring",
    "auth",
];
const SECRET_PARTS: [&str; 7] = [
    "secret",
    "password",
    "passwd",
    "credential",
    "privatekey",
    "apikey",
    "connectionstring",
];
const ACTIVATION_KEYS: [&str; 20] = [
    "active",
    "isactive",
    "enabled",
    "isenabled",
    "enable",
    "activate",
    "activated",
    "activation",
    "status",
    "state",
    "running",
    "paused",
    "checkpoint",
    "lease",
    "leasetoken",
    "runid",
    "executionid",
    "currentnode",
    "resumetoken",
    "startedat",
];

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_INVALID",
        "Provide a valid portable graph template with versioned topology and capabilities.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph template schema version.",
    )
}

fn secret() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_SECRET_REJECTED",
        "Remove secret or denied material from the graph template.",
    )
}

fn untrusted() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_UNTRUSTED_ACTION",
        "Map every template capability to a published action in the target catalogue.",
    )
}

fn stale() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_STALE_ACTION",
        "Map every template capability to the published action schema version.",
    )
}

fn remap_invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_REMAP_INVALID",
        "Provide exactly one explicit capability remap per template capability.",
    )
}

fn activation() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_ACTIVATION_REJECTED",
        "Remove activation or runtime state from the graph template.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn valid_name(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= MAX_NAME_CHARS
        && !value.chars().any(char::is_control)
}

fn valid_field(value: &str) -> bool {
    valid_id(value)
        && !SCRIPT_KEYS
            .iter()
            .any(|blocked| value.trim().eq_ignore_ascii_case(blocked))
}

fn key_norm(key: &str) -> String {
    key.trim()
        .to_lowercase()
        .chars()
        .filter(|c| *c != '_' && *c != '-')
        .collect()
}

fn secret_key(key: &str) -> bool {
    let norm = key_norm(key);
    SECRET_EXACT.contains(&norm.as_str()) || SECRET_PARTS.iter().any(|part| norm.contains(part))
}

fn activation_key(key: &str) -> bool {
    ACTIVATION_KEYS.contains(&key_norm(key).as_str())
}

fn check_activation(value: &Value, depth: usize) -> Result<(), BusinessError> {
    if depth > MAX_SCAN_DEPTH {
        return Err(invalid());
    }
    match value {
        Value::Array(items) => {
            for item in items {
                check_activation(item, depth + 1)?;
            }
            Ok(())
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                if activation_key(key) {
                    return Err(activation());
                }
                check_activation(item, depth + 1)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_config_keys(
    value: &Value,
    denied: &HashSet<&str>,
    depth: usize,
) -> Result<(), BusinessError> {
    if depth > MAX_SCAN_DEPTH {
        return Err(invalid());
    }
    match value {
        Value::Array(items) => {
            for item in items {
                check_config_keys(item, denied, depth + 1)?;
            }
            Ok(())
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                if secret_key(key) || denied.contains(key.as_str()) {
                    return Err(secret());
                }
                if activation_key(key) {
                    return Err(activation());
                }
                check_config_keys(item, denied, depth + 1)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_document_configs(
    document: &GraphDocument,
    denied: &HashSet<&str>,
) -> Result<(), BusinessError> {
    for node in &document.nodes {
        if let Some(config) = &node.config {
            check_config_keys(config, denied, 0)?;
        }
    }
    for edge in &document.edges {
        if let Some(config) = &edge.config {
            check_config_keys(config, denied, 0)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawCapability")]
pub struct TemplateCapability {
    node_id: String,
    owner: String,
    action: String,
    schema_version: u32,
    fields: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawCapability {
    node_id: String,
    owner: String,
    action: String,
    schema_version: u32,
    fields: Vec<String>,
}

fn canonical_fields(mut fields: Vec<String>) -> Result<Vec<String>, BusinessError> {
    let mut seen: HashSet<&str> = HashSet::with_capacity(fields.len());
    for field in fields.iter() {
        if !valid_field(field) || !seen.insert(field.as_str()) {
            return Err(invalid());
        }
    }
    fields.sort();
    Ok(fields)
}

impl TemplateCapability {
    fn new(
        node_id: &str,
        owner: FlowKind,
        action: &str,
        schema_version: u32,
        fields: Vec<String>,
    ) -> Result<Self, BusinessError> {
        if !valid_id(node_id) || !valid_id(action) || schema_version == 0 {
            return Err(invalid());
        }
        Ok(Self {
            node_id: node_id.to_owned(),
            owner: owner.as_str().to_owned(),
            action: action.to_owned(),
            schema_version,
            fields: canonical_fields(fields)?,
        })
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn action(&self) -> &str {
        &self.action
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn fields(&self) -> &[String] {
        &self.fields
    }
}

impl TryFrom<RawCapability> for TemplateCapability {
    type Error = BusinessError;

    fn try_from(raw: RawCapability) -> Result<Self, BusinessError> {
        let owner = FlowKind::parse(&raw.owner).ok_or_else(invalid)?;
        Self::new(
            &raw.node_id,
            owner,
            &raw.action,
            raw.schema_version,
            raw.fields,
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityRemap {
    pub node_id: String,
    pub to_owner: String,
    pub to_action: String,
    pub to_schema_version: u32,
    pub fields: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawGraphTemplate")]
pub struct GraphTemplate {
    schema_version: u32,
    id: String,
    name: String,
    document: GraphDocument,
    capabilities: Vec<TemplateCapability>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawGraphTemplate {
    schema_version: u32,
    id: String,
    name: String,
    document: GraphDocument,
    capabilities: Vec<RawCapability>,
}

impl TryFrom<RawGraphTemplate> for GraphTemplate {
    type Error = BusinessError;

    fn try_from(raw: RawGraphTemplate) -> Result<Self, BusinessError> {
        let mut capabilities = Vec::with_capacity(raw.capabilities.len());
        for capability in raw.capabilities {
            capabilities.push(TemplateCapability::try_from(capability)?);
        }
        capabilities.sort_by(|left, right| left.node_id.cmp(&right.node_id));
        let template = Self {
            schema_version: raw.schema_version,
            id: raw.id,
            name: raw.name,
            document: raw.document,
            capabilities,
        };
        template.validate()?;
        Ok(template)
    }
}

impl GraphTemplate {
    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        if json.len() > MAX_BYTES {
            return Err(invalid());
        }
        let value: Value = serde_json::from_str(json).map_err(|_| invalid())?;
        check_activation(&value, 0)?;
        let raw: RawGraphTemplate = serde_json::from_str(json).map_err(|_| invalid())?;
        Self::try_from(raw)
    }

    pub fn encode(&self) -> Result<String, BusinessError> {
        self.validate()?;
        let encoded = serde_json::to_string(self).map_err(|_| invalid())?;
        if encoded.len() > MAX_BYTES {
            return Err(invalid());
        }
        Ok(encoded)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        if !valid_id(&self.id) || !valid_name(&self.name) {
            return Err(invalid());
        }
        if self.capabilities.len() > MAX_CAPABILITIES {
            return Err(invalid());
        }
        self.document.validate()?;
        let denied: HashSet<&str> = HashSet::new();
        check_document_configs(&self.document, &denied)?;
        let mut expected: HashSet<&str> = HashSet::new();
        for node in &self.document.nodes {
            if matches!(node.kind, NodeKind::Task | NodeKind::Approval) {
                expected.insert(node.id.as_str());
            }
        }
        if expected.len() != self.capabilities.len() {
            return Err(invalid());
        }
        for window in self.capabilities.windows(2) {
            if window[0].node_id >= window[1].node_id {
                return Err(invalid());
            }
        }
        for capability in &self.capabilities {
            if !expected.contains(capability.node_id.as_str())
                || FlowKind::parse(&capability.owner).is_none()
                || !valid_id(&capability.action)
                || capability.schema_version == 0
            {
                return Err(invalid());
            }
            for window in capability.fields.windows(2) {
                if window[0] >= window[1] {
                    return Err(invalid());
                }
            }
            if capability.fields.iter().any(|field| !valid_field(field)) {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn document(&self) -> &GraphDocument {
        &self.document
    }

    pub fn capabilities(&self) -> &[TemplateCapability] {
        &self.capabilities
    }
}

fn action_error(error: GraphActionError, remap: bool) -> BusinessError {
    match error {
        GraphActionError::DeniedField(_) => secret(),
        GraphActionError::Unknown { .. } => untrusted(),
        GraphActionError::Stale { .. } => stale(),
        GraphActionError::UnknownField(_)
        | GraphActionError::MissingField(_)
        | GraphActionError::TypeMismatch(_) => {
            if remap {
                remap_invalid()
            } else {
                invalid()
            }
        }
        _ => invalid(),
    }
}

pub fn export_template(
    document: &GraphDocument,
    bindings: &[ActionBinding<'_>],
    catalogue: &dyn ActionCataloguePort,
    id: &str,
    name: &str,
) -> Result<GraphTemplate, BusinessError> {
    if !valid_id(id) || !valid_name(name) {
        return Err(invalid());
    }
    document.validate()?;
    let denied: HashSet<&str> = catalogue
        .denied_fields()
        .iter()
        .map(String::as_str)
        .collect();
    check_document_configs(document, &denied)?;
    let compiled = compile_actions(document, bindings, catalogue)
        .map_err(|error| action_error(error, false))?;
    let mut capabilities = Vec::with_capacity(compiled.actions().len());
    for action in compiled.actions() {
        capabilities.push(TemplateCapability::new(
            action.node_id(),
            action.owner(),
            action.action(),
            action.schema_version(),
            action.fields().to_vec(),
        )?);
    }
    capabilities.sort_by(|left, right| left.node_id.cmp(&right.node_id));
    let template = GraphTemplate {
        schema_version: SCHEMA_VERSION,
        id: id.to_owned(),
        name: name.to_owned(),
        document: document.clone(),
        capabilities,
    };
    template.validate()?;
    Ok(template)
}

pub fn export_template_json(
    document: &GraphDocument,
    bindings: &[ActionBinding<'_>],
    catalogue: &dyn ActionCataloguePort,
    id: &str,
    name: &str,
) -> Result<String, BusinessError> {
    export_template(document, bindings, catalogue, id, name)?.encode()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportedTemplate {
    document: GraphDocument,
    compiled: CompiledActions,
}

impl ImportedTemplate {
    pub fn document(&self) -> &GraphDocument {
        &self.document
    }

    pub fn compiled(&self) -> &CompiledActions {
        &self.compiled
    }
}

struct StagedRemap {
    node_id: String,
    owner: FlowKind,
    action: String,
    schema_version: u32,
    fields: Vec<String>,
}

pub fn import_template(
    json: &str,
    catalogue: &dyn ActionCataloguePort,
    remaps: &[CapabilityRemap],
) -> Result<ImportedTemplate, BusinessError> {
    let template = GraphTemplate::parse(json)?;
    let denied: HashSet<&str> = catalogue
        .denied_fields()
        .iter()
        .map(String::as_str)
        .collect();
    check_document_configs(&template.document, &denied)?;
    if remaps.len() != template.capabilities.len() {
        return Err(remap_invalid());
    }
    let mut known: HashSet<&str> = HashSet::with_capacity(template.capabilities.len());
    for capability in &template.capabilities {
        known.insert(capability.node_id.as_str());
    }
    let mut seen: HashSet<&str> = HashSet::with_capacity(remaps.len());
    let mut staged: Vec<StagedRemap> = Vec::with_capacity(remaps.len());
    for remap in remaps {
        if !known.contains(remap.node_id.as_str()) || !seen.insert(remap.node_id.as_str()) {
            return Err(remap_invalid());
        }
        let owner = FlowKind::parse(&remap.to_owner).ok_or_else(untrusted)?;
        let published = catalogue
            .published(owner, &remap.to_action)
            .ok_or_else(untrusted)?;
        if remap.to_schema_version != published.schema_version() {
            return Err(stale());
        }
        let mut seen_fields: HashSet<&str> = HashSet::with_capacity(remap.fields.len());
        for field in remap.fields.iter() {
            if denied.contains(field.as_str()) {
                return Err(secret());
            }
            if !valid_field(field) || !seen_fields.insert(field.as_str()) {
                return Err(remap_invalid());
            }
            if !published
                .input()
                .iter()
                .any(|schema| schema.name() == field.as_str())
            {
                return Err(remap_invalid());
            }
        }
        let mut fields = remap.fields.clone();
        fields.sort();
        staged.push(StagedRemap {
            node_id: remap.node_id.clone(),
            owner,
            action: remap.to_action.clone(),
            schema_version: remap.to_schema_version,
            fields,
        });
    }
    let refs: Vec<Vec<&str>> = staged
        .iter()
        .map(|item| item.fields.iter().map(String::as_str).collect())
        .collect();
    let bindings: Vec<ActionBinding<'_>> = staged
        .iter()
        .zip(refs.iter())
        .map(|(item, fields)| ActionBinding {
            node_id: &item.node_id,
            owner: item.owner.as_str(),
            action: &item.action,
            schema_version: item.schema_version,
            fields,
        })
        .collect();
    let compiled = compile_actions(&template.document, &bindings, catalogue)
        .map_err(|error| action_error(error, true))?;
    Ok(ImportedTemplate {
        document: template.document,
        compiled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_action::{ActionCatalogue, FieldKind, FieldSchema, PublishedAction};
    use crate::domain::graph_document::{EdgeKind, GraphEdge, GraphNode};
    use serde_json::json;

    fn field(name: &str, kind: FieldKind, required: bool) -> FieldSchema {
        FieldSchema::new(name, kind, required).unwrap()
    }

    fn submit() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "submit",
            1,
            vec![
                field("amount", FieldKind::Integer, true),
                field("note", FieldKind::Text, false),
            ],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.submit".to_owned()],
            false,
        )
        .unwrap()
    }

    fn approve() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "approve",
            1,
            vec![field("decision", FieldKind::Bool, true)],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.approve".to_owned()],
            true,
        )
        .unwrap()
    }

    fn catalogue_named(denied: &str) -> ActionCatalogue {
        ActionCatalogue::new(vec![denied.to_owned()], vec![submit(), approve()]).unwrap()
    }

    fn catalogue() -> ActionCatalogue {
        catalogue_named("secret")
    }

    fn renamed_submit() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "submit_expense",
            2,
            vec![
                field("amount_cents", FieldKind::Integer, true),
                field("note", FieldKind::Text, false),
            ],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.submit".to_owned()],
            false,
        )
        .unwrap()
    }

    fn renamed_approve() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "approve_expense",
            1,
            vec![field("decision", FieldKind::Bool, true)],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.approve".to_owned()],
            true,
        )
        .unwrap()
    }

    fn target_catalogue() -> ActionCatalogue {
        ActionCatalogue::new(
            vec!["secret".to_owned()],
            vec![renamed_submit(), renamed_approve()],
        )
        .unwrap()
    }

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

    fn document() -> GraphDocument {
        let mut gate = node("c", NodeKind::Condition);
        gate.config = Some(json!({ "conditionId": "route-1" }));
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("a", NodeKind::Approval),
                gate,
                node("e", NodeKind::End),
                node("e2", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "a"),
                edge("e3", "a", "c"),
                edge("e4", "c", "e"),
                edge("e5", "c", "e2"),
            ],
        )
        .unwrap()
    }

    fn bind<'a>(
        node_id: &'a str,
        action: &'a str,
        version: u32,
        fields: &'a [&'a str],
    ) -> ActionBinding<'a> {
        ActionBinding {
            node_id,
            owner: "expense",
            action,
            schema_version: version,
            fields,
        }
    }

    fn bindings() -> [ActionBinding<'static>; 2] {
        [
            bind("t", "submit", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ]
    }

    fn exported() -> GraphTemplate {
        export_template(
            &document(),
            &bindings(),
            &catalogue(),
            "tpl1",
            "Expense flow",
        )
        .unwrap()
    }

    fn remap(
        node_id: &str,
        to_owner: &str,
        to_action: &str,
        to_schema_version: u32,
        fields: &[&str],
    ) -> CapabilityRemap {
        CapabilityRemap {
            node_id: node_id.to_owned(),
            to_owner: to_owner.to_owned(),
            to_action: to_action.to_owned(),
            to_schema_version,
            fields: fields.iter().map(|field| field.to_string()).collect(),
        }
    }

    fn identity_remaps(template: &GraphTemplate) -> Vec<CapabilityRemap> {
        template
            .capabilities()
            .iter()
            .map(|capability| CapabilityRemap {
                node_id: capability.node_id().to_owned(),
                to_owner: capability.owner().to_owned(),
                to_action: capability.action().to_owned(),
                to_schema_version: capability.schema_version(),
                fields: capability.fields().to_vec(),
            })
            .collect()
    }

    fn value_of(template: &GraphTemplate) -> Value {
        serde_json::from_str(&template.encode().unwrap()).unwrap()
    }

    fn text_of(value: &Value) -> String {
        serde_json::to_string(value).unwrap()
    }

    fn import_code(
        json: &str,
        catalogue: &dyn ActionCataloguePort,
        remaps: &[CapabilityRemap],
    ) -> &'static str {
        import_template(json, catalogue, remaps).unwrap_err().code
    }

    #[test]
    fn round_trip_identity_import_compiles_actions() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let parsed = GraphTemplate::parse(&encoded).unwrap();
        assert_eq!(parsed, template);
        assert_eq!(parsed.schema_version(), SCHEMA_VERSION);
        assert_eq!(parsed.id(), "tpl1");
        assert_eq!(parsed.name(), "Expense flow");
        assert_eq!(parsed.document(), &document());
        let names: Vec<&str> = parsed
            .capabilities()
            .iter()
            .map(TemplateCapability::node_id)
            .collect();
        assert_eq!(names, vec!["a", "t"]);
        let approval = &parsed.capabilities()[0];
        assert_eq!(approval.owner(), "expense");
        assert_eq!(approval.action(), "approve");
        assert_eq!(approval.schema_version(), 1);
        assert_eq!(approval.fields(), ["decision"]);
        let imported = import_template(&encoded, &catalogue(), &identity_remaps(&parsed)).unwrap();
        assert_eq!(imported.document(), &document());
        let task = imported.compiled().get("t").unwrap();
        assert_eq!(task.owner(), FlowKind::Expense);
        assert_eq!(task.action(), "submit");
        assert_eq!(task.schema_version(), 1);
        assert_eq!(task.fields(), ["amount"]);
        let gate = imported.compiled().get("a").unwrap();
        assert_eq!(gate.action(), "approve");
        assert!(gate.published().requires_separate_approver());
    }

    #[test]
    fn export_is_canonical_regardless_of_binding_order() {
        let reversed = [
            bind("a", "approve", 1, &["decision"]),
            bind("t", "submit", 1, &["amount"]),
        ];
        let encoded =
            export_template_json(&document(), &reversed, &catalogue(), "tpl1", "Expense flow")
                .unwrap();
        assert_eq!(encoded, exported().encode().unwrap());
        assert!(encoded.starts_with("{\"schemaVersion\":1,\"id\":\"tpl1\""));
    }

    #[test]
    fn export_rejects_secret_config_keys() {
        for config in [
            json!({ "secret": "x" }),
            json!({ "dbPassword": "x" }),
            json!({ "outer": { "apiSecret": "x" } }),
            json!({ "items": [{ "clientSecret": "x" }] }),
        ] {
            let mut doc = document();
            doc.nodes[1].config = Some(config);
            assert_eq!(
                export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow")
                    .unwrap_err()
                    .code,
                "GRAPH_TEMPLATE_SECRET_REJECTED"
            );
        }
        let mut doc = document();
        doc.nodes[1].config = Some(json!({ "tokenCount": 3 }));
        assert!(export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow").is_ok());
    }

    #[test]
    fn export_rejects_denied_unknown_and_stale_bindings() {
        let cat = catalogue();
        let denied = [
            bind("t", "submit", 1, &["secret"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            export_template(&document(), &denied, &cat, "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let unknown = [
            bind("t", "explode", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            export_template(&document(), &unknown, &cat, "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_UNTRUSTED_ACTION"
        );
        let stale_bindings = [
            bind("t", "submit", 99, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            export_template(&document(), &stale_bindings, &cat, "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_STALE_ACTION"
        );
        let unknown_field = [
            bind("t", "submit", 1, &["nope"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            export_template(&document(), &unknown_field, &cat, "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn export_rejects_bad_topology_and_bad_identity() {
        let orphan = GraphDocument {
            schema_version: 1,
            nodes: vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("e", NodeKind::End),
            ],
            edges: vec![edge("e1", "s", "e")],
        };
        assert_eq!(
            export_template(&orphan, &bindings(), &catalogue(), "tpl1", "Expense flow")
                .unwrap_err()
                .code,
            "GRAPH_DOCUMENT_INVALID"
        );
        for (id, name) in [
            ("has space", "Expense flow"),
            ("tpl1", "  "),
            ("tpl1", "bad\u{1}name"),
            ("", "Expense flow"),
        ] {
            assert_eq!(
                export_template(&document(), &bindings(), &catalogue(), id, name)
                    .unwrap_err()
                    .code,
                "GRAPH_TEMPLATE_INVALID"
            );
        }
    }

    #[test]
    fn import_rejects_activation_payloads() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value
            .as_object_mut()
            .unwrap()
            .insert("active".to_owned(), json!(true));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]
            .as_object_mut()
            .unwrap()
            .insert("enabled".to_owned(), json!(true));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
        );
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert("config".to_owned(), json!({ "checkpoint": "x" }));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
        );
        let mut value = value_of(&template);
        value
            .as_object_mut()
            .unwrap()
            .insert("status".to_owned(), json!("running"));
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_ACTIVATION_REJECTED"
        );
    }

    #[test]
    fn import_requires_explicit_complete_remap() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        assert_eq!(
            import_code(&encoded, &cat, &[]),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let only_task = [remap("t", "expense", "submit", 1, &["amount"])];
        assert_eq!(
            import_code(&encoded, &cat, &only_task),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let duplicate = [
            remap("t", "expense", "submit", 1, &["amount"]),
            remap("t", "expense", "submit", 1, &["amount"]),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &duplicate),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let ghost = [
            remap("ghost", "expense", "submit", 1, &["amount"]),
            remap("a", "expense", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &ghost),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
    }

    #[test]
    fn import_rejects_untrusted_and_stale_targets() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        let approve_part = remap("a", "expense", "approve", 1, &["decision"]);
        let cases: [(CapabilityRemap, &str); 4] = [
            (
                remap("t", "expense", "explode", 1, &["amount"]),
                "GRAPH_TEMPLATE_UNTRUSTED_ACTION",
            ),
            (
                remap("t", "galaxy", "submit", 1, &["amount"]),
                "GRAPH_TEMPLATE_UNTRUSTED_ACTION",
            ),
            (
                remap("t", "leave", "submit", 1, &["amount"]),
                "GRAPH_TEMPLATE_UNTRUSTED_ACTION",
            ),
            (
                remap("t", "expense", "submit", 99, &["amount"]),
                "GRAPH_TEMPLATE_STALE_ACTION",
            ),
        ];
        for (task_part, code) in cases {
            let remaps = [task_part, approve_part.clone()];
            assert_eq!(import_code(&encoded, &cat, &remaps), code);
        }
    }

    #[test]
    fn import_remaps_to_renamed_capabilities() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let remaps = [
            remap("t", "expense", "submit_expense", 2, &["amount_cents"]),
            remap("a", "expense", "approve_expense", 1, &["decision"]),
        ];
        let imported = import_template(&encoded, &target_catalogue(), &remaps).unwrap();
        let task = imported.compiled().get("t").unwrap();
        assert_eq!(task.action(), "submit_expense");
        assert_eq!(task.schema_version(), 2);
        assert_eq!(task.fields(), ["amount_cents"]);
        assert_eq!(task.owner(), FlowKind::Expense);
        let gate = imported.compiled().get("a").unwrap();
        assert_eq!(gate.action(), "approve_expense");
        assert_eq!(gate.schema_version(), 1);
        assert_eq!(gate.fields(), ["decision"]);
        let source = template
            .capabilities()
            .iter()
            .find(|item| item.node_id() == "t")
            .unwrap();
        assert_eq!(source.action(), "submit");
        assert_eq!(source.schema_version(), 1);
    }

    #[test]
    fn import_rejects_secret_unknown_and_duplicate_target_fields() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        let approve_part = remap("a", "expense", "approve", 1, &["decision"]);
        let secret_fields = [
            remap("t", "expense", "submit", 1, &["secret"]),
            approve_part.clone(),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &secret_fields),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
        let unknown_fields = [
            remap("t", "expense", "submit", 1, &["nope"]),
            approve_part.clone(),
        ];
        assert_eq!(
            import_code(&encoded, &cat, &unknown_fields),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
        let duplicate_fields = [
            remap("t", "expense", "submit", 1, &["amount", "amount"]),
            approve_part,
        ];
        assert_eq!(
            import_code(&encoded, &cat, &duplicate_fields),
            "GRAPH_TEMPLATE_REMAP_INVALID"
        );
    }

    #[test]
    fn import_rejects_target_denied_config_keys() {
        let mut doc = document();
        doc.nodes[1].config = Some(json!({ "launchCode": "x" }));
        let template =
            export_template(&doc, &bindings(), &catalogue(), "tpl1", "Expense flow").unwrap();
        let encoded = template.encode().unwrap();
        let remaps = identity_remaps(&template);
        assert_eq!(
            import_code(&encoded, &catalogue_named("launchCode"), &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
    }

    #[test]
    fn import_rejects_unknown_fields_bad_version_and_oversize() {
        let template = exported();
        let encoded = template.encode().unwrap();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), json!(true));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_INVALID"
        );
        let bumped = encoded.replace("\"schemaVersion\":1", "\"schemaVersion\":2");
        assert_eq!(
            import_code(&bumped, &cat, &remaps),
            "GRAPH_VERSION_UNSUPPORTED"
        );
        assert_eq!(
            GraphTemplate::parse(&" ".repeat(MAX_BYTES + 1))
                .unwrap_err()
                .code,
            "GRAPH_TEMPLATE_INVALID"
        );
        assert_eq!(
            GraphTemplate::parse("not json").unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_rejects_bad_topology_and_capability_mismatch() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value["document"]["edges"]
            .as_array_mut()
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_DOCUMENT_INVALID"
        );
        let mut value = value_of(&template);
        let duplicate = value["capabilities"][0].clone();
        value["capabilities"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"].as_array_mut().unwrap().remove(0);
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["owner"] = json!("galaxy");
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
        let mut value = value_of(&template);
        value["capabilities"][0]["nodeId"] = json!("c");
        assert_eq!(
            GraphTemplate::parse(&text_of(&value)).unwrap_err().code,
            "GRAPH_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_rejects_secret_config_in_payload() {
        let template = exported();
        let cat = catalogue();
        let remaps = identity_remaps(&template);
        let mut value = value_of(&template);
        value["document"]["nodes"][1]
            .as_object_mut()
            .unwrap()
            .insert("config".to_owned(), json!({ "password": "x" }));
        assert_eq!(
            import_code(&text_of(&value), &cat, &remaps),
            "GRAPH_TEMPLATE_SECRET_REJECTED"
        );
    }
}
