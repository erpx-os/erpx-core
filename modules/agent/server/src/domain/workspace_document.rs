use super::supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState, core_reference, identifier,
};
use super::workspace_components::{
    WIDGET_REGISTRY_VERSION, WidgetInstance, WidgetPropertyKind, approved_widget,
    bounded_workspace_value,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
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
    value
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

fn route_core(route: &str) -> bool {
    route.split('/').any(core_segment) || core_reference(&route.replace('/', "."))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NodePropValue {
    Text(String),
    Number(i64),
    Boolean(bool),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageDocument {
    pub id: String,
    pub title: String,
    pub route: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<DocumentNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
        if !bounded(&node.id, MAX_ID_LEN) || !self.ids.insert(node.id.clone()) {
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
        self.nodes(&node.children, depth + 1)
    }
}

fn node_prop_value(value: &NodePropValue) -> serde_json::Value {
    match value {
        NodePropValue::Text(text) => serde_json::Value::String(text.clone()),
        NodePropValue::Number(number) => serde_json::Value::from(*number),
        NodePropValue::Boolean(boolean) => serde_json::Value::from(*boolean),
    }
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
        serde_json::Value::Array(node.children.iter().map(canonical_node).collect()),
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
            ids: BTreeSet::new(),
            nodes: 0,
        };
        let mut page_ids: BTreeSet<&str> = BTreeSet::new();
        let mut routes: BTreeSet<&str> = BTreeSet::new();
        for page in &self.pages {
            if !bounded(&page.id, MAX_ID_LEN) || !page_ids.insert(page.id.as_str()) {
                return Err(invalid(
                    "Provide a unique bounded id for every supplementary workspace page.",
                ));
            }
            if !bounded(&page.title, MAX_TITLE_LEN) {
                return Err(invalid(
                    "Provide a title for every supplementary workspace page.",
                ));
            }
            if route_core(&page.route) {
                return Err(core_reference_error());
            }
            if !valid_route(&page.route) || !routes.insert(page.route.as_str()) {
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
    use crate::domain::supplementary_menu::{MenuField, MenuFieldKind, MenuStorageBinding};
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
}
