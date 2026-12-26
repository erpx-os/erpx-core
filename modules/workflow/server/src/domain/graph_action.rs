use super::flow_command_target::flow_command_target;
use super::graph_condition::ConditionValue;
use super::graph_document::{GraphDocument, NodeKind};
use super::routing_attention::FlowKind;
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use std::collections::HashSet;

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_ACTIONS: usize = 512;
pub const MAX_FIELDS: usize = 64;
pub const MAX_PERMISSIONS: usize = 32;
pub const MAX_DENIED_FIELDS: usize = 128;
pub const MAX_ID_CHARS: usize = 128;

const SCRIPT_KEYS: [&str; 4] = ["script", "expression", "eval", "code"];

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_ACTION_INVALID",
        "Provide a valid published action catalogue with versioned schemas.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported action catalogue version.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn field_norm(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn segments(value: &str) -> Vec<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for (index, ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(cur.to_lowercase());
                cur.clear();
            }
            continue;
        }
        if ch.is_uppercase() && !cur.is_empty() {
            let prev = chars[index - 1];
            let next_lower = chars.get(index + 1).is_some_and(|next| next.is_lowercase());
            if prev.is_lowercase() || prev.is_ascii_digit() || (prev.is_uppercase() && next_lower) {
                out.push(cur.to_lowercase());
                cur.clear();
            }
        }
        cur.push(*ch);
    }
    if !cur.is_empty() {
        out.push(cur.to_lowercase());
    }
    out
}

fn script_field(value: &str) -> bool {
    let norm = field_norm(value);
    SCRIPT_KEYS.contains(&norm.as_str())
        || segments(value)
            .iter()
            .any(|part| SCRIPT_KEYS.contains(&part.as_str()))
}

fn nested_field(value: &str) -> bool {
    value
        .chars()
        .any(|c| matches!(c, '.' | '/' | '\\' | '[' | ']'))
}

fn valid_field(value: &str) -> bool {
    valid_id(value) && !nested_field(value) && !script_field(value)
}

fn valid_denied(value: &str) -> bool {
    valid_id(value)
        && !SCRIPT_KEYS
            .iter()
            .any(|blocked| value.trim().eq_ignore_ascii_case(blocked))
}

