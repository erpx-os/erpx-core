use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState, core_reference, identifier,
};
use super::workspace_components::{
    WIDGET_REGISTRY_VERSION, WidgetInstance, WidgetPropertyKind, approved_widget,
    bounded_workspace_value,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::de::{DeserializeSeed, Error, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_DEPTH: usize = 8;
pub const MAX_PAGES: usize = 20;
pub const MAX_NODES: usize = 200;
pub const MAX_CHILDREN: usize = 20;
pub const MAX_PROPS: usize = 16;

const MAX_ID_LEN: usize = 180;
const MAX_TITLE_LEN: usize = 200;
const MAX_LABEL_LEN: usize = 120;
const MAX_TEXT_LEN: usize = 4000;
const MAX_ROUTE_LEN: usize = 180;
const STRUCTURAL_SECTION: &str = "section";
const STRUCTURAL_TEXT: &str = "text";
const STRUCTURAL_VERSION: i64 = 1;
const MENU_FORM: &str = "menu_form";
const MENU_FORM_LEAF: &str = "menu_field_value";
const MAX_MENU_FORM_FIELDS: usize = 32;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_DOCUMENT_INVALID", message)
}

fn core_reference_error() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_DOCUMENT_CORE_REFERENCE",
        "A supplementary workspace document may reference only its own extension pages, components, and approved menu fields, never a Core route or binding.",
    )
}

fn unknown_field() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_DOCUMENT_UNKNOWN_FIELD",
        "A workspace document node binds a field that is not in the supplementary menu.",
    )
}

fn too_deep() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_DOCUMENT_TOO_DEEP",
        "A workspace document tree exceeds the maximum nesting depth.",
    )
}

fn unknown_property() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY",
        "A workspace document node uses a property that its approved component does not declare.",
    )
}

fn prop_mismatch() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH",
        "A workspace document prop value does not match the declared component property type.",
    )
}

fn required_missing() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_DOCUMENT_REQUIRED_PROPERTY_MISSING",
        "A required property of an approved workspace component is missing.",
    )
}

fn field_kind_mismatch() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_DOCUMENT_FIELD_KIND_MISMATCH",
        "The bound supplementary menu field kind is not accepted by the approved component.",
    )
}

fn unknown_component() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_DOCUMENT_INVALID",
        "Provide only an approved widget or an explicit structural section or text component for every workspace document node.",
    )
}

fn structural_version(component: &str) -> Option<i64> {
    match component {
        STRUCTURAL_SECTION | STRUCTURAL_TEXT => Some(STRUCTURAL_VERSION),
        _ => None,
    }
}

fn component_version(component: &str) -> i64 {
    approved_widget(component)
        .map(|widget| widget.version)
        .or_else(|| structural_version(component))
        .unwrap_or(0)
}

fn registry_error(error: BusinessError) -> BusinessError {
    match error.code {
        "WORKSPACE_WIDGET_UNKNOWN_PROPERTY" => unknown_property(),
        "WORKSPACE_WIDGET_REQUIRED_MISSING" => required_missing(),
        "WORKSPACE_WIDGET_UNKNOWN_FIELD" => unknown_field(),
        "WORKSPACE_WIDGET_FIELD_KIND_MISMATCH" => field_kind_mismatch(),
        "WORKSPACE_WIDGET_UNSAFE_URL"
        | "WORKSPACE_WIDGET_TYPE_MISMATCH"
        | "WORKSPACE_WIDGET_MARKUP_REJECTED" => prop_mismatch(),
        _ => invalid(error.message),
    }
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !executable(value)
}

fn executable(value: &str) -> bool {
    let lower = value.to_lowercase();
    super::workspace_components::executable(value)
        || value
            .chars()
            .any(|character| character == '<' || character == '>')
        || value.contains("{{")
        || value.contains("}}")
        || value.contains('\\')
        || lower.contains("javascript:")
        || lower.contains("vbscript:")
        || lower.contains("data:text/html")
        || lower.contains("://")
        || value
            .chars()
            .any(|character| character.is_control() && character != '\n' && character != '\t')
}

fn core_segment(segment: &str) -> bool {
    segment == "core"
        || segment.starts_with("core_")
        || segment.starts_with("core-")
        || segment.starts_with("core.")
        || segment.ends_with(".core")
        || segment.contains(".core.")
}

fn valid_route(route: &str) -> bool {
    !route.is_empty()
        && route.chars().count() <= MAX_ROUTE_LEN
        && !route.starts_with('/')
        && !route.ends_with('/')
        && !route.contains("//")
        && !route.contains("..")
        && !executable(route)
        && route.split('/').all(|segment| {
            !segment.is_empty()
                && segment.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || byte == b'-'
                        || byte == b'_'
                })
        })
}

fn pct_once(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or_default();
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn ent_char(body: &str) -> Option<char> {
    if let Some(hex) = body
        .strip_prefix("#x")
        .or_else(|| body.strip_prefix("#X"))
    {
        return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    }
    if let Some(decimal) = body.strip_prefix('#') {
        return decimal.parse::<u32>().ok().and_then(char::from_u32);
    }
    match body.to_ascii_lowercase().as_str() {
        "tab" => Some('\t'),
        "newline" => Some('\n'),
        "nbsp" => Some('\u{00a0}'),
        "colon" => Some(':'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "sol" => Some('/'),
        "bsol" => Some('\\'),
        "semi" => Some(';'),
        "period" => Some('.'),
        "dash" => Some('-'),
        "quest" => Some('?'),
        "num" => Some('#'),
        "commat" => Some('@'),
        "percnt" => Some('%'),
        _ => None,
    }
}

fn ent_decode(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '&' {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < chars.len() && end - index <= 10 && chars[end] != ';' {
            end += 1;
        }
        if end >= chars.len() || chars[end] != ';' || end == index + 1 {
            out.push('&');
            index += 1;
            continue;
        }
        let body: String = chars[index + 1..end].iter().collect();
        match ent_char(&body) {
            Some(character) => {
                out.push(character);
                index = end + 1;
            }
            None => {
                out.push('&');
                index += 1;
            }
        }
    }
    out
}

fn squash(value: &str) -> String {
    let mut text = value.to_owned();
    loop {
        let next = ent_decode(&pct_once(&text));
        if next == text {
            break;
        }
        text = next;
    }
    text.chars()
        .filter(|character| {
            !character.is_whitespace()
                && !character.is_control()
                && *character != '+'
                && !matches!(
                    *character,
                    '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{00ad}' | '\u{feff}'
                )
        })
        .collect()
}

fn route_core(route: &str) -> bool {
    route.split('/').any(core_segment)
        || core_reference(&route.replace('/', "."))
        || core_reference(&squash(route).replace('/', "."))
}

fn id_key(value: &str) -> String {
    squash(value)
        .to_lowercase()
        .chars()
        .map(|character| if character == '/' || character == '\\' { '.' } else { character })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NodePropValue {
    Text(String),
    Number(i64),
    Boolean(bool),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentNode {
    pub id: String,
    pub component: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, NodePropValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<DocumentNode>,
}

impl<'de> Deserialize<'de> for DocumentNode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_map(NodeVisitor(1))
    }
}

struct NodeSeed(usize);

impl<'de> DeserializeSeed<'de> for NodeSeed {
    type Value = DocumentNode;

    fn deserialize<D>(self, deserializer: D) -> Result<DocumentNode, D::Error>
    where
        D: Deserializer<'de>,
    {
        if self.0 > MAX_DEPTH {
            return Err(D::Error::custom(
                "A workspace document tree exceeds the maximum nesting depth.",
            ));
        }
        deserializer.deserialize_map(NodeVisitor(self.0))
    }
}

struct NodeVisitor(usize);

impl<'de> Visitor<'de> for NodeVisitor {
    type Value = DocumentNode;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a workspace document node object")
    }

    fn visit_map<A>(self, mut map: A) -> Result<DocumentNode, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut id: Option<String> = None;
        let mut component: Option<String> = None;
        let mut field: Option<Option<String>> = None;
        let mut label: Option<Option<String>> = None;
        let mut text: Option<Option<String>> = None;
        let mut props: Option<BTreeMap<String, NodePropValue>> = None;
        let mut children: Option<Vec<DocumentNode>> = None;
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "id" => {
                    if id.is_some() {
                        return Err(A::Error::duplicate_field("id"));
                    }
                    id = Some(map.next_value()?);
                }
                "component" => {
                    if component.is_some() {
                        return Err(A::Error::duplicate_field("component"));
                    }
                    component = Some(map.next_value()?);
                }
                "field" => {
                    if field.is_some() {
                        return Err(A::Error::duplicate_field("field"));
                    }
                    field = Some(map.next_value()?);
                }
                "label" => {
                    if label.is_some() {
                        return Err(A::Error::duplicate_field("label"));
                    }
                    label = Some(map.next_value()?);
                }
                "text" => {
                    if text.is_some() {
                        return Err(A::Error::duplicate_field("text"));
                    }
                    text = Some(map.next_value()?);
                }
                "props" => {
                    if props.is_some() {
                        return Err(A::Error::duplicate_field("props"));
                    }
                    props = Some(map.next_value()?);
                }
                "children" => {
                    if children.is_some() {
                        return Err(A::Error::duplicate_field("children"));
                    }
                    children = Some(map.next_value_seed(ChildrenSeed(self.0 + 1))?);
                }
                _ => {
                    return Err(A::Error::custom(
                        "A workspace document node has an unknown field.",
                    ));
                }
            }
        }
        Ok(DocumentNode {
            id: id.ok_or_else(|| A::Error::missing_field("id"))?,
            component: component.ok_or_else(|| A::Error::missing_field("component"))?,
            field: field.flatten(),
            label: label.flatten(),
            text: text.flatten(),
            props: props.unwrap_or_default(),
            children: children.unwrap_or_default(),
        })
    }
}

