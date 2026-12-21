use super::supplementary_menu::{ApprovedFields, MenuDefinition, MenuDefinitionState};
use super::workspace_components::{
    WIDGET_REGISTRY_VERSION, bounded_workspace_value, supported_widget,
};
use super::workspace_document::{
    DocumentNode, MAX_PAGES, NodePropValue, PageDocument, WorkspaceDocument,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const TEMPLATE_FORMAT_VERSION: i64 = 1;

const MAX_ID_LEN: usize = 180;
const MAX_TITLE_LEN: usize = 200;
const MAX_ROUTE_LEN: usize = 180;
const FORBIDDEN_KEY_PARTS: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "credential",
    "apikey",
    "privatekey",
    "authorization",
    "cookie",
    "accesskey",
];
const FORBIDDEN_KEYS: &[&str] = &[
    "companyid",
    "menuid",
    "state",
    "action",
    "actions",
    "command",
    "commands",
    "handler",
    "script",
    "html",
    "session",
    "sessionid",
    "pwd",
    "bearer",
];

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_TEMPLATE_INVALID", message)
}

fn unsupported() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_TEMPLATE_UNSUPPORTED",
        "Import only a supported portable workspace template format and widget registry version.",
    )
}

fn unmapped_id() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TEMPLATE_UNMAPPED_ID",
        "Rebind every page, node, and field identifier in a portable workspace template explicitly.",
    )
}

fn unused_mapping() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TEMPLATE_UNUSED_MAPPING",
        "Provide rebinding entries only for identifiers present in the portable workspace template.",
    )
}

fn forbidden_content() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
        "A portable workspace template carries allowlisted layout only, without identity, secrets, data, or active actions.",
    )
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

fn forbidden_key(key: &str) -> bool {
    let normalized: String = key
        .to_lowercase()
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect();
    FORBIDDEN_KEYS.contains(&normalized.as_str())
        || FORBIDDEN_KEY_PARTS
            .iter()
            .any(|part| normalized.contains(part))
}