fn denied_set(fields: &[String]) -> HashSet<String> {
    fields.iter().map(|field| field_norm(field)).collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GraphActionError {
    Invalid,
    Unknown {
        owner: String,
        action: String,
    },
    Stale {
        owner: String,
        action: String,
        bound: u32,
        published: u32,
    },
    PermissionDenied {
        permission: String,
    },
    SeparationDenied,
    DeniedField(String),
    UnknownField(String),
    MissingField(String),
    TypeMismatch(String),
    Binding(&'static str),
}

impl GraphActionError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid => "GRAPH_ACTION_INVALID",
            Self::Unknown { .. } => "GRAPH_ACTION_UNKNOWN",
            Self::Stale { .. } => "GRAPH_ACTION_STALE",
            Self::PermissionDenied { .. } => "GRAPH_ACTION_PERMISSION_DENIED",
            Self::SeparationDenied => "GRAPH_ACTION_SEPARATION_DENIED",
            Self::DeniedField(_) => "GRAPH_ACTION_FIELD_DENIED",
            Self::UnknownField(_) => "GRAPH_ACTION_UNKNOWN_FIELD",
            Self::MissingField(_) => "GRAPH_ACTION_MISSING_FIELD",
            Self::TypeMismatch(_) => "GRAPH_ACTION_TYPE_MISMATCH",
            Self::Binding(_) => "GRAPH_ACTION_BINDING_INVALID",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    Bool,
    Integer,
    Text,
}

fn value_matches(kind: FieldKind, value: &ConditionValue) -> bool {
    matches!(
        (kind, value),
        (FieldKind::Bool, ConditionValue::Boolean(_))
            | (FieldKind::Integer, ConditionValue::Integer(_))
            | (FieldKind::Text, ConditionValue::Text(_))
    )
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FieldSchema {
    pub name: String,
    pub kind: FieldKind,
    pub required: bool,
}

impl FieldSchema {
    pub fn new(name: &str, kind: FieldKind, required: bool) -> Result<Self, BusinessError> {
        if !valid_field(name) {
            return Err(invalid());
        }
        Ok(Self {
            name: name.to_owned(),
            kind,
            required,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn kind(&self) -> FieldKind {
        self.kind
    }

    pub fn required(&self) -> bool {
        self.required
    }
}

fn canonical_fields(fields: &mut [FieldSchema]) -> Result<(), BusinessError> {
    let mut seen: HashSet<&str> = HashSet::new();
    for field in fields.iter() {
        if !valid_field(&field.name) || !seen.insert(field.name.as_str()) {
            return Err(invalid());
        }
    }
    fields.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedAction {
    owner: FlowKind,
    name: String,
    schema_version: u32,
    input: Vec<FieldSchema>,
    output: Vec<FieldSchema>,
    permissions: Vec<String>,
    separate_approver: bool,
}

impl PublishedAction {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        owner: FlowKind,
        name: &str,
        schema_version: u32,
        mut input: Vec<FieldSchema>,
        mut output: Vec<FieldSchema>,
        mut permissions: Vec<String>,
        separate_approver: bool,
    ) -> Result<Self, BusinessError> {
        if !valid_id(name) || schema_version == 0 {
            return Err(invalid());
        }
        if input.len() > MAX_FIELDS || output.len() > MAX_FIELDS {
            return Err(invalid());
        }
        canonical_fields(&mut input)?;
        canonical_fields(&mut output)?;
        if permissions.is_empty() || permissions.len() > MAX_PERMISSIONS {
            return Err(invalid());
        }
        for permission in permissions.iter() {
            if !valid_id(permission) {
                return Err(invalid());
            }
        }
        permissions.sort();
        permissions.dedup();
        if permissions.is_empty() {
            return Err(invalid());
        }
        Ok(Self {
            owner,
            name: name.to_owned(),
            schema_version,
            input,
            output,
            permissions,
            separate_approver,
        })
    }

    pub fn owner(&self) -> FlowKind {
        self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn input(&self) -> &[FieldSchema] {
        &self.input
    }

    pub fn output(&self) -> &[FieldSchema] {
        &self.output
    }

    pub fn permissions(&self) -> &[String] {
        &self.permissions
    }

    pub fn requires_separate_approver(&self) -> bool {
        self.separate_approver
    }

    fn input_field(&self, name: &str) -> Option<&FieldSchema> {
        self.input.iter().find(|field| field.name == name)
    }

    fn output_field(&self, name: &str) -> Option<&FieldSchema> {
        self.output.iter().find(|field| field.name == name)
    }
}

impl Serialize for PublishedAction {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(7))?;
        map.serialize_entry("owner", self.owner.as_str())?;
        map.serialize_entry("name", &self.name)?;
        map.serialize_entry("schemaVersion", &self.schema_version)?;
        map.serialize_entry("input", &self.input)?;
        map.serialize_entry("output", &self.output)?;
        map.serialize_entry("permissions", &self.permissions)?;
        map.serialize_entry("separateApprover", &self.separate_approver)?;
        map.end()
    }
}

pub fn owner_action(
    operation: &str,
    id: &str,
    input: Option<&Value>,
) -> Option<(FlowKind, String)> {
    let target = flow_command_target(operation, id, input)?;
    Some((FlowKind::parse(&target.kind)?, target.action))
}

pub trait ActionCataloguePort {
    fn published(&self, owner: FlowKind, action: &str) -> Option<&PublishedAction>;
    fn denied_fields(&self) -> &[String];
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawAction {
    owner: String,
    name: String,
    schema_version: u32,
    input: Vec<FieldSchema>,
    output: Vec<FieldSchema>,
    permissions: Vec<String>,
    separate_approver: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawCatalogue {
    version: u32,
    denied_fields: Vec<String>,
    actions: Vec<RawAction>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawCatalogue")]
pub struct ActionCatalogue {
    version: u32,
    denied_fields: Vec<String>,
    actions: Vec<PublishedAction>,
}

impl TryFrom<RawCatalogue> for ActionCatalogue {
    type Error = BusinessError;

    fn try_from(raw: RawCatalogue) -> Result<Self, BusinessError> {
        let mut actions = Vec::with_capacity(raw.actions.len());
        for action in raw.actions {
            let owner = FlowKind::parse(&action.owner).ok_or_else(invalid)?;
            actions.push(PublishedAction::new(
                owner,
                &action.name,
                action.schema_version,
                action.input,
                action.output,
                action.permissions,
                action.separate_approver,
            )?);
        }
        Self::build(raw.version, raw.denied_fields, actions)
    }
}

impl ActionCatalogue {
    pub fn new(
        denied_fields: Vec<String>,
        actions: Vec<PublishedAction>,
    ) -> Result<Self, BusinessError> {
        Self::build(SCHEMA_VERSION, denied_fields, actions)
    }

    fn build(
        version: u32,
        mut denied_fields: Vec<String>,
        mut actions: Vec<PublishedAction>,
    ) -> Result<Self, BusinessError> {
        if version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        if denied_fields.len() > MAX_DENIED_FIELDS {
            return Err(invalid());
        }
        denied_fields.sort();
        let mut denied: HashSet<&str> = HashSet::new();
        for field in denied_fields.iter() {
            if !valid_denied(field) || !denied.insert(field.as_str()) {
                return Err(invalid());
            }
        }
        let denied_norm = denied_set(&denied_fields);
        if actions.is_empty() || actions.len() > MAX_ACTIONS {
            return Err(invalid());
        }
        let mut seen: HashSet<(&str, &str)> = HashSet::new();
        for action in actions.iter() {
            if !seen.insert((action.owner.as_str(), action.name.as_str())) {
                return Err(invalid());
            }
            for field in action.input.iter().chain(action.output.iter()) {
                if denied_norm.contains(&field_norm(&field.name)) {
                    return Err(invalid());
                }
            }
        }
        actions.sort_by(|left, right| {
            (left.owner.as_str(), &left.name).cmp(&(right.owner.as_str(), &right.name))
        });
        Ok(Self {
            version,
            denied_fields,
            actions,
        })
    }

    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        if json.len() > MAX_BYTES {
            return Err(invalid());
        }
        let raw: RawCatalogue = serde_json::from_str(json).map_err(|_| invalid())?;
        Self::try_from(raw)
    }

    pub fn encode(&self) -> Result<String, BusinessError> {
        let encoded = serde_json::to_string(self).map_err(|_| invalid())?;
        if encoded.len() > MAX_BYTES {
            return Err(invalid());
        }
        Ok(encoded)
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn denied_fields(&self) -> &[String] {
        &self.denied_fields
    }

    pub fn actions(&self) -> &[PublishedAction] {
        &self.actions
    }

    pub fn for_owner(&self, owner: FlowKind) -> impl Iterator<Item = &PublishedAction> {
        self.actions
            .iter()
            .filter(move |action| action.owner == owner)
    }

    pub fn get(&self, owner: FlowKind, action: &str) -> Option<&PublishedAction> {
        self.actions
            .iter()
            .find(|item| item.owner == owner && item.name == action)
    }
}

impl ActionCataloguePort for ActionCatalogue {
    fn published(&self, owner: FlowKind, action: &str) -> Option<&PublishedAction> {
        self.get(owner, action)
    }

    fn denied_fields(&self) -> &[String] {
        &self.denied_fields
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActionBinding<'a> {
    pub node_id: &'a str,
    pub owner: &'a str,
    pub action: &'a str,
    pub schema_version: u32,
    pub fields: &'a [&'a str],
    pub output_fields: &'a [&'a str],
}

pub type ActionRecord = [(String, ConditionValue)];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundAction {
    node_id: String,
    published: PublishedAction,
    fields: Vec<String>,
    output_fields: Vec<String>,
    denied_fields: Vec<String>,
}

impl BoundAction {
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn published(&self) -> &PublishedAction {
        &self.published
    }

    pub fn owner(&self) -> FlowKind {
        self.published.owner
    }

    pub fn action(&self) -> &str {
        &self.published.name
    }

    pub fn schema_version(&self) -> u32 {
        self.published.schema_version
    }

    pub fn fields(&self) -> &[String] {
        &self.fields
    }

    pub fn output_fields(&self) -> &[String] {
        &self.output_fields
    }

    pub fn require_invocable(
        &self,
        granted_permissions: &[String],
        actor_id: &str,
        requester_id: Option<&str>,
        input: &ActionRecord,
    ) -> Result<(), GraphActionError> {
        require_invocable_bound(
            &self.published,
            &self.denied_fields,
            Some(&self.fields),
            granted_permissions,
            actor_id,
            requester_id,
            input,
        )
    }

    pub fn validate_output(&self, output: &ActionRecord) -> Result<(), GraphActionError> {
        validate_output_bound(
            &self.published,
            &self.denied_fields,
            Some(&self.output_fields),
            output,
        )
    }

    pub fn validate_output_published(
        &self,
        catalogue: &dyn ActionCataloguePort,
        output: &ActionRecord,
    ) -> Result<(), GraphActionError> {
        let published = catalogue
            .published(self.owner(), self.action())
            .ok_or_else(|| GraphActionError::Unknown {
                owner: self.owner().as_str().to_owned(),
                action: self.action().to_owned(),
            })?;
        if published.owner() != self.owner() || published.name() != self.action() {
            return Err(GraphActionError::Unknown {
                owner: self.owner().as_str().to_owned(),
                action: self.action().to_owned(),
            });
        }
        if published != &self.published {
            return Err(GraphActionError::Stale {
                owner: self.owner().as_str().to_owned(),
                action: self.action().to_owned(),
                bound: self.published.schema_version,
                published: published.schema_version(),
            });
        }
        validate_output_bound(
            published,
            catalogue.denied_fields(),
            Some(&self.output_fields),
            output,
        )
    }

    pub fn require_invocable_published(
        &self,
        catalogue: &dyn ActionCataloguePort,
        granted_permissions: &[String],
        actor_id: &str,
        requester_id: Option<&str>,
        input: &ActionRecord,
    ) -> Result<(), GraphActionError> {
        let published = catalogue
            .published(self.owner(), self.action())
            .ok_or_else(|| GraphActionError::Unknown {
                owner: self.owner().as_str().to_owned(),
                action: self.action().to_owned(),
            })?;
        if published.owner() != self.owner() || published.name() != self.action() {
            return Err(GraphActionError::Unknown {
                owner: self.owner().as_str().to_owned(),
                action: self.action().to_owned(),
            });
        }
        if published != &self.published {
            return Err(GraphActionError::Stale {
                owner: self.owner().as_str().to_owned(),
                action: self.action().to_owned(),
                bound: self.published.schema_version,
                published: published.schema_version(),
            });
        }
        require_invocable_bound(
            published,
            catalogue.denied_fields(),
            Some(&self.fields),
            granted_permissions,
            actor_id,
            requester_id,
            input,
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompiledActions {
    actions: Vec<BoundAction>,
}

impl CompiledActions {
    pub fn actions(&self) -> &[BoundAction] {
        &self.actions
    }

    pub fn get(&self, node_id: &str) -> Option<&BoundAction> {
        self.actions.iter().find(|bound| bound.node_id == node_id)
    }
}

fn binding_error(reason: &'static str) -> GraphActionError {
    GraphActionError::Binding(reason)
}

fn check_fields(
    published: &PublishedAction,
    denied_fields: &[String],
    present: &ActionRecord,
    input_side: bool,
    bound: Option<&[String]>,
) -> Result<(), GraphActionError> {
    let denied = denied_set(denied_fields);
    let mut seen: HashSet<&str> = HashSet::new();
    for (name, value) in present {
        if denied.contains(&field_norm(name)) {
            return Err(GraphActionError::DeniedField(name.clone()));
        }
        if !valid_field(name) {
            return Err(GraphActionError::Invalid);
        }
        if !seen.insert(name.as_str()) {
            return Err(GraphActionError::Invalid);
        }
        if bound.is_some_and(|fields| !fields.iter().any(|field| field == name)) {
            return Err(GraphActionError::UnknownField(name.clone()));
        }
        let found = if input_side {
            published.input_field(name)
        } else {
            published.output_field(name)
        };
        let schema = found.ok_or_else(|| GraphActionError::UnknownField(name.clone()))?;
        if !value_matches(schema.kind, value) {
            return Err(GraphActionError::TypeMismatch(name.clone()));
        }
    }
    Ok(())
}

fn require_present(
    schema: &[FieldSchema],
    present: &ActionRecord,
    bound: Option<&[String]>,
) -> Result<(), GraphActionError> {
    for field in schema {
        if bound.is_some_and(|fields| !fields.iter().any(|name| name == &field.name)) {
            continue;
        }
        if field.required && !present.iter().any(|(name, _)| name == &field.name) {
            return Err(GraphActionError::MissingField(field.name.clone()));
        }
    }
    Ok(())
}

fn require_invocable_bound(
    published: &PublishedAction,
    denied_fields: &[String],
    bound: Option<&[String]>,
    granted_permissions: &[String],
    actor_id: &str,
    requester_id: Option<&str>,
    input: &ActionRecord,
) -> Result<(), GraphActionError> {
    if !valid_id(actor_id) {
        return Err(GraphActionError::Invalid);
    }
    for permission in published.permissions.iter() {
        if !granted_permissions.contains(permission) {
            return Err(GraphActionError::PermissionDenied {
                permission: permission.clone(),
            });
        }
    }
    if published.separate_approver {
        let separated =
            requester_id.is_some_and(|requester| valid_id(requester) && requester != actor_id);
        if !separated {
            return Err(GraphActionError::SeparationDenied);
        }
    }
    check_fields(published, denied_fields, input, true, bound)?;
    require_present(&published.input, input, bound)
}

fn validate_output_bound(
    published: &PublishedAction,
    denied_fields: &[String],
    bound: Option<&[String]>,
    output: &ActionRecord,
) -> Result<(), GraphActionError> {
    check_fields(published, denied_fields, output, false, bound)?;
    require_present(&published.output, output, bound)
}

fn requires_owner_action(kind: NodeKind) -> bool {
    match kind {
        NodeKind::Task | NodeKind::Approval => true,
        NodeKind::Start
        | NodeKind::End
        | NodeKind::Condition
        | NodeKind::Loop
        | NodeKind::Split
        | NodeKind::Join
        | NodeKind::Subflow => false,
    }
}

pub fn compile_actions(
    document: &GraphDocument,
    bindings: &[ActionBinding<'_>],
    catalogue: &dyn ActionCataloguePort,
) -> Result<CompiledActions, GraphActionError> {
    let required: Vec<&str> = document
        .nodes
        .iter()
        .filter(|node| requires_owner_action(node.kind))
        .map(|node| node.id.as_str())
        .collect();
    let denied = denied_set(catalogue.denied_fields());
    let mut by_node: std::collections::HashMap<&str, &ActionBinding<'_>> =
        std::collections::HashMap::with_capacity(required.len());
    for binding in bindings {
        if !valid_id(binding.node_id) {
            return Err(binding_error("node_id"));
        }
        if !document
            .node(binding.node_id)
            .is_some_and(|node| requires_owner_action(node.kind))
        {
            return Err(binding_error("unused"));
        }
        if binding.owner.is_empty() || !valid_id(binding.action) || binding.schema_version == 0 {
            return Err(GraphActionError::Invalid);
        }
        let mut seen_fields: HashSet<&str> = HashSet::new();
        for field in binding.fields {
            if denied.contains(&field_norm(field)) {
                return Err(GraphActionError::DeniedField(field.to_string()));
            }
            if !valid_field(field) || !seen_fields.insert(field) {
                return Err(GraphActionError::Invalid);
            }
        }
        let mut seen_output_fields: HashSet<&str> = HashSet::new();
        for field in binding.output_fields {
            if denied.contains(&field_norm(field)) {
                return Err(GraphActionError::DeniedField(field.to_string()));
            }
            if !valid_field(field) || !seen_output_fields.insert(field) {
                return Err(GraphActionError::Invalid);
            }
        }
        if by_node.insert(binding.node_id, binding).is_some() {
            return Err(binding_error("duplicate"));
        }
    }
    for node_id in &required {
        if !by_node.contains_key(node_id) {
            return Err(binding_error("missing"));
        }
    }
    let denied_fields = catalogue.denied_fields().to_vec();
    let mut compiled = Vec::with_capacity(required.len());
    for node_id in &required {
        let binding = by_node[node_id];
        let owner = FlowKind::parse(binding.owner).ok_or_else(|| GraphActionError::Unknown {
            owner: binding.owner.to_owned(),
            action: binding.action.to_owned(),
        })?;
        let published = catalogue.published(owner, binding.action).ok_or_else(|| {
            GraphActionError::Unknown {
                owner: binding.owner.to_owned(),
                action: binding.action.to_owned(),
            }
        })?;
        if published.owner != owner || published.name != binding.action {
            return Err(GraphActionError::Unknown {
                owner: binding.owner.to_owned(),
                action: binding.action.to_owned(),
            });
        }
        if binding.schema_version != published.schema_version {
            return Err(GraphActionError::Stale {
                owner: binding.owner.to_owned(),
                action: binding.action.to_owned(),
                bound: binding.schema_version,
                published: published.schema_version,
            });
        }
        for field in binding.fields {
            if published.input_field(field).is_none() {
                return Err(GraphActionError::UnknownField(field.to_string()));
            }
        }
        for field in binding.output_fields {
            if published.output_field(field).is_none() {
                return Err(GraphActionError::UnknownField(field.to_string()));
            }
        }
        for field in published.input.iter() {
            if field.required && !binding.fields.iter().any(|bound| bound == &field.name) {
                return Err(GraphActionError::MissingField(field.name.clone()));
            }
        }
        if binding.output_fields.is_empty() && !published.output.is_empty() {
            return Err(binding_error("output_fields"));
        }
        let output_fields = binding
            .output_fields
            .iter()
            .map(|field| field.to_string())
            .collect();
        compiled.push(BoundAction {
            node_id: node_id.to_string(),
            published: published.clone(),
            fields: binding
                .fields
                .iter()
                .map(|field| field.to_string())
                .collect(),
            output_fields,
            denied_fields: denied_fields.clone(),
        });
    }
    Ok(CompiledActions { actions: compiled })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_document::{EdgeKind, GraphEdge, GraphNode, SubflowPin};
    use serde_json::json;

    fn field(name: &str, kind: FieldKind, required: bool) -> FieldSchema {
        FieldSchema::new(name, kind, required).unwrap()
    }

    fn submit(schema_version: u32) -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "submit",
            schema_version,
            vec![
                field("note", FieldKind::Text, false),
                field("amount", FieldKind::Integer, true),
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

    fn catalogue() -> ActionCatalogue {
        ActionCatalogue::new(vec!["secret".to_owned()], vec![submit(1), approve()]).unwrap()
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

    fn subflow_document() -> GraphDocument {
        let mut gate = node("c", NodeKind::Condition);
        gate.config = Some(json!({ "conditionId": "route-1" }));
        GraphDocument::new(
            vec![
                node("s", NodeKind::Start),
                node("t", NodeKind::Task),
                node("a", NodeKind::Approval),
                subflow_node("sub"),
                gate,
                node("e", NodeKind::End),
                node("e2", NodeKind::End),
            ],
            vec![
                edge("e1", "s", "t"),
                edge("e2", "t", "a"),
                edge("e3", "a", "sub"),
                edge("e4", "sub", "c"),
                edge("e5", "c", "e"),
                edge("e6", "c", "e2"),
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
            output_fields: &["receipt"],
        }
    }

    fn bind_out<'a>(
        node_id: &'a str,
        action: &'a str,
        version: u32,
        fields: &'a [&'a str],
        output_fields: &'a [&'a str],
    ) -> ActionBinding<'a> {
        ActionBinding {
            node_id,
            owner: "expense",
            action,
            schema_version: version,
            fields,
            output_fields,
        }
    }

    fn publish() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "publish",
            1,
            vec![field("amount", FieldKind::Integer, true)],
            vec![
                field("receipt", FieldKind::Text, true),
                field("audit", FieldKind::Text, true),
            ],
            vec!["expense.publish".to_owned()],
            false,
        )
        .unwrap()
    }

    fn valid_bindings<'a>() -> [ActionBinding<'a>; 2] {
        [
            bind("t", "submit", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ]
    }

    fn record(items: &[(&str, ConditionValue)]) -> Vec<(String, ConditionValue)> {
        items
            .iter()
            .map(|(name, value)| (name.to_string(), value.clone()))
            .collect()
    }

    fn amount(value: i64) -> Vec<(String, ConditionValue)> {
        record(&[("amount", ConditionValue::Integer(value))])
    }

    fn code(result: Result<CompiledActions, GraphActionError>) -> &'static str {
        result.unwrap_err().code()
    }

    struct SubstitutedPort {
        published: PublishedAction,
        denied: Vec<String>,
    }

    impl ActionCataloguePort for SubstitutedPort {
        fn published(&self, _owner: FlowKind, _action: &str) -> Option<&PublishedAction> {
            Some(&self.published)
        }

        fn denied_fields(&self) -> &[String] {
            &self.denied
        }
    }

    #[test]
    fn catalogue_round_trip_is_canonical() {
        let shuffled =
            ActionCatalogue::new(vec!["secret".to_owned()], vec![approve(), submit(1)]).unwrap();
        let encoded = shuffled.encode().unwrap();
        let parsed = ActionCatalogue::parse(&encoded).unwrap();
        assert_eq!(parsed, catalogue());
        assert_eq!(parsed.version(), SCHEMA_VERSION);
        assert_eq!(parsed.for_owner(FlowKind::Expense).count(), 2);
        assert_eq!(parsed.for_owner(FlowKind::Leave).count(), 0);
        let names: Vec<&str> = parsed.actions().iter().map(PublishedAction::name).collect();
        assert_eq!(names, vec!["approve", "submit"]);
        let submit = parsed.get(FlowKind::Expense, "submit").unwrap();
        assert_eq!(submit.owner(), FlowKind::Expense);
        assert_eq!(submit.schema_version(), 1);
        assert_eq!(submit.input()[0].name(), "amount");
        assert!(submit.input()[0].required());
        assert_eq!(submit.permissions(), ["expense.submit"]);
        assert!(!submit.requires_separate_approver());
        assert!(
            parsed
                .get(FlowKind::Expense, "approve")
                .unwrap()
                .requires_separate_approver()
        );
    }

    #[test]
    fn catalogue_rejects_invalid_publications() {
        let text = catalogue().encode().unwrap();
        let bumped = text.replace("\"version\":1", "\"version\":2");
        assert_eq!(
            ActionCatalogue::parse(&bumped).unwrap_err().code,
            "GRAPH_VERSION_UNSUPPORTED"
        );
        let unknown_owner = text.replace("\"owner\":\"expense\"", "\"owner\":\"galaxy\"");
        assert_eq!(
            ActionCatalogue::parse(&unknown_owner).unwrap_err().code,
            "GRAPH_ACTION_INVALID"
        );
        assert_eq!(
            ActionCatalogue::new(vec!["secret".to_owned()], vec![submit(1), submit(1)])
                .unwrap_err()
                .code,
            "GRAPH_ACTION_INVALID"
        );
        let denied_schema = PublishedAction::new(
            FlowKind::Expense,
            "peek",
            1,
            vec![field("secret", FieldKind::Text, true)],
            vec![],
            vec!["expense.peek".to_owned()],
            false,
        )
        .unwrap();
        assert_eq!(
            ActionCatalogue::new(vec!["secret".to_owned()], vec![denied_schema])
                .unwrap_err()
                .code,
            "GRAPH_ACTION_INVALID"
        );
        assert_eq!(
            FieldSchema::new("script", FieldKind::Text, true)
                .unwrap_err()
                .code,
            "GRAPH_ACTION_INVALID"
        );
        assert_eq!(
            PublishedAction::new(FlowKind::Expense, "open", 1, vec![], vec![], vec![], false,)
                .unwrap_err()
                .code,
            "GRAPH_ACTION_INVALID"
        );
        assert_eq!(
            PublishedAction::new(
                FlowKind::Expense,
                "open",
                1,
                vec![
                    field("note", FieldKind::Text, false),
                    field("note", FieldKind::Text, true),
                ],
                vec![],
                vec!["expense.open".to_owned()],
                false,
            )
            .unwrap_err()
            .code,
            "GRAPH_ACTION_INVALID"
        );
    }

    #[test]
    fn catalogue_rejects_duplicate_action_version_registration() {
        assert_eq!(
            ActionCatalogue::new(vec!["secret".to_owned()], vec![submit(1), submit(2)])
                .unwrap_err()
                .code,
            "GRAPH_ACTION_INVALID"
        );
        let action = |version: u32| {
            json!({
                "owner": "expense",
                "name": "submit",
                "schemaVersion": version,
                "input": [{ "name": "amount", "kind": "integer", "required": true }],
                "output": [{ "name": "receipt", "kind": "text", "required": true }],
                "permissions": ["expense.submit"],
                "separateApprover": false,
            })
        };
        let duplicated = json!({
            "version": 1,
            "deniedFields": ["secret"],
            "actions": [action(1), action(2)],
        })
        .to_string();
        assert_eq!(
            ActionCatalogue::parse(&duplicated).unwrap_err().code,
            "GRAPH_ACTION_INVALID"
        );
    }

    #[test]
    fn owner_action_maps_operation_to_coarse_and_fine() {
        assert_eq!(
            owner_action("expense.submit", "r1", None),
            Some((FlowKind::Expense, "submit".to_owned()))
        );
        assert_eq!(
            owner_action(
                "expense.transition",
                "r1",
                Some(&json!({ "action": "approve" }))
            ),
            Some((FlowKind::Expense, "approve".to_owned()))
        );
        assert_eq!(owner_action("expense.create", "r1", None), None);
        assert_eq!(owner_action("unknown.operation", "r1", None), None);
    }

    #[test]
    fn compile_binds_task_and_approval_nodes_in_document_order() {
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &catalogue()).unwrap();
        let nodes: Vec<&str> = compiled
            .actions()
            .iter()
            .map(BoundAction::node_id)
            .collect();
        assert_eq!(nodes, vec!["t", "a"]);
        let task = compiled.get("t").unwrap();
        assert_eq!(task.owner(), FlowKind::Expense);
        assert_eq!(task.action(), "submit");
        assert_eq!(task.schema_version(), 1);
        assert_eq!(task.fields(), ["amount"]);
        assert_eq!(task.output_fields(), ["receipt"]);
        assert_eq!(compiled.get("ghost"), None);
        let approval = compiled.get("a").unwrap();
        assert!(approval.published().requires_separate_approver());
    }

    #[test]
    fn compile_rejects_missing_duplicate_and_unused_bindings() {
        let doc = document();
        let cat = catalogue();
        assert_eq!(
            compile_actions(&doc, &[bind("t", "submit", 1, &["amount"])], &cat),
            Err(GraphActionError::Binding("missing"))
        );
        assert_eq!(
            code(compile_actions(&doc, &[], &cat)),
            "GRAPH_ACTION_BINDING_INVALID"
        );
        let dup = [
            bind("t", "submit", 1, &["amount"]),
            bind("t", "submit", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &dup, &cat),
            Err(GraphActionError::Binding("duplicate"))
        );
        let unused = [
            bind("t", "submit", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
            bind("c", "submit", 1, &["amount"]),
        ];
        assert_eq!(
            compile_actions(&doc, &unused, &cat),
            Err(GraphActionError::Binding("unused"))
        );
        let ghost = [
            bind("t", "submit", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
            bind("ghost", "submit", 1, &["amount"]),
        ];
        assert_eq!(
            compile_actions(&doc, &ghost, &cat),
            Err(GraphActionError::Binding("unused"))
        );
    }

    #[test]
    fn owner_action_rejects_non_task_nodes() {
        let doc = document();
        let cat = catalogue();
        for node_id in ["s", "c", "e", "e2"] {
            let bindings = [
                bind("t", "submit", 1, &["amount"]),
                bind("a", "approve", 1, &["decision"]),
                bind(node_id, "submit", 1, &["amount"]),
            ];
            assert_eq!(
                compile_actions(&doc, &bindings, &cat),
                Err(GraphActionError::Binding("unused"))
            );
        }
        for kind in [
            NodeKind::Start,
            NodeKind::End,
            NodeKind::Condition,
            NodeKind::Loop,
            NodeKind::Split,
            NodeKind::Join,
            NodeKind::Subflow,
        ] {
            assert!(!requires_owner_action(kind));
        }
        assert!(requires_owner_action(NodeKind::Task));
        assert!(requires_owner_action(NodeKind::Approval));
    }

    #[test]
    fn subflow_is_non_owner_and_rejects_masquerade_binding() {
        let doc = subflow_document();
        assert_eq!(
            doc.subflow_pin("sub"),
            Some(SubflowPin {
                workflow_id: "w-child".to_owned(),
                version: 1,
                digest: sub_digest(),
            })
        );
        assert_eq!(doc.subflow_pin("t"), None);
        assert!(!requires_owner_action(NodeKind::Subflow));
        let bindings = valid_bindings();
        let compiled = compile_actions(&doc, &bindings, &catalogue()).unwrap();
        let nodes: Vec<&str> = compiled
            .actions()
            .iter()
            .map(BoundAction::node_id)
            .collect();
        assert_eq!(nodes, vec!["t", "a"]);
        assert_eq!(compiled.get("sub"), None);
        let masquerade = [
            bind("t", "submit", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
            bind("sub", "submit", 1, &["amount"]),
        ];
        assert_eq!(
            compile_actions(&doc, &masquerade, &catalogue()),
            Err(GraphActionError::Binding("unused"))
        );
        assert_eq!(
            code(compile_actions(&doc, &masquerade, &catalogue())),
            "GRAPH_ACTION_BINDING_INVALID"
        );
    }

    #[test]
    fn compile_rejects_unknown_owner_action_and_stale_schema() {
        let doc = document();
        let cat = catalogue();
        let unknown = [
            bind("t", "explode", 1, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &unknown, &cat),
            Err(GraphActionError::Unknown {
                owner: "expense".to_owned(),
                action: "explode".to_owned(),
            })
        );
        assert_eq!(
            code(compile_actions(&doc, &unknown, &cat)),
            "GRAPH_ACTION_UNKNOWN"
        );
        let stale = [
            bind("t", "submit", 99, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &stale, &cat),
            Err(GraphActionError::Stale {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
                bound: 99,
                published: 1,
            })
        );
        assert_eq!(
            code(compile_actions(&doc, &stale, &cat)),
            "GRAPH_ACTION_STALE"
        );
        let bad_owner = [
            ActionBinding {
                node_id: "t",
                owner: "galaxy",
                action: "submit",
                schema_version: 1,
                fields: &["amount"],
                output_fields: &[],
            },
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            code(compile_actions(&doc, &bad_owner, &cat)),
            "GRAPH_ACTION_UNKNOWN"
        );
    }

    #[test]
    fn compile_rejects_denied_and_unknown_binding_fields() {
        let doc = document();
        let cat = catalogue();
        let denied = [
            bind("t", "submit", 1, &["secret"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &denied, &cat),
            Err(GraphActionError::DeniedField("secret".to_owned()))
        );
        assert_eq!(
            code(compile_actions(&doc, &denied, &cat)),
            "GRAPH_ACTION_FIELD_DENIED"
        );
        let unknown = [
            bind("t", "submit", 1, &["bogus"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &unknown, &cat),
            Err(GraphActionError::UnknownField("bogus".to_owned()))
        );
        assert_eq!(
            code(compile_actions(&doc, &unknown, &cat)),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
    }

    #[test]
    fn invocation_checks_permissions_at_invocation_not_binding() {
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &catalogue()).unwrap();
        let task = compiled.get("t").unwrap();
        assert_eq!(
            task.require_invocable(&[], "user-1", None, &amount(42)),
            Err(GraphActionError::PermissionDenied {
                permission: "expense.submit".to_owned(),
            })
        );
        assert_eq!(
            task.require_invocable(&[], "user-1", None, &amount(42))
                .unwrap_err()
                .code(),
            "GRAPH_ACTION_PERMISSION_DENIED"
        );
        assert!(
            task.require_invocable(&["expense.submit".to_owned()], "user-1", None, &amount(42),)
                .is_ok()
        );
    }

    #[test]
    fn invocation_enforces_approval_separation() {
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &catalogue()).unwrap();
        let approval = compiled.get("a").unwrap();
        let granted = vec!["expense.approve".to_owned()];
        let input = record(&[("decision", ConditionValue::Boolean(true))]);
        assert_eq!(
            approval.require_invocable(&granted, "user-1", Some("user-1"), &input),
            Err(GraphActionError::SeparationDenied)
        );
        assert_eq!(
            approval
                .require_invocable(&granted, "user-1", Some("user-1"), &input)
                .unwrap_err()
                .code(),
            "GRAPH_ACTION_SEPARATION_DENIED"
        );
        assert_eq!(
            approval.require_invocable(&granted, "user-1", None, &input),
            Err(GraphActionError::SeparationDenied)
        );
        assert!(
            approval
                .require_invocable(&granted, "user-2", Some("user-1"), &input)
                .is_ok()
        );
        for requester in [" ", "user 1", "user\t1"] {
            assert_eq!(
                approval.require_invocable(&granted, "user-2", Some(requester), &input),
                Err(GraphActionError::SeparationDenied)
            );
        }
        assert_eq!(
            approval.require_invocable_published(
                &catalogue(),
                &granted,
                "user-2",
                Some(" "),
                &input,
            ),
            Err(GraphActionError::SeparationDenied)
        );
    }

    #[test]
    fn invocation_rejects_unknown_denied_missing_and_mistyped_fields() {
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &catalogue()).unwrap();
        let task = compiled.get("t").unwrap();
        let granted = vec!["expense.submit".to_owned()];
        let unknown = record(&[
            ("amount", ConditionValue::Integer(42)),
            ("bogus", ConditionValue::Text("x".to_owned())),
        ]);
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &unknown),
            Err(GraphActionError::UnknownField("bogus".to_owned()))
        );
        let denied = record(&[
            ("amount", ConditionValue::Integer(42)),
            ("secret", ConditionValue::Text("x".to_owned())),
        ]);
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &denied),
            Err(GraphActionError::DeniedField("secret".to_owned()))
        );
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &[]),
            Err(GraphActionError::MissingField("amount".to_owned()))
        );
        let mistyped = record(&[("amount", ConditionValue::Text("42".to_owned()))]);
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &mistyped),
            Err(GraphActionError::TypeMismatch("amount".to_owned()))
        );
        let null_amount = record(&[("amount", ConditionValue::Null)]);
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &null_amount),
            Err(GraphActionError::TypeMismatch("amount".to_owned()))
        );
        let duplicate = record(&[
            ("amount", ConditionValue::Integer(1)),
            ("amount", ConditionValue::Integer(2)),
        ]);
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &duplicate),
            Err(GraphActionError::Invalid)
        );
    }

    #[test]
    fn output_schema_is_versioned_and_enforced() {
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &catalogue()).unwrap();
        let task = compiled.get("t").unwrap();
        let good = record(&[("receipt", ConditionValue::Text("r-1".to_owned()))]);
        assert!(task.validate_output(&good).is_ok());
        assert_eq!(
            task.validate_output(&[]),
            Err(GraphActionError::MissingField("receipt".to_owned()))
        );
        let unknown = record(&[
            ("receipt", ConditionValue::Text("r-1".to_owned())),
            ("extra", ConditionValue::Text("x".to_owned())),
        ]);
        assert_eq!(
            task.validate_output(&unknown),
            Err(GraphActionError::UnknownField("extra".to_owned()))
        );
        let mistyped = record(&[("receipt", ConditionValue::Integer(1))]);
        assert_eq!(
            task.validate_output(&mistyped),
            Err(GraphActionError::TypeMismatch("receipt".to_owned()))
        );
    }

    #[test]
    fn invocation_rejects_published_field_beyond_bound_fields() {
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &catalogue()).unwrap();
        let task = compiled.get("t").unwrap();
        let granted = vec!["expense.submit".to_owned()];
        let beyond = record(&[
            ("amount", ConditionValue::Integer(42)),
            ("note", ConditionValue::Text("memo".to_owned())),
        ]);
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &beyond),
            Err(GraphActionError::UnknownField("note".to_owned()))
        );
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &beyond)
                .unwrap_err()
                .code(),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        let denied_first = record(&[
            ("amount", ConditionValue::Integer(42)),
            ("secret", ConditionValue::Text("x".to_owned())),
        ]);
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &denied_first),
            Err(GraphActionError::DeniedField("secret".to_owned()))
        );
        let unbound = [
            bind("t", "submit", 1, &[]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&document(), &unbound, &catalogue()),
            Err(GraphActionError::MissingField("amount".to_owned()))
        );
        assert_eq!(
            task.validate_output(&record(&[
                ("receipt", ConditionValue::Text("r-1".to_owned())),
                ("audit", ConditionValue::Text("a-1".to_owned())),
            ])),
            Err(GraphActionError::UnknownField("audit".to_owned()))
        );
    }

    #[test]
    fn scoped_output_validation_limits_fields_and_required() {
        let scoped_catalogue =
            ActionCatalogue::new(vec!["secret".to_owned()], vec![publish(), approve()]).unwrap();
        let bindings = [
            bind_out("t", "publish", 1, &["amount"], &["receipt"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        let compiled = compile_actions(&document(), &bindings, &scoped_catalogue).unwrap();
        let task = compiled.get("t").unwrap();
        assert_eq!(task.output_fields(), ["receipt"]);
        let receipt_only = record(&[("receipt", ConditionValue::Text("r-1".to_owned()))]);
        assert!(task.validate_output(&receipt_only).is_ok());
        assert_eq!(
            task.validate_output(&[]),
            Err(GraphActionError::MissingField("receipt".to_owned()))
        );
        let with_audit = record(&[
            ("receipt", ConditionValue::Text("r-1".to_owned())),
            ("audit", ConditionValue::Text("a-1".to_owned())),
        ]);
        assert_eq!(
            task.validate_output(&with_audit),
            Err(GraphActionError::UnknownField("audit".to_owned()))
        );
        let mistyped = record(&[("receipt", ConditionValue::Integer(1))]);
        assert_eq!(
            task.validate_output(&mistyped),
            Err(GraphActionError::TypeMismatch("receipt".to_owned()))
        );
        let denied = record(&[
            ("receipt", ConditionValue::Text("r-1".to_owned())),
            ("secret", ConditionValue::Text("x".to_owned())),
        ]);
        assert_eq!(
            task.validate_output(&denied),
            Err(GraphActionError::DeniedField("secret".to_owned()))
        );
        let full_bindings = [
            bind_out("t", "publish", 1, &["amount"], &["audit", "receipt"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        let compiled = compile_actions(&document(), &full_bindings, &scoped_catalogue).unwrap();
        let task = compiled.get("t").unwrap();
        assert_eq!(task.output_fields(), ["audit", "receipt"]);
        assert_eq!(
            task.validate_output(&receipt_only),
            Err(GraphActionError::MissingField("audit".to_owned()))
        );
        assert!(task.validate_output(&with_audit).is_ok());
    }

    #[test]
    fn compile_rejects_denied_and_unknown_output_binding_fields() {
        let doc = document();
        let cat = catalogue();
        let denied = [
            bind_out("t", "submit", 1, &["amount"], &["secret"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &denied, &cat),
            Err(GraphActionError::DeniedField("secret".to_owned()))
        );
        let unknown = [
            bind_out("t", "submit", 1, &["amount"], &["bogus"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &unknown, &cat),
            Err(GraphActionError::UnknownField("bogus".to_owned()))
        );
        let input_only = [
            bind_out("t", "submit", 1, &["amount"], &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &input_only, &cat),
            Err(GraphActionError::UnknownField("amount".to_owned()))
        );
    }

    #[test]
    fn compile_rejects_empty_output_fields_when_outputs_published() {
        let bindings = [
            bind_out("t", "submit", 1, &["amount"], &[]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&document(), &bindings, &catalogue()),
            Err(GraphActionError::Binding("output_fields"))
        );
        assert_eq!(
            code(compile_actions(&document(), &bindings, &catalogue())),
            "GRAPH_ACTION_BINDING_INVALID"
        );
        let silent = PublishedAction::new(
            FlowKind::Expense,
            "ping",
            1,
            vec![field("amount", FieldKind::Integer, true)],
            vec![],
            vec!["expense.ping".to_owned()],
            false,
        )
        .unwrap();
        let quiet =
            ActionCatalogue::new(vec!["secret".to_owned()], vec![silent, approve()]).unwrap();
        let bindings = [
            bind_out("t", "ping", 1, &["amount"], &[]),
            bind("a", "approve", 1, &["decision"]),
        ];
        let compiled = compile_actions(&document(), &bindings, &quiet).unwrap();
        let task = compiled.get("t").unwrap();
        assert!(task.output_fields().is_empty());
        assert!(task.validate_output(&[]).is_ok());
        assert_eq!(
            task.validate_output(&record(&[(
                "receipt",
                ConditionValue::Text("r-1".to_owned())
            )])),
            Err(GraphActionError::UnknownField("receipt".to_owned()))
        );
    }

    #[test]
    fn compile_rejects_binding_omitting_required_input() {
        let doc = document();
        let cat = catalogue();
        let cases: [&[&str]; 2] = [&[], &["note"]];
        for fields in cases {
            let bindings = [
                bind("t", "submit", 1, fields),
                bind("a", "approve", 1, &["decision"]),
            ];
            assert_eq!(
                compile_actions(&doc, &bindings, &cat),
                Err(GraphActionError::MissingField("amount".to_owned()))
            );
        }
        let bindings = [
            bind("t", "submit", 1, &["amount"]),
            bind("a", "approve", 1, &[]),
        ];
        assert_eq!(
            compile_actions(&doc, &bindings, &cat),
            Err(GraphActionError::MissingField("decision".to_owned()))
        );
        assert_eq!(
            code(compile_actions(&doc, &bindings, &cat)),
            "GRAPH_ACTION_MISSING_FIELD"
        );
    }

    #[test]
    fn compile_rejects_nested_and_script_binding_fields() {
        let doc = document();
        let cat = catalogue();
        let cases: [&[&str]; 5] = [
            &["amount.value"],
            &["meta.amount"],
            &["amount[0]"],
            &["scriptValue"],
            &["amount", "evalMode"],
        ];
        for fields in cases {
            let bindings = [
                bind("t", "submit", 1, fields),
                bind("a", "approve", 1, &["decision"]),
            ];
            assert_eq!(
                compile_actions(&doc, &bindings, &cat),
                Err(GraphActionError::Invalid)
            );
        }
        let nested_output = [
            bind_out("t", "submit", 1, &["amount"], &["receipt.value"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &nested_output, &cat),
            Err(GraphActionError::Invalid)
        );
        assert_eq!(
            FieldSchema::new("meta.amount", FieldKind::Text, true)
                .unwrap_err()
                .code,
            "GRAPH_ACTION_INVALID"
        );
        assert_eq!(
            FieldSchema::new("scriptValue", FieldKind::Text, true)
                .unwrap_err()
                .code,
            "GRAPH_ACTION_INVALID"
        );
        let nested_schema = FieldSchema {
            name: "meta.amount".to_owned(),
            kind: FieldKind::Text,
            required: true,
        };
        assert!(
            PublishedAction::new(
                FlowKind::Expense,
                "nested",
                1,
                vec![nested_schema],
                vec![],
                vec!["expense.nested".to_owned()],
                false,
            )
            .is_err()
        );
        let bindings = valid_bindings();
        let compiled = compile_actions(&doc, &bindings, &cat).unwrap();
        let task = compiled.get("t").unwrap();
        let granted = vec!["expense.submit".to_owned()];
        let nested_input = record(&[
            ("amount", ConditionValue::Integer(42)),
            ("amount.value", ConditionValue::Integer(1)),
        ]);
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &nested_input),
            Err(GraphActionError::Invalid)
        );
    }

    #[test]
    fn denied_fields_match_case_insensitively() {
        let doc = document();
        let cat = catalogue();
        let binding = [
            bind("t", "submit", 1, &["Secret"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &binding, &cat),
            Err(GraphActionError::DeniedField("Secret".to_owned()))
        );
        let bindings = valid_bindings();
        let compiled = compile_actions(&doc, &bindings, &cat).unwrap();
        let task = compiled.get("t").unwrap();
        let granted = vec!["expense.submit".to_owned()];
        let input = record(&[
            ("amount", ConditionValue::Integer(42)),
            ("SECRET", ConditionValue::Text("x".to_owned())),
        ]);
        assert_eq!(
            task.require_invocable(&granted, "user-1", None, &input),
            Err(GraphActionError::DeniedField("SECRET".to_owned()))
        );
        let peek = PublishedAction::new(
            FlowKind::Expense,
            "peek",
            1,
            vec![field("Secret", FieldKind::Text, true)],
            vec![],
            vec!["expense.peek".to_owned()],
            false,
        )
        .unwrap();
        assert_eq!(
            ActionCatalogue::new(vec!["secret".to_owned()], vec![peek])
                .unwrap_err()
                .code,
            "GRAPH_ACTION_INVALID"
        );
    }

    #[test]
    fn explicitly_bound_custom_field_is_preserved() {
        let bindings = [
            bind("t", "submit", 1, &["amount", "note"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        let compiled = compile_actions(&document(), &bindings, &catalogue()).unwrap();
        let task = compiled.get("t").unwrap();
        assert_eq!(task.fields(), ["amount", "note"]);
        let granted = vec!["expense.submit".to_owned()];
        let with_note = record(&[
            ("amount", ConditionValue::Integer(42)),
            ("note", ConditionValue::Text("memo".to_owned())),
        ]);
        assert!(
            task.require_invocable(&granted, "user-1", None, &with_note)
                .is_ok()
        );
        assert!(
            task.require_invocable(&granted, "user-1", None, &amount(42))
                .is_ok()
        );
    }

    #[test]
    fn unknown_action_revision_is_unknown_not_stale() {
        let doc = document();
        let cat = catalogue();
        let unknown_stale = [
            bind("t", "explode", 99, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &unknown_stale, &cat),
            Err(GraphActionError::Unknown {
                owner: "expense".to_owned(),
                action: "explode".to_owned(),
            })
        );
        assert_eq!(
            code(compile_actions(&doc, &unknown_stale, &cat)),
            "GRAPH_ACTION_UNKNOWN"
        );
        let known_stale = [
            bind("t", "submit", 99, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            code(compile_actions(&doc, &known_stale, &cat)),
            "GRAPH_ACTION_STALE"
        );
    }

    #[test]
    fn stale_grant_rejected_at_invocation() {
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &catalogue()).unwrap();
        let approval = compiled.get("a").unwrap();
        let input = record(&[("decision", ConditionValue::Boolean(true))]);
        assert_eq!(
            approval.require_invocable(
                &["expense.submit".to_owned()],
                "user-2",
                Some("user-1"),
                &input,
            ),
            Err(GraphActionError::PermissionDenied {
                permission: "expense.approve".to_owned(),
            })
        );
        assert!(
            approval
                .require_invocable(
                    &["expense.approve".to_owned()],
                    "user-2",
                    Some("user-1"),
                    &input
                )
                .is_ok()
        );
    }

    #[test]
    fn compile_rejects_port_substituted_owner_and_action() {
        let doc = document();
        let foreign = PublishedAction::new(
            FlowKind::Leave,
            "submit",
            1,
            vec![field("amount", FieldKind::Integer, true)],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["leave.submit".to_owned()],
            false,
        )
        .unwrap();
        let port = SubstitutedPort {
            published: foreign,
            denied: vec!["secret".to_owned()],
        };
        let bindings = valid_bindings();
        assert_eq!(
            compile_actions(&doc, &bindings, &port),
            Err(GraphActionError::Unknown {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
            })
        );
        assert_eq!(
            code(compile_actions(&doc, &bindings, &port)),
            "GRAPH_ACTION_UNKNOWN"
        );
        let renamed = PublishedAction::new(
            FlowKind::Expense,
            "approve",
            1,
            vec![field("amount", FieldKind::Integer, true)],
            vec![field("receipt", FieldKind::Text, true)],
            vec!["expense.approve".to_owned()],
            false,
        )
        .unwrap();
        let port = SubstitutedPort {
            published: renamed,
            denied: vec!["secret".to_owned()],
        };
        assert_eq!(
            code(compile_actions(&doc, &bindings, &port)),
            "GRAPH_ACTION_UNKNOWN"
        );
        let compiled = compile_actions(&doc, &bindings, &catalogue()).unwrap();
        let task = compiled.get("t").unwrap();
        assert_eq!(task.owner(), FlowKind::Expense);
        assert_eq!(task.action(), "submit");
        assert_eq!(task.schema_version(), 1);
        assert!(
            task.require_invocable(&["expense.submit".to_owned()], "user-1", None, &amount(42),)
                .is_ok()
        );
        assert_eq!(
            task.require_invocable(&["leave.submit".to_owned()], "user-1", None, &amount(42),),
            Err(GraphActionError::PermissionDenied {
                permission: "expense.submit".to_owned(),
            })
        );
    }

    #[test]
    fn compile_rejects_port_substituted_stale_contract_revision() {
        let doc = document();
        let bindings = valid_bindings();
        let newer = SubstitutedPort {
            published: submit(2),
            denied: vec!["secret".to_owned()],
        };
        assert_eq!(
            compile_actions(&doc, &bindings, &newer),
            Err(GraphActionError::Stale {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
                bound: 1,
                published: 2,
            })
        );
        assert_eq!(
            code(compile_actions(&doc, &bindings, &newer)),
            "GRAPH_ACTION_STALE"
        );
        let current = SubstitutedPort {
            published: submit(1),
            denied: vec!["secret".to_owned()],
        };
        let ahead = [
            bind("t", "submit", 99, &["amount"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        assert_eq!(
            compile_actions(&doc, &ahead, &current),
            Err(GraphActionError::Stale {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
                bound: 99,
                published: 1,
            })
        );
        let foreign_stale = SubstitutedPort {
            published: PublishedAction::new(
                FlowKind::Leave,
                "submit",
                99,
                vec![field("amount", FieldKind::Integer, true)],
                vec![field("receipt", FieldKind::Text, true)],
                vec!["leave.submit".to_owned()],
                false,
            )
            .unwrap(),
            denied: vec!["secret".to_owned()],
        };
        assert_eq!(
            compile_actions(&doc, &bindings, &foreign_stale),
            Err(GraphActionError::Unknown {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
            })
        );
        assert_eq!(
            code(compile_actions(&doc, &bindings, &foreign_stale)),
            "GRAPH_ACTION_UNKNOWN"
        );
        let renamed_stale = SubstitutedPort {
            published: PublishedAction::new(
                FlowKind::Expense,
                "approve",
                99,
                vec![field("amount", FieldKind::Integer, true)],
                vec![field("receipt", FieldKind::Text, true)],
                vec!["expense.approve".to_owned()],
                false,
            )
            .unwrap(),
            denied: vec!["secret".to_owned()],
        };
        assert_eq!(
            compile_actions(&doc, &bindings, &renamed_stale),
            Err(GraphActionError::Unknown {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
            })
        );
    }

    #[test]
    fn validate_output_rejects_stale_published_output_types() {
        let cat = catalogue();
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &cat).unwrap();
        let task = compiled.get("t").unwrap();
        let good = record(&[("receipt", ConditionValue::Text("r-1".to_owned()))]);
        assert!(task.validate_output_published(&cat, &good).is_ok());
        let mistyped = record(&[("receipt", ConditionValue::Integer(1))]);
        assert_eq!(
            task.validate_output_published(&cat, &mistyped),
            Err(GraphActionError::TypeMismatch("receipt".to_owned()))
        );
        let mut drifted = submit(1);
        drifted.output = vec![field("receipt", FieldKind::Integer, true)];
        let drifted_port = SubstitutedPort {
            published: drifted,
            denied: vec!["secret".to_owned()],
        };
        assert_eq!(
            task.validate_output_published(&drifted_port, &good),
            Err(GraphActionError::Stale {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
                bound: 1,
                published: 1,
            })
        );
        assert_eq!(
            task.validate_output_published(&drifted_port, &mistyped)
                .unwrap_err()
                .code(),
            "GRAPH_ACTION_STALE"
        );
        let newer_port = SubstitutedPort {
            published: submit(2),
            denied: vec!["secret".to_owned()],
        };
        assert_eq!(
            task.validate_output_published(&newer_port, &good),
            Err(GraphActionError::Stale {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
                bound: 1,
                published: 2,
            })
        );
        let foreign_port = SubstitutedPort {
            published: PublishedAction::new(
                FlowKind::Leave,
                "submit",
                1,
                vec![field("amount", FieldKind::Integer, true)],
                vec![field("receipt", FieldKind::Text, true)],
                vec!["leave.submit".to_owned()],
                false,
            )
            .unwrap(),
            denied: vec!["secret".to_owned()],
        };
        assert_eq!(
            task.validate_output_published(&foreign_port, &good),
            Err(GraphActionError::Unknown {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
            })
        );
        assert_eq!(
            task.validate_output_published(&foreign_port, &good)
                .unwrap_err()
                .code(),
            "GRAPH_ACTION_UNKNOWN"
        );
        let revoked = ActionCatalogue::new(vec!["secret".to_owned()], vec![approve()]).unwrap();
        assert_eq!(
            task.validate_output_published(&revoked, &good),
            Err(GraphActionError::Unknown {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
            })
        );
    }

    #[test]
    fn validate_output_rejects_stale_published_contract_drift() {
        let cat = catalogue();
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &cat).unwrap();
        let task = compiled.get("t").unwrap();
        let good = record(&[("receipt", ConditionValue::Text("r-1".to_owned()))]);
        assert!(task.validate_output_published(&cat, &good).is_ok());
        let mut drifted = submit(1);
        drifted.permissions = vec!["expense.other".to_owned()];
        let drifted_port = SubstitutedPort {
            published: drifted,
            denied: vec!["secret".to_owned()],
        };
        assert_eq!(
            task.validate_output_published(&drifted_port, &good),
            Err(GraphActionError::Stale {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
                bound: 1,
                published: 1,
            })
        );
        assert_eq!(
            task.validate_output_published(&drifted_port, &good)
                .unwrap_err()
                .code(),
            "GRAPH_ACTION_STALE"
        );
    }

    #[test]
    fn invocation_published_rejects_revoked_and_stale_owner_version() {
        let cat = catalogue();
        let bindings = valid_bindings();
        let compiled = compile_actions(&document(), &bindings, &cat).unwrap();
        let task = compiled.get("t").unwrap();
        let granted = vec!["expense.submit".to_owned()];
        assert!(
            task.require_invocable_published(&cat, &granted, "user-1", None, &amount(42))
                .is_ok()
        );
        let revoked = ActionCatalogue::new(vec!["secret".to_owned()], vec![approve()]).unwrap();
        assert_eq!(
            task.require_invocable_published(&revoked, &granted, "user-1", None, &amount(42)),
            Err(GraphActionError::Unknown {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
            })
        );
        assert_eq!(
            task.require_invocable_published(&revoked, &granted, "user-1", None, &amount(42))
                .unwrap_err()
                .code(),
            "GRAPH_ACTION_UNKNOWN"
        );
        let newer = ActionCatalogue::new(vec!["secret".to_owned()], vec![submit(2)]).unwrap();
        assert_eq!(
            task.require_invocable_published(&newer, &granted, "user-1", None, &amount(42)),
            Err(GraphActionError::Stale {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
                bound: 1,
                published: 2,
            })
        );
        let mut drifted = submit(1);
        drifted.permissions = vec!["expense.other".to_owned()];
        let drifted_port = SubstitutedPort {
            published: drifted,
            denied: vec!["secret".to_owned()],
        };
        let both = vec!["expense.other".to_owned(), "expense.submit".to_owned()];
        assert_eq!(
            task.require_invocable_published(&drifted_port, &both, "user-1", None, &amount(42)),
            Err(GraphActionError::Stale {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
                bound: 1,
                published: 1,
            })
        );
        let foreign_port = SubstitutedPort {
            published: PublishedAction::new(
                FlowKind::Leave,
                "submit",
                1,
                vec![field("amount", FieldKind::Integer, true)],
                vec![field("receipt", FieldKind::Text, true)],
                vec!["leave.submit".to_owned()],
                false,
            )
            .unwrap(),
            denied: vec!["secret".to_owned()],
        };
        assert_eq!(
            task.require_invocable_published(&foreign_port, &granted, "user-1", None, &amount(42)),
            Err(GraphActionError::Unknown {
                owner: "expense".to_owned(),
                action: "submit".to_owned(),
            })
        );
    }

    #[test]
    fn published_validation_uses_current_denied_fields() {
        let bindings = [
            bind("t", "submit", 1, &["amount", "note"]),
            bind("a", "approve", 1, &["decision"]),
        ];
        let compiled = compile_actions(&document(), &bindings, &catalogue()).unwrap();
        let task = compiled.get("t").unwrap();
        let granted = vec!["expense.submit".to_owned()];
        let with_note = record(&[
            ("amount", ConditionValue::Integer(42)),
            ("note", ConditionValue::Text("memo".to_owned())),
        ]);
        assert!(task.require_invocable(&granted, "user-1", None, &with_note).is_ok());
        let denied_note = SubstitutedPort {
            published: submit(1),
            denied: vec!["secret".to_owned(), "note".to_owned()],
        };
        assert_eq!(
            task.require_invocable_published(&denied_note, &granted, "user-1", None, &with_note),
            Err(GraphActionError::DeniedField("note".to_owned()))
        );
        assert!(
            task.require_invocable_published(&denied_note, &granted, "user-1", None, &amount(42))
                .is_ok()
        );
        let denied_receipt = SubstitutedPort {
            published: submit(1),
            denied: vec!["secret".to_owned(), "receipt".to_owned()],
        };
        let output = record(&[("receipt", ConditionValue::Text("r-1".to_owned()))]);
        assert_eq!(
            task.validate_output_published(&denied_receipt, &output),
            Err(GraphActionError::DeniedField("receipt".to_owned()))
        );
    }
}