struct ChildrenSeed(usize);

impl<'de> DeserializeSeed<'de> for ChildrenSeed {
    type Value = Vec<DocumentNode>;

    fn deserialize<D>(self, deserializer: D) -> Result<Vec<DocumentNode>, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_seq(ChildrenVisitor(self.0))
    }
}

struct ChildrenVisitor(usize);

impl<'de> Visitor<'de> for ChildrenVisitor {
    type Value = Vec<DocumentNode>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a list of workspace document child nodes")
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Vec<DocumentNode>, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut nodes = Vec::new();
        while let Some(node) = seq.next_element_seed(NodeSeed(self.0))? {
            nodes.push(node);
        }
        Ok(nodes)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageDocument {
    pub id: String,
    pub title: String,
    pub route: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<DocumentNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceDocument {
    pub id: String,
    pub company_id: String,
    pub title: String,
    #[serde(default)]
    pub version: i64,
    #[serde(default)]
    pub state: MenuDefinitionState,
    pub menu_id: String,
    pub pages: Vec<PageDocument>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceDocumentWire {
    id: String,
    company_id: String,
    title: String,
    #[serde(default)]
    version: i64,
    #[serde(default)]
    state: MenuDefinitionState,
    menu_id: String,
    pages: Vec<PageDocument>,
}

impl<'de> Deserialize<'de> for WorkspaceDocument {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = WorkspaceDocumentWire::deserialize(deserializer)?;
        let document = WorkspaceDocument {
            id: wire.id,
            company_id: wire.company_id,
            title: wire.title,
            version: wire.version,
            state: wire.state,
            menu_id: wire.menu_id,
            pages: wire.pages,
        };
        prescan_document(&document).map_err(|failure| match failure {
            PrescanFailure::Deep => D::Error::custom(
                "A workspace document tree exceeds the maximum nesting depth.",
            ),
            PrescanFailure::Invalid(message) => D::Error::custom(message),
        })?;
        Ok(document)
    }
}

struct Walk<'a> {
    menu: &'a MenuDefinition,
    menu_fields: &'a BTreeSet<String>,
    ids: BTreeSet<String>,
    nodes: usize,
}

impl Walk<'_> {
    fn nodes(&mut self, nodes: &[DocumentNode], depth: usize) -> Result<(), BusinessError> {
        if depth > MAX_DEPTH && !nodes.is_empty() {
            return Err(too_deep());
        }
        if nodes.len() > MAX_CHILDREN {
            return Err(invalid(
                "Provide at most 20 child nodes per workspace document node.",
            ));
        }
        for node in nodes {
            self.nodes += 1;
            if self.nodes > MAX_NODES {
                return Err(invalid(
                    "Provide at most 200 nodes in a workspace document.",
                ));
            }
            self.node(node, depth)?;
        }
        Ok(())
    }

    fn node(&mut self, node: &DocumentNode, depth: usize) -> Result<(), BusinessError> {
        if !bounded(&node.id, MAX_ID_LEN) || !self.ids.insert(id_key(&node.id)) {
            return Err(invalid(
                "Provide a unique bounded id for every workspace document node.",
            ));
        }
        if !identifier(&node.component) {
            return Err(invalid(
                "Provide a snake_case component name for every workspace document node.",
            ));
        }
        if core_reference(&node.component) || core_segment(&node.component) {
            return Err(core_reference_error());
        }
        if let Some(field) = &node.field {
            if !identifier(field) {
                return Err(invalid(
                    "Provide a snake_case supplementary menu field name for bound nodes.",
                ));
            }
            if core_reference(field) || core_segment(field) {
                return Err(core_reference_error());
            }
            if !self.menu_fields.contains(field) {
                return Err(unknown_field());
            }
        }
        if let Some(label) = &node.label {
            if label.trim().is_empty() || label.chars().count() > MAX_LABEL_LEN || executable(label)
            {
                return Err(invalid(
                    "Provide a bounded plain-text label for every workspace document node.",
                ));
            }
        }
        if let Some(text) = &node.text {
            if text.trim().is_empty() || text.chars().count() > MAX_TEXT_LEN || executable(text) {
                return Err(invalid(
                    "Provide bounded plain-text content without executable markup for workspace document nodes.",
                ));
            }
        }
        if node.props.len() > MAX_PROPS {
            return Err(invalid(
                "Provide at most 16 props for every workspace document node.",
            ));
        }
        for name in node.props.keys() {
            if !identifier(name) {
                return Err(invalid(
                    "Provide snake_case prop names for workspace document nodes.",
                ));
            }
            if core_reference(name) || core_segment(name) {
                return Err(core_reference_error());
            }
        }
        if let Some(NodePropValue::Text(text)) = node.props.get("field")
            && (core_reference(text) || core_segment(text))
        {
            return Err(core_reference_error());
        }
        let Some(widget) = approved_widget(&node.component) else {
            if structural_version(&node.component).is_none() {
                return Err(unknown_component());
            }
            if !node.props.is_empty() || node.field.is_some() {
                return Err(unknown_property());
            }
            if node.component == STRUCTURAL_SECTION && node.text.is_some() {
                return Err(unknown_property());
            }
            if node.component == STRUCTURAL_TEXT && node.label.is_some() {
                return Err(unknown_property());
            }
            if node
                .label
                .as_deref()
                .is_some_and(super::workspace_components::executable)
            {
                return Err(invalid(
                    "Provide a bounded plain-text label for every workspace document node.",
                ));
            }
            if node
                .text
                .as_deref()
                .is_some_and(super::workspace_components::executable)
            {
                return Err(invalid(
                    "Provide bounded plain-text content without executable markup for workspace document nodes.",
                ));
            }
            return self.nodes(&node.children, depth + 1);
        };
        if node.text.is_some() {
            return Err(unknown_property());
        }
        for (name, value) in &node.props {
            if let NodePropValue::Text(text) = value
                && widget.properties.iter().any(|spec| {
                    spec.name == name.as_str() && matches!(spec.kind, WidgetPropertyKind::Text)
                })
                && executable(text)
            {
                return Err(prop_mismatch());
            }
        }
        let mut properties: BTreeMap<String, serde_json::Value> = node
            .props
            .iter()
            .map(|(name, value)| (name.clone(), node_prop_value(value)))
            .collect();
        match (&node.field, properties.get("field")) {
            (Some(field), Some(serde_json::Value::String(prop))) if field != prop => {
                return Err(invalid(
                    "Provide one field binding for every workspace document node.",
                ));
            }
            (Some(field), None) => {
                properties.insert("field".to_owned(), serde_json::Value::String(field.clone()));
            }
            _ => {}
        }
        match (&node.label, properties.get("label")) {
            (Some(label), Some(serde_json::Value::String(prop))) if label != prop => {
                return Err(invalid(
                    "Provide one label for every workspace document node.",
                ));
            }
            (Some(label), None) => {
                properties.insert("label".to_owned(), serde_json::Value::String(label.clone()));
            }
            _ => {}
        }
        WidgetInstance {
            id: node.id.clone(),
            company_id: self.menu.company_id.clone(),
            widget: node.component.clone(),
            version: widget.version,
            menu_id: Some(self.menu.id.clone()),
            properties,
        }
        .validate_for_menu(self.menu)
        .map_err(registry_error)?;
        if node.component == MENU_FORM {
            return self.menu_form_children(node, depth);
        }
        self.nodes(&node.children, depth + 1)
    }

    fn menu_form_children(
        &mut self,
        node: &DocumentNode,
        depth: usize,
    ) -> Result<(), BusinessError> {
        if node.children.is_empty() || node.children.len() > MAX_MENU_FORM_FIELDS {
            return Err(invalid(
                "A menu_form workspace node requires between 1 and 32 menu_field_value fields.",
            ));
        }
        if depth + 1 > MAX_DEPTH {
            return Err(too_deep());
        }
        let mut fields: BTreeSet<String> = BTreeSet::new();
        for child in &node.children {
            if child.component != MENU_FORM_LEAF || !child.children.is_empty() {
                return Err(invalid(
                    "A menu_form workspace node accepts only direct menu_field_value fields without nested children.",
                ));
            }
            if let Some(field) = effective_field(child)? {
                if core_reference(&field) || core_segment(&field) {
                    return Err(core_reference_error());
                }
                if !identifier(&field) {
                    return Err(invalid(
                        "Provide a snake_case supplementary menu field name for bound nodes.",
                    ));
                }
                if !self.menu_fields.contains(&field) {
                    return Err(unknown_field());
                }
                if !fields.insert(field) {
                    return Err(invalid(
                        "Provide distinct menu fields in every menu_form workspace node.",
                    ));
                }
            }
        }
        for child in &node.children {
            self.nodes += 1;
            if self.nodes > MAX_NODES {
                return Err(invalid(
                    "Provide at most 200 nodes in a workspace document.",
                ));
            }
            self.node(child, depth + 1)?;
        }
        Ok(())
    }
}