fn scan_value(value: &serde_json::Value) -> Result<(), BusinessError> {
    match value {
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                if forbidden_key(key) {
                    return Err(forbidden_content());
                }
                scan_value(item)?;
            }
            Ok(())
        }
        serde_json::Value::Array(items) => {
            for item in items {
                scan_value(item)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn scan_template(template: &WorkspaceTemplate) -> Result<(), BusinessError> {
    let value = serde_json::to_value(template).map_err(|_| {
        invalid("Provide a portable workspace template with allowlisted layout only.")
    })?;
    scan_value(&value)
}

fn validate_components(node: &DocumentNode) -> Result<(), BusinessError> {
    if !supported_widget(&node.component) && node.component != "section" && node.component != "text"
    {
        return Err(invalid(
            "Provide only approved workspace components in a portable workspace template.",
        ));
    }
    for child in &node.children {
        validate_components(child)?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplatePage {
    pub id: String,
    pub title: String,
    pub route: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<DocumentNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceTemplate {
    pub format_version: i64,
    pub registry_version: i64,
    pub title: String,
    pub pages: Vec<TemplatePage>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemplateBinding {
    pub document_id: String,
    pub page_ids: BTreeMap<String, String>,
    pub node_ids: BTreeMap<String, String>,
    pub field_names: BTreeMap<String, String>,
}

impl WorkspaceTemplate {
    pub fn parse(value: &serde_json::Value) -> Result<Self, BusinessError> {
        if !bounded_workspace_value(value) {
            return Err(invalid(
                "Provide a bounded portable workspace template without executable content or unknown fields.",
            ));
        }
        scan_value(value)?;
        serde_json::from_value(value.clone()).map_err(|_| {
            invalid("Provide a portable workspace template with allowlisted layout only.")
        })
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.format_version != TEMPLATE_FORMAT_VERSION
            || self.registry_version != WIDGET_REGISTRY_VERSION
        {
            return Err(unsupported());
        }
        if !bounded(&self.title, MAX_TITLE_LEN) {
            return Err(invalid(
                "Provide a bounded plain-text title for a portable workspace template.",
            ));
        }
        if self.pages.is_empty() || self.pages.len() > MAX_PAGES {
            return Err(invalid(
                "Provide between 1 and 20 pages in a portable workspace template.",
            ));
        }
        for page in &self.pages {
            if !bounded(&page.id, MAX_ID_LEN)
                || !bounded(&page.title, MAX_TITLE_LEN)
                || !bounded(&page.route, MAX_ROUTE_LEN)
            {
                return Err(invalid(
                    "Provide bounded identifiers, titles, and routes for every portable workspace template page.",
                ));
            }
            if page.children.is_empty() {
                return Err(invalid(
                    "Provide at least one layout node for every portable workspace template page.",
                ));
            }
            for child in &page.children {
                validate_components(child)?;
            }
        }
        Ok(())
    }
}

fn map_field(field: &str, binding: &TemplateBinding, used_fields: &mut BTreeSet<String>) -> String {
    match binding.field_names.get(field) {
        Some(target) => {
            used_fields.insert(field.to_owned());
            target.clone()
        }
        None => field.to_owned(),
    }
}

fn map_node(
    node: &DocumentNode,
    binding: &TemplateBinding,
    used_nodes: &mut BTreeSet<String>,
    used_fields: &mut BTreeSet<String>,
) -> Result<DocumentNode, BusinessError> {
    let id = binding.node_ids.get(&node.id).ok_or_else(unmapped_id)?;
    used_nodes.insert(node.id.clone());
    let field = node
        .field
        .as_ref()
        .map(|name| map_field(name, binding, used_fields));
    let mut props = node.props.clone();
    if let Some(NodePropValue::Text(text)) = props.get_mut("field") {
        *text = map_field(text, binding, used_fields);
    }
    let mut children = Vec::with_capacity(node.children.len());
    for child in &node.children {
        children.push(map_node(child, binding, used_nodes, used_fields)?);
    }
    Ok(DocumentNode {
        id: id.clone(),
        component: node.component.clone(),
        field,
        label: node.label.clone(),
        text: node.text.clone(),
        props,
        children,
    })
}

pub fn export_template(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<WorkspaceTemplate, BusinessError> {
    document.validate(menu, approved)?;
    let template = WorkspaceTemplate {
        format_version: TEMPLATE_FORMAT_VERSION,
        registry_version: WIDGET_REGISTRY_VERSION,
        title: document.title.clone(),
        pages: document
            .pages
            .iter()
            .map(|page: &PageDocument| TemplatePage {
                id: page.id.clone(),
                title: page.title.clone(),
                route: page.route.clone(),
                children: page.children.clone(),
            })
            .collect(),
    };
    template.validate()?;
    scan_template(&template)?;
    Ok(template)
}

pub fn import_template(
    template: &WorkspaceTemplate,
    binding: &TemplateBinding,
    menu: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<WorkspaceDocument, BusinessError> {
    template.validate()?;
    scan_template(template)?;
    let mut used_pages: BTreeSet<String> = BTreeSet::new();
    let mut used_nodes: BTreeSet<String> = BTreeSet::new();
    let mut used_fields: BTreeSet<String> = BTreeSet::new();
    let mut pages = Vec::with_capacity(template.pages.len());
    for page in &template.pages {
        let id = binding.page_ids.get(&page.id).ok_or_else(unmapped_id)?;
        used_pages.insert(page.id.clone());
        let mut children = Vec::with_capacity(page.children.len());
        for child in &page.children {
            children.push(map_node(child, binding, &mut used_nodes, &mut used_fields)?);
        }
        pages.push(PageDocument {
            id: id.clone(),
            title: page.title.clone(),
            route: page.route.clone(),
            children,
        });
    }
    if binding.page_ids.keys().any(|key| !used_pages.contains(key))
        || binding.node_ids.keys().any(|key| !used_nodes.contains(key))
        || binding
            .field_names
            .keys()
            .any(|key| !used_fields.contains(key))
    {
        return Err(unused_mapping());
    }
    let document = WorkspaceDocument {
        id: binding.document_id.clone(),
        company_id: menu.company_id.clone(),
        title: template.title.clone(),
        version: 1,
        state: MenuDefinitionState::Draft,
        menu_id: menu.id.clone(),
        pages,
    };
    document.validate(menu, approved)?;
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::supplementary_menu::{
        MenuDefinitionState as State, MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use serde_json::json;

    fn field(name: &str, kind: MenuFieldKind, extension: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        }
    }

    fn menu(id: &str, company: &str, collection: &str, fields: Vec<MenuField>) -> MenuDefinition {
        MenuDefinition {
            id: id.to_owned(),
            company_id: company.to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: State::Published,
            storage: MenuStorageBinding {
                collection: collection.to_owned(),
            },
            fields,
        }
    }

    fn source_menu() -> MenuDefinition {
        menu(
            "menu-shift-record",
            "company-a",
            "ext_shift_records",
            vec![
                field("note", MenuFieldKind::Text, "shift.note"),
                field("hours", MenuFieldKind::Number, "shift.hours"),
            ],
        )
    }

    fn target_menu() -> MenuDefinition {
        menu(
            "menu-field-record",
            "company-b",
            "ext_field_records",
            vec![
                field("memo", MenuFieldKind::Text, "field.memo"),
                field("span", MenuFieldKind::Number, "field.span"),
            ],
        )
    }

    fn source_approved() -> ApprovedFields {
        ApprovedFields::new(["shift.note".to_owned(), "shift.hours".to_owned()].into_iter())
    }

    fn target_approved() -> ApprovedFields {
        ApprovedFields::new(["field.memo".to_owned(), "field.span".to_owned()].into_iter())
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

    fn source_document() -> WorkspaceDocument {
        let mut leaf = node("node-note", "menu_field_value");
        leaf.field = Some("note".to_owned());
        leaf.label = Some("Note".to_owned());
        leaf.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        leaf.props
            .insert("label".to_owned(), NodePropValue::Text("Note".to_owned()));
        let mut section = node("node-main", "section");
        section.label = Some("Main".to_owned());
        section.children = vec![leaf];
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company-a".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 3,
            state: State::Published,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![section],
            }],
        }
    }

    fn identity_binding() -> TemplateBinding {
        TemplateBinding {
            document_id: "workspace-shift".to_owned(),
            page_ids: BTreeMap::from([("page-main".to_owned(), "page-main".to_owned())]),
            node_ids: BTreeMap::from([
                ("node-main".to_owned(), "node-main".to_owned()),
                ("node-note".to_owned(), "node-note".to_owned()),
            ]),
            field_names: BTreeMap::new(),
        }
    }

    fn rebinding() -> TemplateBinding {
        TemplateBinding {
            document_id: "workspace-copy".to_owned(),
            page_ids: BTreeMap::from([("page-main".to_owned(), "page-copy".to_owned())]),
            node_ids: BTreeMap::from([
                ("node-main".to_owned(), "node-copy-main".to_owned()),
                ("node-note".to_owned(), "node-copy-note".to_owned()),
            ]),
            field_names: BTreeMap::from([("note".to_owned(), "memo".to_owned())]),
        }
    }

    fn template_value() -> serde_json::Value {
        json!({
            "formatVersion": 1,
            "registryVersion": 1,
            "title": "Shift workspace",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift-record",
                "children": [{
                    "id": "node-main",
                    "component": "section",
                    "label": "Main",
                    "children": [{
                        "id": "node-note",
                        "component": "menu_field_value",
                        "field": "note",
                        "label": "Note",
                        "props": {"show_empty": false, "label": "Note"}
                    }]
                }]
            }]
        })
    }

    #[test]
    fn roundtrip_rebinds_identity_and_always_imports_as_draft() {
        let source = source_document();
        let template = export_template(&source, &source_menu(), &source_approved()).unwrap();
        let encoded = serde_json::to_string(&template).unwrap();
        for carried in [
            "company-a",
            "menu-shift-record",
            "companyId",
            "menuId",
            "\"state\"",
        ] {
            assert!(!encoded.contains(carried), "{carried}");
        }
        let mut draft_source = source.clone();
        draft_source.version = 1;
        draft_source.state = State::Draft;
        let same = import_template(
            &template,
            &identity_binding(),
            &source_menu(),
            &source_approved(),
        )
        .unwrap();
        assert_eq!(same, draft_source);
        let rebound =
            import_template(&template, &rebinding(), &target_menu(), &target_approved()).unwrap();
        assert_eq!(rebound.id, "workspace-copy");
        assert_eq!(rebound.company_id, "company-b");
        assert_eq!(rebound.menu_id, "menu-field-record");
        assert_eq!(rebound.state, State::Draft);
        assert_eq!(rebound.version, 1);
        assert_eq!(rebound.title, "Shift workspace");
        assert_eq!(rebound.pages[0].id, "page-copy");
        assert_eq!(rebound.pages[0].route, "ext/shift-record");
        let section = &rebound.pages[0].children[0];
        assert_eq!(section.id, "node-copy-main");
        let leaf = &section.children[0];
        assert_eq!(leaf.id, "node-copy-note");
        assert_eq!(leaf.field.as_deref(), Some("memo"));
        assert_eq!(
            leaf.props.get("label"),
            Some(&NodePropValue::Text("Note".to_owned()))
        );
        rebound
            .validate(&target_menu(), &target_approved())
            .unwrap();
        let parsed = WorkspaceTemplate::parse(&serde_json::to_value(&template).unwrap()).unwrap();
        assert_eq!(parsed, template);
    }

    #[test]
    fn rejects_unsupported_format_and_registry_versions() {
        for (format_version, registry_version) in [(2, 1), (1, 99), (0, 0)] {
            let mut template =
                export_template(&source_document(), &source_menu(), &source_approved()).unwrap();
            template.format_version = format_version;
            template.registry_version = registry_version;
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_UNSUPPORTED"
            );
        }
    }

    #[test]
    fn parse_rejects_identity_activation_secret_and_action_content() {
        let mut with_company = template_value();
        with_company["companyId"] = json!("company-a");
        assert_eq!(
            WorkspaceTemplate::parse(&with_company).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut with_state = template_value();
        with_state["pages"][0]["state"] = json!("published");
        assert_eq!(
            WorkspaceTemplate::parse(&with_state).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut with_secret = template_value();
        with_secret["pages"][0]["children"][0]["props"] = json!({"api_key": "sk-live-123"});
        assert_eq!(
            WorkspaceTemplate::parse(&with_secret).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut with_action = template_value();
        with_action["action"] = json!({"command": "publish"});
        assert_eq!(
            WorkspaceTemplate::parse(&with_action).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );

        let mut nested = json!({"id": "node-0", "component": "text"});
        for depth in 1..=200 {
            nested = json!({"id": format!("node-{depth}"), "component": "section", "children": [nested]});
        }
        let mut deep = template_value();
        deep["pages"][0]["children"] = json!([nested]);
        assert_eq!(
            WorkspaceTemplate::parse(&deep).unwrap_err().code,
            "WORKSPACE_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn parse_rejects_secret_and_identity_key_variants() {
        for key in [
            "company_id",
            "menu_id",
            "session_id",
            "api-key",
            "privateKey",
            "accessKey",
            "passwd",
            "passphrase",
            "pwd",
            "bearer",
            "clientSecret",
            "authToken",
        ] {
            let mut value = template_value();
            let mut props = serde_json::Map::new();
            props.insert(key.to_owned(), json!("x"));
            value["pages"][0]["children"][0]["props"] = serde_json::Value::Object(props);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
        }
    }

    #[test]
    fn validate_and_import_reject_unknown_components() {
        for component in [
            "evil_widget",
            "custom_container",
            "Section",
            "SECTION",
            "",
            "menu_html",
            "div",
        ] {
            let mut value = template_value();
            value["pages"][0]["children"][0]["children"][0]["component"] = json!(component);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_INVALID",
                "{component}"
            );
            assert!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .is_err(),
                "{component}"
            );
        }
        for component in [
            "section",
            "text",
            "menu_field_value",
            "menu_field_list",
            "menu_link",
            "menu_status",
        ] {
            let mut value = template_value();
            value["pages"][0]["children"][0]["children"][0]["component"] = json!(component);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            template.validate().unwrap();
        }
    }

    #[test]
    fn import_requires_explicit_complete_rebinding() {
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut missing_node = identity_binding();
        missing_node.node_ids.remove("node-note");
        assert_eq!(
            import_template(&template, &missing_node, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_UNMAPPED_ID"
        );
        let mut missing_page = identity_binding();
        missing_page.page_ids.clear();
        assert_eq!(
            import_template(&template, &missing_page, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_UNMAPPED_ID"
        );
        let mut unused = identity_binding();
        unused
            .node_ids
            .insert("node-ghost".to_owned(), "node-ghost-copy".to_owned());
        assert_eq!(
            import_template(&template, &unused, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_UNUSED_MAPPING"
        );
        let mut colliding = identity_binding();
        colliding
            .node_ids
            .insert("node-note".to_owned(), "node-main".to_owned());
        assert!(
            import_template(&template, &colliding, &source_menu(), &source_approved()).is_err()
        );
        let mut unknown_field = rebinding();
        unknown_field
            .field_names
            .insert("note".to_owned(), "ghost".to_owned());
        assert_eq!(
            import_template(
                &template,
                &unknown_field,
                &target_menu(),
                &target_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_DOCUMENT_UNKNOWN_FIELD"
        );
    }

    #[test]
    fn import_rejects_executable_and_unapproved_layout() {
        for component in ["script", "html", "iframe", "menu_html"] {
            let mut value = template_value();
            value["pages"][0]["children"][0]["component"] = json!(component);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            assert!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .is_err(),
                "{component}"
            );
        }
        let mut value = template_value();
        value["pages"][0]["children"][0]["children"][0]["text"] =
            json!("<img src=x onerror=alert(1)>");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut value = template_value();
        value["pages"][0]["children"][0]["children"][0]["props"]["default"] = json!("row-value");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_DOCUMENT_UNKNOWN_PROPERTY"
        );
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["component"] = json!("menu_link");
        leaf.as_object_mut().unwrap().remove("field");
        leaf.as_object_mut().unwrap().remove("label");
        leaf["props"] = json!({"label": "Open", "url": "javascript:alert(1)"});
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH"
        );
        let mut value = template_value();
        value["pages"][0]["route"] = json!("core/shift-record");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
    }

    #[test]
    fn export_requires_a_valid_document() {
        let mut document = source_document();
        document.pages[0].children[0].component = "script".to_owned();
        assert_eq!(
            export_template(&document, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = source_document();
        document.company_id = "company-b".to_owned();
        assert!(export_template(&document, &source_menu(), &source_approved()).is_err());
    }

    #[test]
    fn import_rejects_sensitive_props_and_bad_binding_targets() {
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        for key in ["api_key", "clientSecret", "company_id"] {
            {
                let leaf = &mut template.pages[0].children[0].children[0];
                leaf.props
                    .insert(key.to_owned(), NodePropValue::Text("x".to_owned()));
            }
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
            template.pages[0].children[0].children[0].props.remove(key);
        }
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let leaf = &mut template.pages[0].children[0].children[0];
        leaf.field = None;
        leaf.props
            .insert("field".to_owned(), NodePropValue::Text("note".to_owned()));
        let mut binding = rebinding();
        binding
            .field_names
            .insert("note".to_owned(), "ghost".to_owned());
        assert_eq!(
            import_template(&template, &binding, &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_UNKNOWN_FIELD"
        );
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut binding = identity_binding();
        binding
            .page_ids
            .insert("page-main".to_owned(), String::new());
        assert!(import_template(&template, &binding, &source_menu(), &source_approved()).is_err());
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut second = template.pages[0].clone();
        second.id = "page-second".to_owned();
        second.route = "ext/second".to_owned();
        second.children[0].id = "node-second".to_owned();
        second.children[0].children[0].id = "node-second-note".to_owned();
        template.pages.push(second);
        let mut binding = identity_binding();
        binding
            .page_ids
            .insert("page-main".to_owned(), "page-copy".to_owned());
        binding
            .page_ids
            .insert("page-second".to_owned(), "page-copy".to_owned());
        binding
            .node_ids
            .insert("node-second".to_owned(), "node-second".to_owned());
        binding
            .node_ids
            .insert("node-second-note".to_owned(), "node-second-note".to_owned());
        assert!(import_template(&template, &binding, &source_menu(), &source_approved()).is_err());
    }
}