fn effective_field(node: &DocumentNode) -> Result<Option<String>, BusinessError> {
    match (&node.field, node.props.get("field")) {
        (Some(field), Some(NodePropValue::Text(prop))) if field != prop => Err(invalid(
            "Provide one field binding for every workspace document node.",
        )),
        (Some(field), _) => Ok(Some(field.clone())),
        (None, Some(NodePropValue::Text(prop))) => Ok(Some(prop.clone())),
        _ => Ok(None),
    }
}

fn node_prop_value(value: &NodePropValue) -> serde_json::Value {
    match value {
        NodePropValue::Text(text) => serde_json::Value::String(text.clone()),
        NodePropValue::Number(number) => serde_json::Value::from(*number),
        NodePropValue::Boolean(boolean) => serde_json::Value::from(*boolean),
    }
}

enum PrescanFailure {
    Deep,
    Invalid(&'static str),
}

fn prescan_document(document: &WorkspaceDocument) -> Result<(), PrescanFailure> {
    if document.pages.len() > MAX_PAGES {
        return Err(PrescanFailure::Invalid(
            "Provide at most 20 pages in a supplementary workspace document.",
        ));
    }
    let mut ids: BTreeSet<String> = BTreeSet::new();
    if !ids.insert(id_key(&document.id)) || !ids.insert(id_key(&document.menu_id)) {
        return Err(PrescanFailure::Invalid(
            "Provide a unique bounded id for every supplementary workspace page and node.",
        ));
    }
    let mut routes: BTreeSet<String> = BTreeSet::new();
    let mut total: usize = 0;
    for page in &document.pages {
        if !ids.insert(id_key(&page.id)) {
            return Err(PrescanFailure::Invalid(
                "Provide a unique bounded id for every supplementary workspace page and node.",
            ));
        }
        if !routes.insert(id_key(&page.route)) {
            return Err(PrescanFailure::Invalid(
                "Provide a unique bounded extension route for every supplementary workspace page.",
            ));
        }
        prescan_nodes(&page.children, &mut ids, &mut total)?;
    }
    Ok(())
}

fn prescan_nodes(
    roots: &[DocumentNode],
    ids: &mut BTreeSet<String>,
    total: &mut usize,
) -> Result<(), PrescanFailure> {
    if roots.len() > MAX_CHILDREN {
        return Err(PrescanFailure::Invalid(
            "Provide at most 20 child nodes per workspace document node.",
        ));
    }
    let mut stack: Vec<(&DocumentNode, usize)> = roots.iter().map(|node| (node, 1)).collect();
    while let Some((node, depth)) = stack.pop() {
        if depth > MAX_DEPTH {
            return Err(PrescanFailure::Deep);
        }
        *total += 1;
        if *total > MAX_NODES {
            return Err(PrescanFailure::Invalid(
                "Provide at most 200 nodes in a workspace document.",
            ));
        }
        if !ids.insert(id_key(&node.id)) {
            return Err(PrescanFailure::Invalid(
                "Provide a unique bounded id for every supplementary workspace page and node.",
            ));
        }
        let limit = if node.component == MENU_FORM {
            MAX_MENU_FORM_FIELDS
        } else {
            MAX_CHILDREN
        };
        if node.children.len() > limit {
            return Err(PrescanFailure::Invalid(
                "Provide at most 20 child nodes per workspace document node.",
            ));
        }
        for (name, value) in &node.props {
            if !identifier(name) {
                return Err(PrescanFailure::Invalid(
                    "Provide a declarative supplementary workspace document without executable content or unknown fields.",
                ));
            }
            let declared = approved_widget(&node.component).and_then(|widget| {
                widget
                    .properties
                    .iter()
                    .find(|spec| spec.name == name.as_str())
            });
            let Some(spec) = declared else {
                return Err(PrescanFailure::Invalid(
                    "Provide a declarative supplementary workspace document without executable content or unknown fields.",
                ));
            };
            if !matches!(spec.kind, WidgetPropertyKind::Url)
                && let NodePropValue::Text(text) = value
                && executable(text)
            {
                return Err(PrescanFailure::Invalid(
                    "Provide a declarative supplementary workspace document without executable content or unknown fields.",
                ));
            }
        }
        for child in &node.children {
            stack.push((child, depth + 1));
        }
    }
    Ok(())
}

fn canonical_value(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, canonical_value(value)))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect(),
        ),
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(canonical_value).collect())
        }
        value => value,
    }
}

fn canonical_node(node: &DocumentNode) -> serde_json::Value {
    canonical_node_at(node, 1)
}

fn canonical_node_at(node: &DocumentNode, depth: usize) -> serde_json::Value {
    let mut props: BTreeMap<String, serde_json::Value> = node
        .props
        .iter()
        .map(|(name, value)| (name.clone(), node_prop_value(value)))
        .collect();
    if let Some(field) = &node.field {
        props
            .entry("field".to_owned())
            .or_insert_with(|| serde_json::Value::String(field.clone()));
    }
    if let Some(label) = &node.label {
        props
            .entry("label".to_owned())
            .or_insert_with(|| serde_json::Value::String(label.clone()));
    }
    let mut object = serde_json::Map::new();
    object.insert(
        "children".to_owned(),
        if depth >= MAX_DEPTH {
            serde_json::Value::Array(Vec::new())
        } else {
            serde_json::Value::Array(
                node.children
                    .iter()
                    .map(|child| canonical_node_at(child, depth + 1))
                    .collect(),
            )
        },
    );
    object.insert(
        "component".to_owned(),
        serde_json::Value::String(node.component.clone()),
    );
    object.insert(
        "componentVersion".to_owned(),
        serde_json::Value::from(component_version(&node.component)),
    );
    object.insert("id".to_owned(), serde_json::Value::String(node.id.clone()));
    object.insert(
        "props".to_owned(),
        serde_json::Value::Object(props.into_iter().collect()),
    );
    if let Some(text) = &node.text {
        object.insert("text".to_owned(), serde_json::Value::String(text.clone()));
    }
    serde_json::Value::Object(object)
}

fn canonical_page(page: &PageDocument) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    object.insert(
        "children".to_owned(),
        serde_json::Value::Array(page.children.iter().map(canonical_node).collect()),
    );
    object.insert("id".to_owned(), serde_json::Value::String(page.id.clone()));
    object.insert(
        "route".to_owned(),
        serde_json::Value::String(page.route.clone()),
    );
    object.insert(
        "title".to_owned(),
        serde_json::Value::String(page.title.clone()),
    );
    serde_json::Value::Object(object)
}

impl WorkspaceDocument {
    pub fn parse(value: &serde_json::Value) -> Result<Self, BusinessError> {
        if !bounded_workspace_value(value) {
            return Err(invalid(
                "Provide a bounded declarative supplementary workspace document without executable content or unknown fields.",
            ));
        }
        serde_json::from_value(value.clone()).map_err(|_| {
            invalid(
                "Provide a declarative supplementary workspace document without executable content or unknown fields.",
            )
        })
    }

    pub fn validate(
        &self,
        menu: &MenuDefinition,
        approved: &ApprovedFields,
    ) -> Result<(), BusinessError> {
        self.validate_for_version(menu, approved, self.version)
    }

    pub fn validate_for_version(
        &self,
        menu: &MenuDefinition,
        approved: &ApprovedFields,
        expected_version: i64,
    ) -> Result<(), BusinessError> {
        menu.validate_approved(approved)?;
        if !bounded(&self.id, MAX_ID_LEN)
            || !bounded(&self.company_id, MAX_ID_LEN)
            || !bounded(&self.title, MAX_TITLE_LEN)
        {
            return Err(invalid(
                "Provide a supplementary workspace document id, Company scope, and title.",
            ));
        }
        if self.version < 1 {
            return Err(invalid(
                "Provide a supplementary workspace document version of at least 1.",
            ));
        }
        if expected_version < 1 || expected_version != self.version {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORKSPACE_DOCUMENT_VERSION_MISMATCH",
                "Validate only against the current supplementary workspace document version.",
            ));
        }
        if !bounded(&self.menu_id, MAX_ID_LEN) {
            return Err(invalid(
                "Provide the supplementary menu id this workspace document extends.",
            ));
        }
        if core_reference(&self.menu_id) || core_segment(&self.menu_id) {
            return Err(core_reference_error());
        }
        if self.menu_id != menu.id || self.company_id != menu.company_id {
            return Err(invalid(
                "Bind a supplementary workspace document only to its own Company menu.",
            ));
        }
        if id_key(&self.id) == id_key(&self.menu_id) {
            return Err(invalid(
                "Provide distinct ids for a supplementary workspace document, its menu, pages, and nodes.",
            ));
        }
        if self.state == MenuDefinitionState::Published
            && menu.state != MenuDefinitionState::Published
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORKSPACE_DOCUMENT_MENU_NOT_PUBLISHED",
                "Publish a supplementary workspace document only against a published menu version.",
            ));
        }
        if self.pages.is_empty() || self.pages.len() > MAX_PAGES {
            return Err(invalid(
                "Provide between 1 and 20 pages in a supplementary workspace document.",
            ));
        }
        let menu_fields: BTreeSet<String> =
            menu.fields.iter().map(|field| field.name.clone()).collect();
        let mut walk = Walk {
            menu,
            menu_fields: &menu_fields,
            ids: BTreeSet::from([id_key(&self.id), id_key(&self.menu_id)]),
            nodes: 0,
        };
        let mut routes: BTreeSet<String> = BTreeSet::new();
        for page in &self.pages {
            if !bounded(&page.id, MAX_ID_LEN) || !walk.ids.insert(id_key(&page.id)) {
                return Err(invalid(
                    "Provide a unique bounded id for every supplementary workspace page.",
                ));
            }
            if route_core(&page.id) {
                return Err(core_reference_error());
            }
            if !bounded(&page.title, MAX_TITLE_LEN) {
                return Err(invalid(
                    "Provide a title for every supplementary workspace page.",
                ));
            }
            if route_core(&page.route) {
                return Err(core_reference_error());
            }
            if !valid_route(&page.route) || !routes.insert(id_key(&page.route)) {
                return Err(invalid(
                    "Provide a unique bounded extension route for every supplementary workspace page.",
                ));
            }
            if page.children.is_empty() {
                return Err(invalid(
                    "Provide at least one node for every supplementary workspace page.",
                ));
            }
            walk.nodes(&page.children, 1)?;
        }
        Ok(())
    }

    pub fn content_hash(&self) -> String {
        let mut root = serde_json::Map::new();
        root.insert(
            "companyId".to_owned(),
            serde_json::Value::String(self.company_id.clone()),
        );
        root.insert("id".to_owned(), serde_json::Value::String(self.id.clone()));
        root.insert(
            "menuId".to_owned(),
            serde_json::Value::String(self.menu_id.clone()),
        );
        root.insert(
            "pages".to_owned(),
            serde_json::Value::Array(self.pages.iter().map(canonical_page).collect()),
        );
        root.insert(
            "registryVersion".to_owned(),
            serde_json::Value::from(WIDGET_REGISTRY_VERSION),
        );
        root.insert(
            "state".to_owned(),
            serde_json::Value::String(self.state.as_str().to_owned()),
        );
        root.insert(
            "title".to_owned(),
            serde_json::Value::String(self.title.clone()),
        );
        root.insert("version".to_owned(), serde_json::Value::from(self.version));
        let bytes = serde_json::to_vec(&canonical_value(serde_json::Value::Object(root)))
            .expect("canonical workspace document must serialize for content hashing");
        ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{MenuField, MenuFieldKind, MenuStorageBinding};
    use serde_json::json;

    fn approved() -> ApprovedFields {
        ApprovedFields::new(["shift.note".to_owned(), "shift.hours".to_owned()].into_iter())
    }

    fn menu() -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                MenuField {
                    name: "note".to_owned(),
                    label: "Note".to_owned(),
                    kind: MenuFieldKind::Text,
                    required: false,
                    validation: None,
                    default: None,
                    audience: Vec::new(),
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.note".to_owned(),
                },
                MenuField {
                    name: "hours".to_owned(),
                    label: "Hours".to_owned(),
                    kind: MenuFieldKind::Number,
                    required: false,
                    validation: None,
                    default: None,
                    audience: Vec::new(),
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.hours".to_owned(),
                },
            ],
        }
    }

    fn node(id: &str, component: &str) -> DocumentNode {
        DocumentNode {
            id: id.to_owned(),
            component: component.to_owned(),
            field: None,
            label: None,
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        }
    }

    fn valid() -> WorkspaceDocument {
        let mut field_node = node("node-note", "menu_field_value");
        field_node.field = Some("note".to_owned());
        field_node.label = Some("Note".to_owned());
        field_node
            .props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        field_node
            .props
            .insert("label".to_owned(), NodePropValue::Text("Note".to_owned()));
        let mut section = node("node-main", "section");
        section.children = vec![field_node];
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            state: MenuDefinitionState::Draft,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![section],
            }],
        }
    }

    fn nested(depth: usize) -> DocumentNode {
        if depth == 1 {
            return node("node-1", "text");
        }
        let mut outer = node(&format!("node-{depth}"), "section");
        outer.children = vec![nested(depth - 1)];
        outer
    }

    #[test]
    fn accepts_a_valid_document_from_json_and_from_values() {
        let value = json!({
            "id": "workspace-shift",
            "companyId": "company",
            "title": "Shift workspace",
            "version": 1,
            "state": "draft",
            "menuId": "menu-shift-record",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift-record",
                "children": [{
                    "id": "node-main",
                    "component": "section",
                    "children": [{
                        "id": "node-note",
                        "component": "menu_field_value",
                        "field": "note",
                        "label": "Note",
                        "props": {"show_empty": false}
                    }]
                }]
            }]
        });
        let parsed = WorkspaceDocument::parse(&value).unwrap();
        assert_eq!(parsed.pages.len(), 1);
        assert_eq!(parsed.state, MenuDefinitionState::Draft);
        parsed.validate(&menu(), &approved()).unwrap();
        valid().validate(&menu(), &approved()).unwrap();
        valid()
            .validate_for_version(&menu(), &approved(), 1)
            .unwrap();
    }

    #[test]
    fn rejects_version_mismatch_and_published_against_unpublished_menu() {
        assert_eq!(
            valid()
                .validate_for_version(&menu(), &approved(), 2)
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_VERSION_MISMATCH"
        );
        let mut unversioned = valid();
        unversioned.version = 0;
        assert_eq!(
            unversioned.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut published = valid();
        published.state = MenuDefinitionState::Published;
        let mut draft_menu = menu();
        draft_menu.state = MenuDefinitionState::Draft;
        assert_eq!(
            published
                .validate(&draft_menu, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_MENU_NOT_PUBLISHED"
        );
        published.validate(&menu(), &approved()).unwrap();
    }

    #[test]
    fn rejects_unknown_fields_and_executable_props_at_parse() {
        for value in [
            json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record", "script": "alert(1)",
                   "pages": [{"id": "p", "title": "P", "route": "ext/x",
                              "children": [{"id": "n", "component": "text"}]}]}),
            json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record",
                   "pages": [{"id": "p", "title": "P", "route": "ext/x", "href": "https://example.com",
                              "children": [{"id": "n", "component": "text"}]}]}),
            json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record",
                   "pages": [{"id": "p", "title": "P", "route": "ext/x",
                              "children": [{"id": "n", "component": "text", "html": "<b>x</b>"}]}]}),
            json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record",
                   "pages": [{"id": "p", "title": "P", "route": "ext/x",
                              "children": [{"id": "n", "component": "text",
                                            "props": {"handler": {"run": true}}}]}]}),
            json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record",
                   "pages": [{"id": "p", "title": "P", "route": "ext/x",
                              "children": [{"id": "n", "component": "text",
                                            "props": {"items": [1, 2]}}]}]}),
        ] {
            assert_eq!(
                WorkspaceDocument::parse(&value).unwrap_err().code,
                "WORKSPACE_DOCUMENT_INVALID",
                "{value}"
            );
        }
    }

    #[test]
    fn parse_rejects_unknown_and_executable_props_in_nested_definitions() {
        for props in [
            json!({"onClick": "run()"}),
            json!({"on_click": "run()"}),
            json!({"handler": "<script>alert(1)</script>"}),
            json!({"caption": "javascript:alert(1)"}),
            json!({"caption": "Note"}),
            json!({"bogus": true}),
        ] {
            let value = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record",
                   "pages": [{"id": "p", "title": "P", "route": "ext/x",
                              "children": [{"id": "n-main", "component": "section",
                                            "children": [{"id": "n", "component": "text",
                                                          "props": props}]}]}]});
            assert_eq!(
                WorkspaceDocument::parse(&value).unwrap_err().code,
                "WORKSPACE_DOCUMENT_INVALID",
                "{value}"
            );
            assert!(
                serde_json::from_str::<WorkspaceDocument>(&value.to_string()).is_err(),
                "{value}"
            );
        }
        let value = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [{"id": "p", "title": "P", "route": "ext/x",
                          "children": [{"id": "n-main", "component": "section",
                                        "children": [{"id": "n", "component": "menu_field_value",
                                                      "props": {"field": "note",
                                                                "label": "<script>alert(1)</script>"}}]}]}]});
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let value = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [{"id": "p", "title": "P", "route": "ext/x",
                          "children": [{"id": "n-main", "component": "section",
                                        "children": [{"id": "n", "component": "menu_link",
                                                      "props": {"label": "Open",
                                                                "url": "https://example.com/shift"}}]}]}]});
        assert!(WorkspaceDocument::parse(&value).is_ok());
    }

    #[test]
    fn rejects_executable_strings_in_text_label_props_and_title() {
        for text in [
            "<script>alert(1)</script>",
            "javascript:alert(1)",
            "<img src=x onerror=alert(1)>",
            "{{7*7}}",
            "https://example.com/x",
        ] {
            let mut document = valid();
            document.pages[0].children[0].text = Some(text.to_owned());
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_INVALID",
                "{text}"
            );
            let mut document = valid();
            let section = &mut document.pages[0].children[0];
            section
                .props
                .insert("caption".to_owned(), NodePropValue::Text(text.to_owned()));
            assert!(document.validate(&menu(), &approved()).is_err(), "{text}");
        }
        let mut document = valid();
        document.title = "<svg onload=alert(1)>".to_owned();
        assert!(document.validate(&menu(), &approved()).is_err());
        let mut document = valid();
        document.pages[0].children[0].children[0].props.insert(
            "onClick".to_owned(),
            NodePropValue::Text("run()".to_owned()),
        );
        assert!(document.validate(&menu(), &approved()).is_err());
    }

    #[test]
    fn rejects_core_routes_and_core_references() {
        for route in [
            "core/shift-record",
            "core_shift-record",
            "ext/core-record",
            "ext/core_shift",
            "core.shift-record",
        ] {
            let mut document = valid();
            document.pages[0].route = route.to_owned();
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_CORE_REFERENCE",
                "{route}"
            );
        }
        for id in [
            "core-shift-record",
            "core_shift-record",
            "ext/core-record",
            "CORE-shift-record",
            "%63ore-shift-record",
        ] {
            let mut document = valid();
            document.pages[0].id = id.to_owned();
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_CORE_REFERENCE",
                "{id}"
            );
        }
        let mut document = valid();
        document.pages[0].id = "score-shift-record".to_owned();
        document.validate(&menu(), &approved()).unwrap();
        for route in [
            "/ext/shift-record",
            "ext//shift-record",
            "ext/../shift-record",
            "ext/",
            "EXT/shift-record",
            "https://example.com/shift",
        ] {
            let mut document = valid();
            document.pages[0].route = route.to_owned();
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_INVALID",
                "{route}"
            );
        }
        let mut document = valid();
        document.pages[0].children[0].component = "core_section".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut document = valid();
        document.pages[0].children[0].children[0]
            .props
            .insert("core_flag".to_owned(), NodePropValue::Boolean(true));
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut document = valid();
        document.menu_id = "core-menu".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
    }

    #[test]
    fn rejects_core_page_id_whitespace_variants() {
        for id in [
            "co re-shift-record",
            "co\tre-shift-record",
            "co\nre-shift-record",
            "co\u{00a0}re-shift-record",
            "co\u{3000}re-shift-record",
            "CO RE-shift-record",
            "c o r e-shift-record",
            "co%20re-shift-record",
            "co%09re-shift-record",
            "co%2520re-shift-record",
            "co&#32;re-shift-record",
            "co&#9;re-shift-record",
            "ext/co re-record",
            " core-shift-record ",
            "%20core-shift-record",
        ] {
            let mut document = valid();
            document.pages[0].id = id.to_owned();
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_CORE_REFERENCE",
                "{id:?}"
            );
        }
        let mut document = valid();
        document.pages[0].id = "co operative-shift-record".to_owned();
        document.validate(&menu(), &approved()).unwrap();
    }

    #[test]
    fn rejects_unknown_fields_mismatched_menu_and_unapproved_menu_fields() {
        let mut document = valid();
        document.pages[0].children[0].children[0].field = Some("amount".to_owned());
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_FIELD"
        );
        let mut document = valid();
        document.menu_id = "menu-other".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.company_id = "other-company".to_owned();
        assert!(document.validate(&menu(), &approved()).is_err());
        let mut bad_menu = menu();
        bad_menu.fields[0].extension_field = "shift.other".to_owned();
        assert_eq!(
            valid().validate(&bad_menu, &approved()).unwrap_err().code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        let mut bad_menu = menu();
        bad_menu.storage.collection = "core_shift_records".to_owned();
        assert_eq!(
            valid().validate(&bad_menu, &approved()).unwrap_err().code,
            "MENU_DEFINITION_CORE_BINDING"
        );
    }

    #[test]
    fn rejects_overdepth_and_accepts_max_depth() {
        let mut document = valid();
        document.pages[0].children = vec![nested(MAX_DEPTH)];
        document.validate(&menu(), &approved()).unwrap();
        let mut document = valid();
        document.pages[0].children = vec![nested(MAX_DEPTH + 1)];
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_TOO_DEEP"
        );
    }

    #[test]
    fn rejects_duplicate_ids_routes_empty_pages_and_non_snake_names() {
        let mut document = valid();
        let mut second = document.pages[0].clone();
        second.id = "page-second".to_owned();
        second.children[0].id = "node-other".to_owned();
        second.children[0].children[0].id = "node-note-2".to_owned();
        document.pages.push(second);
        assert!(document.validate(&menu(), &approved()).is_err());
        let mut document = valid();
        let mut second = document.pages[0].clone();
        second.id = "page-second".to_owned();
        second.route = "ext/other".to_owned();
        second.children[0].id = "node-other".to_owned();
        second.children[0].children[0].id = "node-note-2".to_owned();
        document.pages.push(second);
        document.validate(&menu(), &approved()).unwrap();
        let mut document = valid();
        document.pages.clear();
        assert!(document.validate(&menu(), &approved()).is_err());
        let mut document = valid();
        document.pages[0].children.clear();
        assert!(document.validate(&menu(), &approved()).is_err());
        let mut document = valid();
        document.pages[0].children[0].component = "Section".to_owned();
        assert!(document.validate(&menu(), &approved()).is_err());
        let mut document = valid();
        document.pages[0].children[0].children[0].id = "node-main".to_owned();
        assert!(document.validate(&menu(), &approved()).is_err());
    }

    #[test]
    fn validates_widget_props_against_the_approved_registry() {
        let mut document = valid();
        document.pages[0].children[0].children[0]
            .props
            .insert("bogus".to_owned(), NodePropValue::Boolean(true));
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
        let mut document = valid();
        document.pages[0].children[0].children[0].props =
            BTreeMap::from([("show_empty".to_owned(), NodePropValue::Number(1))]);
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH"
        );
        let mut document = valid();
        document.pages[0].children[0].children[0].field = None;
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_REQUIRED_PROPERTY_MISSING"
        );
        let mut document = valid();
        let leaf = &mut document.pages[0].children[0].children[0];
        leaf.component = "menu_status".to_owned();
        leaf.props = BTreeMap::from([("label".to_owned(), NodePropValue::Text("Note".to_owned()))]);
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_FIELD_KIND_MISMATCH"
        );
        let mut document = valid();
        let leaf = &mut document.pages[0].children[0].children[0];
        leaf.component = "menu_link".to_owned();
        leaf.field = None;
        leaf.props = BTreeMap::from([(
            "url".to_owned(),
            NodePropValue::Text("https://example.com/shift".to_owned()),
        )]);
        document.validate(&menu(), &approved()).unwrap();
        let mut document = valid();
        let leaf = &mut document.pages[0].children[0].children[0];
        leaf.component = "menu_link".to_owned();
        leaf.field = None;
        leaf.props = BTreeMap::from([(
            "url".to_owned(),
            NodePropValue::Text("javascript:alert(1)".to_owned()),
        )]);
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH"
        );
        let mut document = valid();
        document.pages[0].children[0]
            .props
            .insert("caption".to_owned(), NodePropValue::Text("Note".to_owned()));
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
        let mut document = valid();
        let leaf = &mut document.pages[0].children[0].children[0];
        leaf.component = "menu_link".to_owned();
        leaf.field = None;
        leaf.props = BTreeMap::from([(
            "url".to_owned(),
            NodePropValue::Text("https://user:pass@example.com/shift".to_owned()),
        )]);
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH"
        );
    }

    #[test]
    fn content_hash_is_stable_and_changes_with_content() {
        let first = valid();
        let mut reordered = valid();
        reordered.pages[0].children[0].children[0].props = BTreeMap::from([
            ("label".to_owned(), NodePropValue::Text("Note".to_owned())),
            ("show_empty".to_owned(), NodePropValue::Boolean(false)),
        ]);
        assert_eq!(first.content_hash(), reordered.content_hash());
        let mut changed = valid();
        changed.title = "Other workspace".to_owned();
        assert_ne!(first.content_hash(), changed.content_hash());
    }

    #[test]
    fn rejects_unapproved_containers_and_accepts_explicit_structural_types() {
        for component in ["script", "div", "iframe", "custom_container", "html"] {
            let mut document = valid();
            document.pages[0].children[0].component = component.to_owned();
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_INVALID",
                "{component}"
            );
        }
        let mut document = valid();
        document.pages[0].children[0].label = Some("Main".to_owned());
        document.validate(&menu(), &approved()).unwrap();
        let mut document = valid();
        let mut text = node("node-text", "text");
        text.text = Some("Plain text".to_owned());
        document.pages[0].children = vec![text];
        document.validate(&menu(), &approved()).unwrap();
    }

    #[test]
    fn rejects_text_on_non_text_nodes() {
        let mut document = valid();
        document.pages[0].children[0].children[0].text = Some("Plain hidden text".to_owned());
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
        let mut document = valid();
        document.pages[0].children[0].text = Some("Plain hidden text".to_owned());
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
        let mut document = valid();
        let mut text = node("node-text", "text");
        text.label = Some("Label".to_owned());
        document.pages[0].children = vec![text];
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
    }

    #[test]
    fn rejects_executable_text_props_on_widgets() {
        for text in ["{{7*7}}", "https://example.com/x", "<b>Note</b>", r"a\b"] {
            let mut document = valid();
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.label = None;
            leaf.props
                .insert("label".to_owned(), NodePropValue::Text(text.to_owned()));
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH",
                "{text}"
            );
        }
    }

    #[test]
    fn rejects_encoded_executable_structural_text_and_labels() {
        for text in [
            "%6aavascript:alert(1)",
            "javascript%3aalert(1)",
            "%256aavascript%253aalert(1)",
            "&#106;avascript:alert(1)",
        ] {
            let mut document = valid();
            let mut text_node = node("node-text", "text");
            text_node.text = Some(text.to_owned());
            document.pages[0].children = vec![text_node];
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_INVALID",
                "{text}"
            );
            let mut document = valid();
            document.pages[0].children[0].label = Some(text.to_owned());
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_INVALID",
                "{text}"
            );
            let mut document = valid();
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.label = None;
            leaf.props
                .insert("label".to_owned(), NodePropValue::Text(text.to_owned()));
            assert_eq!(
                document.validate(&menu(), &approved()).unwrap_err().code,
                "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH",
                "{text}"
            );
        }
    }

    #[test]
    fn parse_rejects_unbounded_values_before_deserialization() {
        let mut child = json!({"id": "node-0", "component": "text"});
        for depth in 1..=200 {
            child =
                json!({"id": format!("node-{depth}"), "component": "section", "children": [child]});
        }
        let value = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
                           "menuId": "menu-shift-record",
                           "pages": [{"id": "p", "title": "P", "route": "ext/x",
                                      "children": [child]}]});
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
    }

    #[test]
    fn content_hash_is_canonical_across_field_and_label_placement() {
        let first = valid();
        let mut merged = valid();
        let leaf = &mut merged.pages[0].children[0].children[0];
        leaf.field = None;
        leaf.label = None;
        leaf.props
            .insert("field".to_owned(), NodePropValue::Text("note".to_owned()));
        assert_eq!(first.content_hash(), merged.content_hash());
        assert_eq!(first.content_hash().len(), 64);
        let mut changed = valid();
        changed.pages[0].children[0].children[0].component = "menu_field_list".to_owned();
        assert_ne!(first.content_hash(), changed.content_hash());
    }

    fn numbered_menu(count: usize) -> (MenuDefinition, ApprovedFields) {
        let fields: Vec<MenuField> = (0..count)
            .map(|index| MenuField {
                name: format!("field{index}"),
                label: format!("Field {index}"),
                kind: MenuFieldKind::Text,
                required: false,
                validation: None,
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                extension_field: format!("shift.field{index}"),
            })
            .collect();
        let approved =
            ApprovedFields::new((0..count).map(|index| format!("shift.field{index}")));
        (
            MenuDefinition {
                id: "menu-shift-record".to_owned(),
                company_id: "company".to_owned(),
                title: "Shift record".to_owned(),
                version: 1,
                state: MenuDefinitionState::Published,
                storage: MenuStorageBinding {
                    collection: "ext_shift_records".to_owned(),
                },
                fields,
            },
            approved,
        )
    }

    fn form_document(children: Vec<DocumentNode>) -> WorkspaceDocument {
        let mut form = node("node-form", "menu_form");
        form.children = children;
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            state: MenuDefinitionState::Draft,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![form],
            }],
        }
    }

    fn form_leaf(id: &str, field: &str) -> DocumentNode {
        let mut leaf = node(id, "menu_field_value");
        leaf.field = Some(field.to_owned());
        leaf
    }

    #[test]
    fn validates_menu_form_leaves_and_bindings() {
        let mut doc = form_document(vec![form_leaf("node-note", "note")]);
        doc.pages[0].children[0].label = Some("Shift form".to_owned());
        doc.validate(&menu(), &approved()).unwrap();
        let mut hours = form_leaf("node-hours", "hours");
        hours.field = None;
        hours
            .props
            .insert("field".to_owned(), NodePropValue::Text("hours".to_owned()));
        form_document(vec![form_leaf("node-note", "note"), hours])
            .validate(&menu(), &approved())
            .unwrap();
        let (menu32, approved32) = numbered_menu(32);
        let leaves: Vec<DocumentNode> = (0..32)
            .map(|index| form_leaf(&format!("node-field{index}"), &format!("field{index}")))
            .collect();
        form_document(leaves).validate(&menu32, &approved32).unwrap();
        let (menu33, approved33) = numbered_menu(33);
        let leaves: Vec<DocumentNode> = (0..33)
            .map(|index| form_leaf(&format!("node-field{index}"), &format!("field{index}")))
            .collect();
        assert_eq!(
            form_document(leaves)
                .validate(&menu33, &approved33)
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert_eq!(
            form_document(Vec::new())
                .validate(&menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert_eq!(
            form_document(vec![
                form_leaf("node-note", "note"),
                form_leaf("node-note-2", "note"),
            ])
            .validate(&menu(), &approved())
            .unwrap_err()
            .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut nested_leaf = form_leaf("node-note", "note");
        nested_leaf.children = vec![node("node-inner", "text")];
        assert_eq!(
            form_document(vec![nested_leaf])
                .validate(&menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut section = node("node-section", "section");
        section.children = vec![form_leaf("node-note", "note")];
        assert_eq!(
            form_document(vec![section])
                .validate(&menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut doc = form_document(vec![form_leaf("node-note", "note")]);
        doc.pages[0].children[0].field = Some("note".to_owned());
        assert_eq!(
            doc.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
        let mut doc = form_document(vec![form_leaf("node-note", "note")]);
        doc.pages[0].children[0]
            .props
            .insert("field".to_owned(), NodePropValue::Text("note".to_owned()));
        assert_eq!(
            doc.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
        let mut doc = form_document(vec![form_leaf("node-note", "note")]);
        doc.pages[0].children[0]
            .props
            .insert("bogus".to_owned(), NodePropValue::Boolean(true));
        assert_eq!(
            doc.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
        let mut doc = form_document(vec![form_leaf("node-note", "note")]);
        doc.pages[0].children[0].text = Some("Plain text".to_owned());
        assert_eq!(
            doc.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
        let mut doc = form_document(vec![form_leaf("node-note", "note")]);
        let form = &mut doc.pages[0].children[0];
        form.label = Some("Shift form".to_owned());
        form.props
            .insert("label".to_owned(), NodePropValue::Text("Other".to_owned()));
        assert_eq!(
            doc.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut leaf = form_leaf("node-note", "note");
        leaf.props
            .insert("field".to_owned(), NodePropValue::Text("hours".to_owned()));
        assert_eq!(
            form_document(vec![leaf])
                .validate(&menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert_eq!(
            form_document(vec![form_leaf("node-missing", "missing")])
                .validate(&menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_UNKNOWN_FIELD"
        );
        let mut leaf = form_leaf("node-missing", "missing");
        leaf.field = None;
        leaf.props.insert(
            "field".to_owned(),
            NodePropValue::Text("missing".to_owned()),
        );
        assert_eq!(
            form_document(vec![leaf])
                .validate(&menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_UNKNOWN_FIELD"
        );
        let mut leaf = node("node-note", "menu_field_value");
        leaf.label = Some("Note".to_owned());
        assert_eq!(
            form_document(vec![leaf])
                .validate(&menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_REQUIRED_PROPERTY_MISSING"
        );
    }

    fn deep_value(depth: usize) -> serde_json::Value {
        let mut node = json!({"id": "node-1", "component": "text"});
        for level in 2..=depth {
            node = json!({"id": format!("node-{level}"), "component": "section", "children": [node]});
        }
        json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [{"id": "page-main", "title": "P", "route": "ext/x",
                          "children": [node]}]})
    }

    #[test]
    fn deserialize_rejects_unbounded_recursion_and_conflicting_identifiers() {
        assert!(serde_json::from_str::<WorkspaceDocument>(&deep_value(MAX_DEPTH).to_string()).is_ok());
        WorkspaceDocument::parse(&deep_value(MAX_DEPTH)).unwrap();
        assert!(serde_json::from_str::<WorkspaceDocument>(&deep_value(MAX_DEPTH + 1).to_string()).is_err());
        assert_eq!(
            WorkspaceDocument::parse(&deep_value(MAX_DEPTH + 1))
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let duplicate_node = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [{"id": "page-main", "title": "P", "route": "ext/x",
                          "children": [{"id": "node-main", "component": "section",
                                        "children": [{"id": "node-main", "component": "text"}]}]}]});
        assert_eq!(
            WorkspaceDocument::parse(&duplicate_node).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert!(serde_json::from_str::<WorkspaceDocument>(&duplicate_node.to_string()).is_err());
        let page_node_conflict = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [{"id": "page-main", "title": "P", "route": "ext/x",
                          "children": [{"id": "page-main", "component": "text"}]}]});
        assert!(WorkspaceDocument::parse(&page_node_conflict).is_err());
        assert!(serde_json::from_str::<WorkspaceDocument>(&page_node_conflict.to_string()).is_err());
        let duplicate_pages = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [
                   {"id": "page-main", "title": "P", "route": "ext/x",
                    "children": [{"id": "node-1", "component": "text"}]},
                   {"id": "page-main", "title": "Q", "route": "ext/y",
                    "children": [{"id": "node-2", "component": "text"}]}
               ]});
        assert!(WorkspaceDocument::parse(&duplicate_pages).is_err());
        let duplicate_routes = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [
                   {"id": "page-main", "title": "P", "route": "ext/x",
                    "children": [{"id": "node-1", "component": "text"}]},
                   {"id": "page-second", "title": "Q", "route": "ext/x",
                    "children": [{"id": "node-2", "component": "text"}]}
               ]});
        assert!(WorkspaceDocument::parse(&duplicate_routes).is_err());
        let cross_page_duplicate = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [
                   {"id": "page-main", "title": "P", "route": "ext/x",
                    "children": [{"id": "node-1", "component": "text"}]},
                   {"id": "page-second", "title": "Q", "route": "ext/y",
                    "children": [{"id": "node-1", "component": "text"}]}
               ]});
        assert!(WorkspaceDocument::parse(&cross_page_duplicate).is_err());
        let duplicate_json_field = "{\"id\":\"w\",\"companyId\":\"company\",\"title\":\"T\",\"version\":1,\"menuId\":\"menu-shift-record\",\"pages\":[{\"id\":\"page-main\",\"title\":\"P\",\"route\":\"ext/x\",\"children\":[{\"id\":\"node-1\",\"id\":\"node-2\",\"component\":\"text\"}]}]}";
        assert!(serde_json::from_str::<WorkspaceDocument>(duplicate_json_field).is_err());
    }

    #[test]
    fn deserialize_rejects_unbounded_child_counts() {
        let wide = |component: &str, count: usize| {
            let children: Vec<serde_json::Value> = (0..count)
                .map(|index| json!({"id": format!("node-{index}"), "component": "text"}))
                .collect();
            json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record",
                   "pages": [{"id": "page-main", "title": "P", "route": "ext/x",
                              "children": [{"id": "node-root", "component": component,
                                            "children": children}]}]})
        };
        assert!(
            serde_json::from_str::<WorkspaceDocument>(&wide("section", MAX_CHILDREN).to_string())
                .is_ok()
        );
        assert!(
            serde_json::from_str::<WorkspaceDocument>(
                &wide("section", MAX_CHILDREN + 1).to_string()
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<WorkspaceDocument>(
                &wide("menu_form", MAX_MENU_FORM_FIELDS).to_string()
            )
            .is_ok()
        );
        assert!(
            serde_json::from_str::<WorkspaceDocument>(
                &wide("menu_form", MAX_MENU_FORM_FIELDS + 1).to_string()
            )
            .is_err()
        );
    }

    #[test]
    fn validate_rejects_page_node_id_conflicts_and_hashes_deep_documents() {
        let mut document = valid();
        document.pages[0].children[0].children[0].id = "page-main".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.pages[0].children = vec![nested(50)];
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_TOO_DEEP"
        );
        assert_eq!(document.content_hash().len(), 64);
    }

    #[test]
    fn rejects_duplicate_ids_across_sibling_containers_on_import() {
        let mut first = node("node-first", "section");
        first.children = vec![node("node-shared", "text")];
        let mut second = node("node-second", "section");
        second.children = vec![node("node-shared", "text")];
        let mut document = valid();
        document.pages[0].children = vec![first, second];
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let value = json!({"id": "w", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [{"id": "page-main", "title": "P", "route": "ext/x",
                          "children": [
                              {"id": "node-first", "component": "section",
                               "children": [{"id": "node-shared", "component": "text"}]},
                              {"id": "node-second", "component": "section",
                               "children": [{"id": "node-shared", "component": "text"}]}
                          ]}]});
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert!(serde_json::from_str::<WorkspaceDocument>(&value.to_string()).is_err());
        let mut form = node("node-form", "menu_form");
        form.children = vec![form_leaf("node-shared", "note")];
        let mut section = node("node-section", "section");
        section.children = vec![node("node-shared", "text")];
        let mut document = valid();
        document.pages[0].children = vec![form, section];
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut distinct = valid();
        let mut other = node("node-second", "section");
        other.children = vec![node("node-other", "text")];
        distinct.pages[0].children.push(other);
        distinct.validate(&menu(), &approved()).unwrap();
    }

    #[test]
    fn rejects_page_and_node_ids_matching_the_document_id() {
        let mut document = valid();
        document.pages[0].id = document.id.clone();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.pages[0].children[0].children[0].id = document.id.clone();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let value = json!({"id": "workspace-shift", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [{"id": "page-main", "title": "P", "route": "ext/x",
                          "children": [{"id": "workspace-shift", "component": "text"}]}]});
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert!(serde_json::from_str::<WorkspaceDocument>(&value.to_string()).is_err());
        valid().validate(&menu(), &approved()).unwrap();
    }

    #[test]
    fn versioned_import_rejects_duplicate_ids_across_nested_pages() {
        let mut mid = node("node-p1-mid", "section");
        mid.children = vec![node("node-shared", "text")];
        let mut root = node("node-p1-root", "section");
        root.children = vec![mid];
        let mut document = valid();
        document.pages[0].children = vec![root];
        document.pages.push(PageDocument {
            id: "page-second".to_owned(),
            title: "Second".to_owned(),
            route: "ext/second".to_owned(),
            children: vec![node("node-shared", "text")],
        });
        assert_eq!(
            document
                .validate_for_version(&menu(), &approved(), 1)
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert_eq!(
            document
                .validate_for_version(&menu(), &approved(), 2)
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_VERSION_MISMATCH"
        );
        let value = json!({"id": "workspace-shift", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [
                   {"id": "page-main", "title": "P", "route": "ext/x",
                    "children": [{"id": "node-p1-root", "component": "section",
                                  "children": [{"id": "node-p1-mid", "component": "section",
                                                "children": [{"id": "node-shared", "component": "text"}]}]}]},
                   {"id": "page-second", "title": "Q", "route": "ext/y",
                    "children": [{"id": "node-shared", "component": "text"}]}
               ]});
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert!(serde_json::from_str::<WorkspaceDocument>(&value.to_string()).is_err());
        let mut document = valid();
        let mut root = node("node-p1-root", "section");
        root.children = vec![node("node-shared", "text")];
        document.pages[0].children = vec![root];
        document.pages.push(PageDocument {
            id: "page-second".to_owned(),
            title: "Second".to_owned(),
            route: "ext/second".to_owned(),
            children: vec![node("node-shared-2", "text")],
        });
        document
            .validate_for_version(&menu(), &approved(), 1)
            .unwrap();
    }

    #[test]
    fn rejects_nested_page_schema_versions_on_import() {
        let control = json!({"id": "workspace-shift", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [
                   {"id": "page-main", "title": "P", "route": "ext/x",
                    "children": [{"id": "node-1", "component": "text"}]},
                   {"id": "page-second", "title": "Q", "route": "ext/y",
                    "children": [{"id": "node-2", "component": "text"}]}
               ]});
        assert!(WorkspaceDocument::parse(&control).is_ok());
        assert!(serde_json::from_str::<WorkspaceDocument>(&control.to_string()).is_ok());
        let mut value = control;
        value["pages"][1]
            .as_object_mut()
            .unwrap()
            .insert("version".to_owned(), json!(999));
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert!(serde_json::from_str::<WorkspaceDocument>(&value.to_string()).is_err());
        value["pages"][1]
            .as_object_mut()
            .unwrap()
            .remove("version");
        value["pages"][1]
            .as_object_mut()
            .unwrap()
            .insert("schemaVersion".to_owned(), json!(2));
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert!(serde_json::from_str::<WorkspaceDocument>(&value.to_string()).is_err());
        value["pages"][1]
            .as_object_mut()
            .unwrap()
            .remove("schemaVersion");
        value["pages"][1]["children"][0]
            .as_object_mut()
            .unwrap()
            .insert("componentVersion".to_owned(), json!(999));
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert!(serde_json::from_str::<WorkspaceDocument>(&value.to_string()).is_err());
    }

    #[test]
    fn rejects_page_node_and_document_ids_matching_the_menu_id() {
        let mut document = valid();
        document.pages[0].id = "menu-shift-record".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.pages[0].children[0].children[0].id = "menu-shift-record".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.id = "menu-shift-record".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        for value in [
            json!({"id": "workspace-shift", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record",
                   "pages": [{"id": "menu-shift-record", "title": "P", "route": "ext/x",
                              "children": [{"id": "node-1", "component": "text"}]}]}),
            json!({"id": "workspace-shift", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record",
                   "pages": [{"id": "page-main", "title": "P", "route": "ext/x",
                              "children": [{"id": "menu-shift-record", "component": "text"}]}]}),
            json!({"id": "menu-shift-record", "companyId": "company", "title": "T", "version": 1,
                   "menuId": "menu-shift-record",
                   "pages": [{"id": "page-main", "title": "P", "route": "ext/x",
                              "children": [{"id": "node-1", "component": "text"}]}]}),
        ] {
            assert_eq!(
                WorkspaceDocument::parse(&value).unwrap_err().code,
                "WORKSPACE_DOCUMENT_INVALID",
                "{value}"
            );
            assert!(serde_json::from_str::<WorkspaceDocument>(&value.to_string()).is_err());
        }
        valid().validate(&menu(), &approved()).unwrap();
    }

    #[test]
    fn rejects_ids_and_routes_colliding_only_after_normalization() {
        let mut document = valid();
        document.pages[0].id = "menu%2dshift-record".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.pages[0].children[0].children[0].id = "MENU-SHIFT-RECORD".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        let mut second = document.pages[0].clone();
        second.id = "PAGE-MAIN".to_owned();
        second.route = "ext/other".to_owned();
        second.children[0].id = "node-other".to_owned();
        second.children[0].children[0].id = "node-note-2".to_owned();
        document.pages.push(second);
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.pages[0].children[0].children[0].id = "Page-Main".to_owned();
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let value = json!({"id": "workspace-shift", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [
                   {"id": "page-main", "title": "P", "route": "ext/x",
                    "children": [{"id": "node-1", "component": "text"}]},
                   {"id": "PAGE-MAIN", "title": "Q", "route": "ext/y",
                    "children": [{"id": "node-2", "component": "text"}]}
               ]});
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert!(serde_json::from_str::<WorkspaceDocument>(&value.to_string()).is_err());
        let value = json!({"id": "workspace-shift", "companyId": "company", "title": "T", "version": 1,
               "menuId": "menu-shift-record",
               "pages": [
                   {"id": "page-main", "title": "P", "route": "ext/x",
                    "children": [{"id": "node-1", "component": "text"}]},
                   {"id": "page-second", "title": "Q", "route": "ext%2fx",
                    "children": [{"id": "node-2", "component": "text"}]}
               ]});
        assert_eq!(
            WorkspaceDocument::parse(&value).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        let mut second = document.pages[0].clone();
        second.id = "page_second".to_owned();
        second.route = "ext/other".to_owned();
        second.children[0].id = "node-other".to_owned();
        second.children[0].children[0].id = "node-note-2".to_owned();
        document.pages.push(second);
        document.validate(&menu(), &approved()).unwrap();
    }

    fn reviewed() -> (MenuDefinition, ApprovedFields) {
        let mut definition = menu();
        definition.fields.push(MenuField {
            name: "reviewed".to_owned(),
            label: "Reviewed".to_owned(),
            kind: MenuFieldKind::Boolean,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.reviewed".to_owned(),
        });
        let fields = ApprovedFields::new(
            ["shift.note", "shift.hours", "shift.reviewed"]
                .into_iter()
                .map(|field| field.to_owned()),
        );
        (definition, fields)
    }

    fn full() -> WorkspaceDocument {
        let mut value_node = node("node-value", "menu_field_value");
        value_node.field = Some("note".to_owned());
        value_node.label = Some("Note".to_owned());
        value_node
            .props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(true));
        let mut list_node = node("node-list", "menu_field_list");
        list_node.field = Some("hours".to_owned());
        list_node.label = Some("Hours".to_owned());
        list_node
            .props
            .insert("max_items".to_owned(), NodePropValue::Number(5));
        let mut link_node = node("node-link", "menu_link");
        link_node.label = Some("Open".to_owned());
        link_node.props.insert(
            "url".to_owned(),
            NodePropValue::Text("https://example.com/shift".to_owned()),
        );
        link_node
            .props
            .insert("target".to_owned(), NodePropValue::Text("_self".to_owned()));
        let mut status_node = node("node-status", "menu_status");
        status_node.field = Some("reviewed".to_owned());
        status_node.props.insert(
            "true_label".to_owned(),
            NodePropValue::Text("Yes".to_owned()),
        );
        status_node.props.insert(
            "false_label".to_owned(),
            NodePropValue::Text("No".to_owned()),
        );
        let mut text_node = node("node-text", "text");
        text_node.text = Some("Plain text".to_owned());
        let mut form_node = node("node-form", "menu_form");
        form_node.label = Some("Shift form".to_owned());
        form_node.children = vec![form_leaf("node-form-note", "note")];
        let mut section = node("node-main", "section");
        section.label = Some("Main".to_owned());
        section.children = vec![
            value_node,
            list_node,
            link_node,
            status_node,
            text_node,
            form_node,
        ];
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            state: MenuDefinitionState::Draft,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![section],
            }],
        }
    }

    #[test]
    fn valid_document_typed_roundtrip_equality() {
        let document = valid();
        let value = serde_json::to_value(&document).unwrap();
        let parsed = WorkspaceDocument::parse(&value).unwrap();
        assert_eq!(document, parsed);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), value);
        let text = serde_json::to_string(&document).unwrap();
        assert_eq!(
            serde_json::from_str::<WorkspaceDocument>(&text).unwrap(),
            document
        );
        parsed.validate(&menu(), &approved()).unwrap();
        assert_eq!(parsed.content_hash(), document.content_hash());
    }

    #[test]
    fn full_registry_document_validates_and_roundtrips() {
        let (definition, fields) = reviewed();
        let document = full();
        document.validate(&definition, &fields).unwrap();
        let value = serde_json::to_value(&document).unwrap();
        let parsed = WorkspaceDocument::parse(&value).unwrap();
        assert_eq!(document, parsed);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), value);
        parsed.validate(&definition, &fields).unwrap();
        assert_eq!(parsed.content_hash(), document.content_hash());
    }

    #[test]
    fn rejects_uncovered_bounds_and_bindings() {
        assert_eq!(
            valid()
                .validate_for_version(&menu(), &approved(), 0)
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_VERSION_MISMATCH"
        );
        let mut document = valid();
        for index in 1..=MAX_PAGES {
            let mut page = document.pages[0].clone();
            page.id = format!("page-extra-{index}");
            page.route = format!("ext/extra-{index}");
            page.children[0].id = format!("node-extra-{index}");
            page.children[0].children[0].id = format!("node-note-{index}");
            document.pages.push(page);
        }
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert_eq!(
            WorkspaceDocument::parse(&serde_json::to_value(&document).unwrap())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        let mut roots = Vec::new();
        for section_index in 0..20 {
            let mut section = node(&format!("node-wide-{section_index}"), "section");
            section.children = (0..11)
                .map(|leaf_index| {
                    node(
                        &format!("node-wide-{section_index}-{leaf_index}"),
                        "text",
                    )
                })
                .collect();
            roots.push(section);
        }
        document.pages[0].children = roots;
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert_eq!(
            WorkspaceDocument::parse(&serde_json::to_value(&document).unwrap())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        {
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.props.clear();
            for index in 0..=MAX_PROPS {
                leaf.props
                    .insert(format!("prop_{index}"), NodePropValue::Boolean(true));
            }
        }
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        assert_eq!(
            WorkspaceDocument::parse(&serde_json::to_value(&document).unwrap())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.pages[0].children[0].children[0].field = Some("Note".to_owned());
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        {
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.field = None;
            leaf.props.insert(
                "field".to_owned(),
                NodePropValue::Text("core_note".to_owned()),
            );
        }
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let (definition, fields) = reviewed();
        let mut document = full();
        document.pages[0].children[0].children[1]
            .props
            .insert("max_items".to_owned(), NodePropValue::Number(0));
        assert_eq!(
            document.validate(&definition, &fields).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = full();
        document.pages[0].children[0].children[1]
            .props
            .insert("max_items".to_owned(), NodePropValue::Text("5".to_owned()));
        assert_eq!(
            document.validate(&definition, &fields).unwrap_err().code,
            "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH"
        );
        let mut document = full();
        document.pages[0].children[0].children[2]
            .props
            .insert("target".to_owned(), NodePropValue::Text("_parent".to_owned()));
        assert_eq!(
            document.validate(&definition, &fields).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.title = "x".repeat(201);
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        document.pages[0].children[0].label = Some("x".repeat(121));
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = valid();
        let mut text_node = node("node-text", "text");
        text_node.text = Some("x".repeat(4001));
        document.pages[0].children = vec![text_node];
        assert_eq!(
            document.validate(&menu(), &approved()).unwrap_err().code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
    }
}
