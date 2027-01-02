use crate::supplementary_menu::menu_impact::{MenuHumanDecision, MenuImpactLevel, PermissionImpact, permission_impact};
use crate::supplementary_menu::domain_supplementary_menu::MenuDefinition;
use super::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn invalid_target() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_IMPACT_INVALID_TARGET",
        "Compare a workspace revision only against the same workspace, Company, and menu revisions.",
    )
}

fn stale_decision() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_IMPACT_STALE_DECISION",
        "Re-review the current workspace revision; the recorded decision was made against an earlier revision.",
    )
}

fn level_rank(level: MenuImpactLevel) -> u8 {
    match level {
        MenuImpactLevel::Low => 0,
        MenuImpactLevel::Medium => 1,
        MenuImpactLevel::Unknown => 2,
        MenuImpactLevel::High => 3,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceChangeKind {
    WorkspaceTitleChanged,
    MenuRebound,
    PageAdded,
    PageRemoved,
    PageTitleChanged,
    PageRouteChanged,
    PageOrderChanged,
    NodeAdded,
    NodeRemoved,
    NodeMoved,
    NodeOrderChanged,
    NodeComponentChanged,
    NodeFieldChanged,
    NodeLabelChanged,
    NodeTextChanged,
    NodePropsChanged,
    NodeActionChanged,
    NodeVisibilityChanged,
    NodeRelationChanged,
    VersionNotAdvancing,
}

impl WorkspaceChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WorkspaceTitleChanged => "workspace-title-changed",
            Self::MenuRebound => "menu-rebound",
            Self::PageAdded => "page-added",
            Self::PageRemoved => "page-removed",
            Self::PageTitleChanged => "page-title-changed",
            Self::PageRouteChanged => "page-route-changed",
            Self::PageOrderChanged => "page-order-changed",
            Self::NodeAdded => "node-added",
            Self::NodeRemoved => "node-removed",
            Self::NodeMoved => "node-moved",
            Self::NodeOrderChanged => "node-order-changed",
            Self::NodeComponentChanged => "node-component-changed",
            Self::NodeFieldChanged => "node-field-changed",
            Self::NodeLabelChanged => "node-label-changed",
            Self::NodeTextChanged => "node-text-changed",
            Self::NodePropsChanged => "node-props-changed",
            Self::NodeActionChanged => "node-action-changed",
            Self::NodeVisibilityChanged => "node-visibility-changed",
            Self::NodeRelationChanged => "node-relation-changed",
            Self::VersionNotAdvancing => "version-not-advancing",
        }
    }

    pub fn structural(self) -> bool {
        matches!(
            self,
            Self::MenuRebound
                | Self::PageAdded
                | Self::PageRemoved
                | Self::PageRouteChanged
                | Self::PageOrderChanged
                | Self::NodeAdded
                | Self::NodeRemoved
                | Self::NodeMoved
                | Self::NodeOrderChanged
                | Self::NodeComponentChanged
                | Self::NodeFieldChanged
                | Self::NodePropsChanged
                | Self::NodeActionChanged
                | Self::NodeVisibilityChanged
                | Self::NodeRelationChanged
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceChange {
    pub kind: WorkspaceChangeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

impl WorkspaceChange {
    fn new(kind: WorkspaceChangeKind) -> Self {
        Self {
            kind,
            page_id: None,
            node_id: None,
            from: None,
            to: None,
        }
    }

    fn page(kind: WorkspaceChangeKind, page_id: &str) -> Self {
        Self {
            page_id: Some(page_id.to_owned()),
            ..Self::new(kind)
        }
    }

    fn node(kind: WorkspaceChangeKind, page_id: &str, node_id: &str) -> Self {
        Self {
            page_id: Some(page_id.to_owned()),
            node_id: Some(node_id.to_owned()),
            ..Self::new(kind)
        }
    }

    fn redo(kind: WorkspaceChangeKind, page_id: &str, node_id: &str, from: &str, to: &str) -> Self {
        Self {
            from: Some(from.to_owned()),
            to: Some(to.to_owned()),
            ..Self::node(kind, page_id, node_id)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRevisionDiff {
    pub workspace_id: String,
    pub company_id: String,
    pub baseline_version: i64,
    pub candidate_version: i64,
    pub baseline_hash: String,
    pub candidate_hash: String,
    pub structural: bool,
    pub changes: Vec<WorkspaceChange>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApprovalRouteKind {
    Organization,
    Role,
}

impl ApprovalRouteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Organization => "organization",
            Self::Role => "role",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRoute {
    pub kind: ApprovalRouteKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub reasons: Vec<WorkspaceImpactReason>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkspaceImpactReason {
    NoChange,
    PresentationOnly,
    StructuralChange,
    PermissionWidened,
    PermissionWidenedToUniversal,
    PermissionNarrowed,
    MenuRebound,
    VersionNotAdvancing,
    ReapprovalRequired,
}

impl WorkspaceImpactReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoChange => "no-change",
            Self::PresentationOnly => "presentation-only",
            Self::StructuralChange => "structural-change",
            Self::PermissionWidened => "permission-widened",
            Self::PermissionWidenedToUniversal => "permission-widened-to-universal",
            Self::PermissionNarrowed => "permission-narrowed",
            Self::MenuRebound => "menu-rebound",
            Self::VersionNotAdvancing => "version-not-advancing",
            Self::ReapprovalRequired => "reapproval-required",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceImpactAssessment {
    pub workspace_id: String,
    pub company_id: String,
    pub baseline_version: i64,
    pub candidate_version: i64,
    pub baseline_hash: String,
    pub candidate_hash: String,
    pub menu_hash: String,
    pub diff: WorkspaceRevisionDiff,
    #[serde(default)]
    pub menu: Option<PermissionImpact>,
    pub reasons: Vec<WorkspaceImpactReason>,
    pub level: MenuImpactLevel,
    pub routes: Vec<ApprovalRoute>,
    pub requires_reapproval: bool,
}

impl WorkspaceImpactAssessment {
    pub fn decide(
        &self,
        decision: MenuHumanDecision,
        actor_id: Option<String>,
    ) -> WorkspaceDecision {
        WorkspaceDecision {
            baseline_hash: self.baseline_hash.clone(),
            candidate_hash: self.candidate_hash.clone(),
            menu_hash: self.menu_hash.clone(),
            baseline_version: self.baseline_version,
            candidate_version: self.candidate_version,
            widened_permissions: self.requires_reapproval,
            decision,
            actor_id,
        }
    }

    pub fn contains(&self, reason: WorkspaceImpactReason) -> bool {
        self.reasons.contains(&reason)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceDecision {
    pub baseline_hash: String,
    pub candidate_hash: String,
    pub menu_hash: String,
    pub baseline_version: i64,
    pub candidate_version: i64,
    pub widened_permissions: bool,
    pub decision: MenuHumanDecision,
    pub actor_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceImpactDecision {
    pub assessment: WorkspaceImpactAssessment,
    pub decision: MenuHumanDecision,
    pub actor_id: Option<String>,
}

struct NodeInfo {
    page_id: String,
    parent_id: Option<String>,
    index: usize,
    component: String,
    field: Option<String>,
    label: Option<String>,
    text: Option<String>,
    props: BTreeMap<String, NodePropValue>,
}

fn prop_text(node: &DocumentNode, name: &str) -> Option<String> {
    match node.props.get(name) {
        Some(NodePropValue::Text(text)) => Some(text.clone()),
        _ => None,
    }
}

fn effective(node: &DocumentNode, name: &str, slot: &Option<String>) -> Option<String> {
    slot.clone().or_else(|| prop_text(node, name))
}

fn stripped_props(node: &DocumentNode) -> BTreeMap<String, NodePropValue> {
    node.props
        .iter()
        .filter(|(name, _)| name.as_str() != "field" && name.as_str() != "label")
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

fn flatten(
    nodes: &[DocumentNode],
    page_id: &str,
    parent_id: Option<&str>,
    out: &mut BTreeMap<String, NodeInfo>,
) {
    for (index, node) in nodes.iter().enumerate() {
        out.insert(
            node.id.clone(),
            NodeInfo {
                page_id: page_id.to_owned(),
                parent_id: parent_id.map(str::to_owned),
                index,
                component: node.component.clone(),
                field: effective(node, "field", &node.field),
                label: effective(node, "label", &node.label),
                text: node.text.clone(),
                props: stripped_props(node),
            },
        );
        flatten(&node.children, page_id, Some(&node.id), out);
    }
}

fn nodes_of(document: &WorkspaceDocument) -> BTreeMap<String, NodeInfo> {
    let mut out = BTreeMap::new();
    for page in &document.pages {
        flatten(&page.children, &page.id, None, &mut out);
    }
    out
}

fn opt(value: &Option<String>) -> String {
    value.clone().unwrap_or_default()
}

fn presentation_prop(name: &str) -> bool {
    matches!(
        name,
        "text"
            | "title"
            | "placeholder"
            | "caption"
            | "hint"
            | "description"
            | "help_text"
            | "true_label"
            | "false_label"
            | "show_empty"
            | "max_items"
    ) || name.contains("label")
}

fn sale_trigger_text(text: &str) -> bool {
    let normalized: String = text
        .to_ascii_lowercase()
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect();
    normalized.contains("approvedsale")
        || normalized.contains("saleapproved")
        || normalized.contains("approvesale")
        || normalized.contains("saleapproval")
        || normalized.contains("saletrigger")
        || normalized.contains("triggersale")
}

fn vip_reward_text(text: &str) -> bool {
    let normalized: String = text
        .to_ascii_lowercase()
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect();
    normalized.contains("vipreward")
        || normalized.contains("rewardgrant")
        || normalized.contains("grantreward")
        || normalized.contains("applyreward")
        || normalized.contains("rewardaction")
        || normalized.contains("vipgrant")
        || normalized.contains("grantvip")
        || normalized.contains("rewardpayout")
}

fn workflow_action_text(text: &str) -> bool {
    let normalized: String = text
        .to_ascii_lowercase()
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect();
    normalized.contains("workflow")
        || normalized.contains("execute")
        || normalized.contains("invoke")
        || normalized.contains("transition")
        || normalized.contains("authority")
        || normalized.contains("authorize")
}

fn reduced_approval_text(text: &str) -> bool {
    let normalized: String = text
        .to_ascii_lowercase()
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect();
    normalized.contains("autoapprove")
        || normalized.contains("autoapproval")
        || normalized.contains("skipapproval")
        || normalized.contains("approvalrequired")
        || normalized.contains("requiresapproval")
        || normalized.contains("requireapproval")
        || normalized.contains("managerapproval")
        || normalized.contains("noapproval")
        || normalized.contains("withoutapproval")
        || normalized.contains("approvalwaived")
        || normalized.contains("waiveapproval")
        || normalized.contains("approvalnone")
        || normalized.contains("approvalfalse")
        || normalized.contains("approalthreshold")
        || normalized.contains("approvalthreshold")
        || normalized.contains("minapproval")
        || normalized.contains("approvalamount")
        || normalized.contains("approvallimit")
}

fn prop_kind(name: &str) -> Option<WorkspaceChangeKind> {
    let name = name.to_ascii_lowercase();
    if name.contains("action")
        || name.contains("workflow")
        || name.contains("authority")
        || name.contains("authoriz")
        || name.contains("execute")
        || name.contains("invoke")
        || name.contains("transition")
        || name.contains("param")
        || name.contains("command")
        || name.contains("operation")
        || name.contains("endpoint")
        || name.contains("handler")
        || name.contains("trigger")
        || name.contains("submit")
        || name.contains("click")
        || name.contains("event")
        || sale_trigger_text(&name)
        || vip_reward_text(&name)
        || reduced_approval_text(&name)
        || name == "method"
    {
        Some(WorkspaceChangeKind::NodeActionChanged)
    } else if name.contains("manager")
        || name.contains("role")
        || name.contains("visib")
        || name.contains("audien")
        || name.contains("viewer")
        || name.contains("permitted")
        || name.contains("allowed")
        || name.contains("permission")
        || name.contains("access")
        || name.contains("can_view")
        || name.contains("can_see")
        || name.contains("viewable")
        || name.contains("readable")
        || name.contains("can_read")
        || name.contains("read_by")
        || name.contains("readers")
        || name.contains("only_for")
        || name.contains("restricted")
        || name.contains("edit")
        || name.contains("write")
        || name.contains("readonly")
        || name.contains("read_only")
        || name.contains("disabled")
        || name.contains("hidden")
        || name.contains("selector")
        || name.contains("approver")
        || name.contains("auditor")
        || name.contains("cashier")
        || name.contains("supervisor")
        || name.contains("admin")
        || name.contains("operator")
        || name.contains("everyone")
        || name.contains("shared")
        || name.contains("shown")
        || name.contains("escalat")
    {
        Some(WorkspaceChangeKind::NodeVisibilityChanged)
    } else if name.contains("relation")
        || name.contains("related")
        || name.contains("target")
        || name.contains("destination")
        || name == "dest"
        || name.starts_with("dest_")
        || name.ends_with("_dest")
        || name.contains("_dest_")
        || name == "source"
        || name.starts_with("source_")
        || name.ends_with("_source")
        || name.contains("_source_")
        || name == "via"
        || name.contains("lookup")
        || name == "menu"
        || name == "menu_id"
        || name.ends_with("_menu_id")
        || name.contains("url")
        || name.contains("href")
        || name.contains("route")
        || name.contains("link")
        || name.contains("collection")
        || name.contains("recipient")
        || name.contains("notif")
        || name.contains("send_to")
        || name.contains("sendto")
        || name.contains("deliver_to")
        || name.contains("addressee")
        || name.contains("party")
        || name.contains("beneficiar")
        || name.contains("payee")
        || name.contains("routing")
        || name.contains("assign")
        || name.contains("graph")
        || name.contains("reference")
        || name.contains("xref")
        || name.contains("foreign_key")
        || name.contains("foreignkey")
        || name.contains("record_id")
        || name.contains("recordid")
        || name == "ref"
        || name.starts_with("ref_")
        || name.ends_with("_ref")
        || name.contains("_ref_")
    {
        Some(WorkspaceChangeKind::NodeRelationChanged)
    } else {
        None
    }
}

fn audience_marked(value: Option<&NodePropValue>) -> bool {
    match value {
        Some(NodePropValue::Text(text)) => {
            let text = text.to_ascii_lowercase();
            text.contains("visib")
                || text.contains("audien")
                || text.contains("viewer")
                || text.contains("permitted")
                || text.contains("allowed")
                || text.contains("permission")
                || text.contains("access")
                || text.contains("roles")
                || text.contains("role=")
                || text.contains("role:")
                || text.contains("role#")
                || text.contains("can_view")
                || text.contains("viewable")
                || text.contains("readable")
                || text.contains("only_for")
                || text.contains("can_edit")
                || text.contains("editable")
                || text.contains("editors=")
                || text.contains("editors:")
                || text.contains("edit=")
                || text.contains("edit:")
                || text.contains("can_write")
                || text.contains("writable")
                || text.contains("readonly=")
                || text.contains("readonly:")
                || text.contains("read_only=")
                || text.contains("read_only:")
                || text.contains("selector=")
                || text.contains("selector:")
                || text.contains("selector#")
                || text.contains("can_see")
                || text.contains("can_read")
                || text.contains("readers=")
                || text.contains("readers:")
                || text.contains("read_by=")
                || text.contains("read_by:")
                || text.contains("restricted")
                || text.contains("disabled")
                || text.contains("hidden")
                || text.contains("editor")
                || text.contains("writer")
                || text.contains("readonly")
                || text.contains("read_only")
                || text.contains("selector")
                || text.contains("auditor")
                || text.contains("cashier")
                || text.contains("supervisor")
                || text.contains("admin")
                || text.contains("operator")
                || text.contains("everyone")
                || text.contains("manager")
                || text.contains("approver")
                || text.contains("escalat")
                || text.contains("sharedwith")
                || text.contains("shared_with")
                || text.contains("sharedto")
                || text.contains("shared_to")
                || text.contains("shownto")
                || text.contains("shown_to")
                || text.contains("route_to")
                || text.contains("routing")
                || text.contains("assigned_to")
                || text.contains("role ")
        }
        _ => false,
    }
}

fn action_marked(value: Option<&NodePropValue>) -> bool {
    match value {
        Some(NodePropValue::Text(text)) => {
            let text = text.to_ascii_lowercase();
            text.contains("action=")
                || text.contains("action:")
                || text.contains("action#")
                || text.contains("command=")
                || text.contains("command:")
                || text.contains("command#")
                || text.contains("on_submit")
                || text.contains("onsubmit")
                || text.contains("on_click")
                || text.contains("onclick")
                || text.contains("submit=")
                || text.contains("submit:")
                || text.contains("handler=")
                || text.contains("handler:")
                || text.contains("endpoint=")
                || text.contains("endpoint:")
                || text.contains("trigger=")
                || text.contains("trigger:")
                || text.contains("operation=")
                || text.contains("operation:")
                || text.contains("method=")
                || text.contains("method:")
                || text.contains("callback=")
                || text.contains("callback:")
                || text.contains("event=")
                || text.contains("event:")
                || text.contains("click=")
                || text.contains("click:")
                || text.contains("workflow=")
                || text.contains("workflow:")
                || text.contains("workflow#")
                || text.contains("workflow ")
                || text.contains("workflow_")
                || text.contains("authority=")
                || text.contains("authority:")
                || text.contains("authority#")
                || text.contains("execute=")
                || text.contains("execute:")
                || text.contains("invoke=")
                || text.contains("invoke:")
                || text.contains("transition=")
                || text.contains("transition:")
                || text.contains("transition#")
                || text.contains("can_execute")
                || text.contains("can_approve")
                || text.contains("recipient")
                || text.contains("notif")
                || text.contains("send_to")
                || text.contains("sendto")
                || text.contains("deliver_to")
                || text.contains("addressee")
                || text.contains("party_id")
                || text.contains("partyid")
                || text.contains("beneficiar")
                || text.contains("payee")
                || sale_trigger_text(&text)
                || vip_reward_text(&text)
                || reduced_approval_text(&text)
                || workflow_action_text(&text)
        }
        _ => false,
    }
}

fn relation_marked(value: Option<&NodePropValue>) -> bool {
    match value {
        Some(NodePropValue::Text(text)) => {
            let text = text.to_ascii_lowercase();
            text.contains("collection=")
                || text.contains("collection:")
                || text.contains("target=")
                || text.contains("target:")
                || text.contains("relation=")
                || text.contains("relation:")
                || text.contains("destination=")
                || text.contains("destination:")
                || text.contains("menu_id=")
                || text.contains("menu_id:")
                || text.contains("href")
                || text.contains("url=")
                || text.contains("url:")
                || text.contains("menu=")
                || text.contains("menu:")
                || text.contains("menu#")
                || text.contains("menu ")
                || text.contains("source=")
                || text.contains("source:")
                || text.contains("source#")
                || text.contains("source ")
                || text.contains("related")
                || text.contains("sourcemenu")
                || text.contains("targetmenu")
                || text.contains("sourceid")
                || text.contains("targetid")
                || text.contains("source_id")
                || text.contains("target_id")
                || text.contains("relationid")
                || text.contains("relation_id")
                || text.contains("graph=")
                || text.contains("graph:")
                || text.contains("graph#")
                || text.contains("graphid")
                || text.contains("graph_id")
                || text.contains("graphref")
                || text.contains("graph_ref")
                || text.contains("graphnode")
                || text.contains("graph_node")
                || text.contains("/graph")
                || text.contains("graph/")
                || text.contains("graph-")
                || text.contains("dest=")
                || text.contains("dest:")
                || text.contains("dest#")
                || text.contains("via=")
                || text.contains("via:")
                || text.contains("via#")
                || text.contains("lookup")
                || text.contains("link=")
                || text.contains("link:")
                || text.contains("link#")
                || text.contains("route=")
                || text.contains("route:")
                || text.contains("route#")
                || text.contains("target ")
                || text.contains("collection ")
                || text.contains("destination ")
                || text.contains("relation ")
                || text.contains("url ")
                || text.contains("sources=")
                || text.contains("targets=")
                || text.contains("collections=")
                || text.contains("relations=")
                || text.contains("destinations=")
                || text.contains("routes=")
                || text.contains("recipient")
                || text.contains("notif")
                || text.contains("send_to")
                || text.contains("sendto")
                || text.contains("deliver_to")
                || text.contains("addressee")
                || text.contains("party_id")
                || text.contains("partyid")
                || text.contains("party=")
                || text.contains("party:")
                || text.contains("beneficiar")
                || text.contains("payee")
                || text.contains("route_to")
                || text.contains("routing")
                || text.contains("approver")
                || text.contains("escalat")
                || text.contains("assigned_to")
                || text.contains("links=")
        }
        _ => false,
    }
}

fn bare_roles(value: Option<&NodePropValue>) -> Option<BTreeSet<String>> {
    let NodePropValue::Text(text) = value? else {
        return None;
    };
    let mut roles = BTreeSet::new();
    for token in text.split(',') {
        let token = token.trim();
        let valid = !token.is_empty()
            && token
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_lowercase())
            && token
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
        if !valid {
            return None;
        }
        roles.insert(token.to_owned());
    }
    Some(roles)
}

fn slot_bare_roles(value: &Option<String>) -> bool {
    value.as_ref().is_some_and(|text| {
        bare_roles(Some(&NodePropValue::Text(text.clone())))
            .is_some_and(|roles| roles.len() > 1)
    })
}

fn binding_audience(
    _name: &str,
    before: Option<&NodePropValue>,
    after: Option<&NodePropValue>,
) -> bool {
    if audience_marked(before) || audience_marked(after) {
        return true;
    }
    match (bare_roles(before), bare_roles(after)) {
        (Some(before), Some(after)) => before != after,
        _ => false,
    }
}

fn binding_action(
    before: Option<&NodePropValue>,
    after: Option<&NodePropValue>,
) -> bool {
    action_marked(before) || action_marked(after)
}

fn binding_relation(
    _name: &str,
    before: Option<&NodePropValue>,
    after: Option<&NodePropValue>,
) -> bool {
    relation_marked(before) || relation_marked(after)
}

fn field_marked(value: Option<&NodePropValue>) -> bool {
    match value {
        Some(NodePropValue::Text(text)) => {
            let text = text.to_ascii_lowercase();
            text.contains("field=")
                || text.contains("field:")
                || text.contains("field#")
                || text.contains("fields=")
                || text.contains("fields:")
                || text.contains("fields#")
                || text.contains("field_name")
                || text.contains("fieldname")
                || text.contains("sourcefield")
                || text.contains("targetfield")
                || text.contains("source_field")
                || text.contains("target_field")
                || text.contains("field ")
        }
        _ => false,
    }
}

fn binding_field(
    before: Option<&NodePropValue>,
    after: Option<&NodePropValue>,
) -> bool {
    field_marked(before) || field_marked(after)
}

fn param_marked(value: Option<&NodePropValue>) -> bool {
    match value {
        Some(NodePropValue::Text(text)) => {
            let text = text.to_ascii_lowercase();
            text.contains("param=")
                || text.contains("param:")
                || text.contains("param#")
                || text.contains("params=")
                || text.contains("params:")
                || text.contains("parameter=")
                || text.contains("parameter:")
                || text.contains("parameter#")
                || text.contains("mapping=")
                || text.contains("mapping:")
                || text.contains("map_to=")
                || text.contains("map_to:")
                || text.contains("mapped=")
                || text.contains("mapped:")
        }
        _ => false,
    }
}

fn binding_param(
    before: Option<&NodePropValue>,
    after: Option<&NodePropValue>,
) -> bool {
    param_marked(before) || param_marked(after)
}

fn diff_revisions(
    baseline: &WorkspaceDocument,
    candidate: &WorkspaceDocument,
) -> (Vec<WorkspaceChange>, bool) {
    let mut changes = Vec::new();
    let mut reapproval = false;
    if baseline.title != candidate.title {
        let mut change = WorkspaceChange::new(WorkspaceChangeKind::WorkspaceTitleChanged);
        change.from = Some(baseline.title.clone());
        change.to = Some(candidate.title.clone());
        changes.push(change);
    }
    if baseline.menu_id != candidate.menu_id {
        let mut change = WorkspaceChange::new(WorkspaceChangeKind::MenuRebound);
        change.from = Some(baseline.menu_id.clone());
        change.to = Some(candidate.menu_id.clone());
        changes.push(change);
    }
    let before_pages: BTreeMap<&str, &super::workspace_document::PageDocument> = baseline
        .pages
        .iter()
        .map(|page| (page.id.as_str(), page))
        .collect();
    let after_pages: BTreeMap<&str, &super::workspace_document::PageDocument> = candidate
        .pages
        .iter()
        .map(|page| (page.id.as_str(), page))
        .collect();
    for (page_id, after) in &after_pages {
        match before_pages.get(page_id) {
            None => changes.push(WorkspaceChange::page(
                WorkspaceChangeKind::PageAdded,
                page_id,
            )),
            Some(before) => {
                if before.title != after.title {
                    let mut change =
                        WorkspaceChange::page(WorkspaceChangeKind::PageTitleChanged, page_id);
                    change.from = Some(before.title.clone());
                    change.to = Some(after.title.clone());
                    changes.push(change);
                }
                if before.route != after.route {
                    let mut change =
                        WorkspaceChange::page(WorkspaceChangeKind::PageRouteChanged, page_id);
                    change.from = Some(before.route.clone());
                    change.to = Some(after.route.clone());
                    changes.push(change);
                }
            }
        }
    }
    for page_id in before_pages.keys() {
        if !after_pages.contains_key(page_id) {
            changes.push(WorkspaceChange::page(
                WorkspaceChangeKind::PageRemoved,
                page_id,
            ));
        }
    }
    let before_order: Vec<&str> = baseline.pages.iter().map(|page| page.id.as_str()).collect();
    let after_order: Vec<&str> = candidate
        .pages
        .iter()
        .map(|page| page.id.as_str())
        .collect();
    if before_order.len() == after_order.len()
        && before_order != after_order
        && before_order.iter().all(|page| after_order.contains(page))
    {
        changes.push(WorkspaceChange::new(WorkspaceChangeKind::PageOrderChanged));
    }
    let before_nodes = nodes_of(baseline);
    let after_nodes = nodes_of(candidate);
    for (node_id, after) in &after_nodes {
        match before_nodes.get(node_id) {
            None => {
                changes.push(WorkspaceChange::node(
                    WorkspaceChangeKind::NodeAdded,
                    &after.page_id,
                    node_id,
                ));
                reapproval |= added_privilege(&mut changes, node_id, after);
            }
            Some(before) => {
                reapproval |= push_node_changes(&mut changes, node_id, before, after);
            }
        }
    }
    for (node_id, before) in &before_nodes {
        if !after_nodes.contains_key(node_id) {
            changes.push(WorkspaceChange::node(
                WorkspaceChangeKind::NodeRemoved,
                &before.page_id,
                node_id,
            ));
        }
    }
    (changes, reapproval)
}

fn field_exposed(info: &NodeInfo) -> bool {
    info.field.is_some()
        || info.component.to_ascii_lowercase().contains("field")
        || info
            .props
            .keys()
            .any(|name| name.to_ascii_lowercase().contains("field"))
        || field_marked(
            info.field
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || field_marked(
            info.label
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || field_marked(
            info.text
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
}

fn action_exposed(info: &NodeInfo) -> bool {
    action_marked(Some(&NodePropValue::Text(info.component.clone())))
        || action_marked(
            info.field
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || action_marked(
            info.label
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || action_marked(
            info.text
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || info.props.iter().any(|(name, value)| {
            prop_kind(name) == Some(WorkspaceChangeKind::NodeActionChanged)
                || action_marked(Some(value))
                || param_marked(Some(value))
        })
}

fn visibility_exposed(info: &NodeInfo) -> bool {
    audience_marked(Some(&NodePropValue::Text(info.component.clone())))
        || audience_marked(
            info.field
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || audience_marked(
            info.label
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || audience_marked(
            info.text
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || slot_bare_roles(&info.field)
        || slot_bare_roles(&info.label)
        || slot_bare_roles(&info.text)
        || info.props.iter().any(|(name, value)| {
            prop_kind(name) == Some(WorkspaceChangeKind::NodeVisibilityChanged)
                || audience_marked(Some(value))
                || bare_roles(Some(value)).is_some_and(|roles| roles.len() > 1)
        })
}

fn relation_exposed(info: &NodeInfo) -> bool {
    relation_marked(Some(&NodePropValue::Text(info.component.clone())))
        || info.component.to_ascii_lowercase().contains("graph")
        || info.component.to_ascii_lowercase().contains("menu_link")
        || relation_marked(
            info.field
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || relation_marked(
            info.label
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || relation_marked(
            info.text
                .as_ref()
                .map(|value| NodePropValue::Text(value.clone()))
                .as_ref(),
        )
        || info.props.iter().any(|(name, value)| {
            prop_kind(name) == Some(WorkspaceChangeKind::NodeRelationChanged)
                || relation_marked(Some(value))
        })
}

fn push_node_changes(
    changes: &mut Vec<WorkspaceChange>,
    node_id: &str,
    before: &NodeInfo,
    after: &NodeInfo,
) -> bool {
    let page_id = after.page_id.as_str();
    let mut reordered = false;
    if before.page_id != after.page_id || before.parent_id != after.parent_id {
        reordered = true;
        changes.push(WorkspaceChange::redo(
            WorkspaceChangeKind::NodeMoved,
            page_id,
            node_id,
            &before.page_id,
            &after.page_id,
        ));
    } else if before.index != after.index {
        reordered = true;
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodeOrderChanged,
            page_id,
            node_id,
        ));
    }
    let mut reapproval = false;
    let mut action = false;
    let mut visibility = false;
    let mut relation = false;
    let mut field = false;
    let mut field_pushed = false;
    if before.component != after.component {
        changes.push(WorkspaceChange::redo(
            WorkspaceChangeKind::NodeComponentChanged,
            page_id,
            node_id,
            &before.component,
            &after.component,
        ));
    }
    if before.component != after.component {
        if sale_trigger_text(&before.component)
            || sale_trigger_text(&after.component)
            || vip_reward_text(&before.component)
            || vip_reward_text(&after.component)
            || reduced_approval_text(&before.component)
            || reduced_approval_text(&after.component)
            || workflow_action_text(&before.component)
            || workflow_action_text(&after.component)
        {
            action = true;
        }
        let before_component = before.component.to_ascii_lowercase();
        let after_component = after.component.to_ascii_lowercase();
        if audience_marked(Some(&NodePropValue::Text(before.component.clone())))
            || audience_marked(Some(&NodePropValue::Text(after.component.clone())))
        {
            visibility = true;
        }
        if before_component.contains("recipient")
            || before_component.contains("notif")
            || before_component.contains("send_to")
            || before_component.contains("addressee")
            || before_component.contains("party")
            || before_component.contains("beneficiar")
            || before_component.contains("payee")
            || after_component.contains("recipient")
            || after_component.contains("notif")
            || after_component.contains("send_to")
            || after_component.contains("addressee")
            || after_component.contains("party")
            || after_component.contains("beneficiar")
            || after_component.contains("payee")
        {
            relation = true;
            action = true;
        }
        if relation_marked(Some(&NodePropValue::Text(before_component.clone())))
            || relation_marked(Some(&NodePropValue::Text(after_component.clone())))
            || before_component.contains("graph")
            || after_component.contains("graph")
            || before_component.contains("menu_link")
            || after_component.contains("menu_link")
        {
            relation = true;
        }
        if before_component.contains("field") || after_component.contains("field") {
            field = true;
            reapproval = true;
        }
    }
    if before.field != after.field {
        reapproval = true;
        changes.push(WorkspaceChange::redo(
            WorkspaceChangeKind::NodeFieldChanged,
            page_id,
            node_id,
            &opt(&before.field),
            &opt(&after.field),
        ));
        field_pushed = true;
        let before_field_value = before
            .field
            .as_ref()
            .map(|value| NodePropValue::Text(value.clone()));
        let after_field_value = after
            .field
            .as_ref()
            .map(|value| NodePropValue::Text(value.clone()));
        if binding_audience(
            "field",
            before_field_value.as_ref(),
            after_field_value.as_ref(),
        ) {
            visibility = true;
            reapproval = true;
        }
        if binding_action(before_field_value.as_ref(), after_field_value.as_ref()) {
            action = true;
            reapproval = true;
        }
        if binding_relation(
            "field",
            before_field_value.as_ref(),
            after_field_value.as_ref(),
        ) {
            relation = true;
            reapproval = true;
        }
        if binding_field(before_field_value.as_ref(), after_field_value.as_ref()) {
            field = true;
            reapproval = true;
        }
        if binding_param(before_field_value.as_ref(), after_field_value.as_ref()) {
            action = true;
            reapproval = true;
        }
    }
    if before.label != after.label {
        changes.push(WorkspaceChange::redo(
            WorkspaceChangeKind::NodeLabelChanged,
            page_id,
            node_id,
            &opt(&before.label),
            &opt(&after.label),
        ));
        let before_label = before
            .label
            .as_ref()
            .map(|value| NodePropValue::Text(value.clone()));
        let after_label = after
            .label
            .as_ref()
            .map(|value| NodePropValue::Text(value.clone()));
        if binding_audience("label", before_label.as_ref(), after_label.as_ref()) {
            visibility = true;
            reapproval = true;
        }
        if binding_action(before_label.as_ref(), after_label.as_ref()) {
            action = true;
            reapproval = true;
        }
        if binding_relation("label", before_label.as_ref(), after_label.as_ref()) {
            relation = true;
            reapproval = true;
        }
        if binding_field(before_label.as_ref(), after_label.as_ref()) {
            field = true;
            reapproval = true;
        }
        if binding_param(before_label.as_ref(), after_label.as_ref()) {
            action = true;
            reapproval = true;
        }
    }
    if before.text != after.text {
        changes.push(WorkspaceChange::redo(
            WorkspaceChangeKind::NodeTextChanged,
            page_id,
            node_id,
            &opt(&before.text),
            &opt(&after.text),
        ));
        let before_text = before
            .text
            .as_ref()
            .map(|value| NodePropValue::Text(value.clone()));
        let after_text = after
            .text
            .as_ref()
            .map(|value| NodePropValue::Text(value.clone()));
        if binding_audience("text", before_text.as_ref(), after_text.as_ref()) {
            visibility = true;
            reapproval = true;
        }
        if binding_action(before_text.as_ref(), after_text.as_ref()) {
            action = true;
            reapproval = true;
        }
        if binding_relation("text", before_text.as_ref(), after_text.as_ref()) {
            relation = true;
            reapproval = true;
        }
        if binding_field(before_text.as_ref(), after_text.as_ref()) {
            field = true;
            reapproval = true;
        }
        if binding_param(before_text.as_ref(), after_text.as_ref()) {
            action = true;
            reapproval = true;
        }
    }
    if before.props != after.props {
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodePropsChanged,
            page_id,
            node_id,
        ));
        let names: BTreeSet<&String> = before
            .props
            .keys()
            .chain(after.props.keys())
            .collect();
        for name in names {
            if before.props.get(name) == after.props.get(name) {
                continue;
            }
            if !presentation_prop(name) {
                reapproval = true;
            }
            if binding_audience(name, before.props.get(name), after.props.get(name)) {
                visibility = true;
                reapproval = true;
            }
            if binding_action(before.props.get(name), after.props.get(name)) {
                action = true;
                reapproval = true;
            }
            if binding_relation(name, before.props.get(name), after.props.get(name)) {
                relation = true;
                reapproval = true;
            }
            if binding_field(before.props.get(name), after.props.get(name)) {
                field = true;
                reapproval = true;
            }
            if binding_param(before.props.get(name), after.props.get(name)) {
                action = true;
                reapproval = true;
            }
            if name.to_ascii_lowercase().contains("field") {
                field = true;
                reapproval = true;
            }
            match prop_kind(name) {
                Some(WorkspaceChangeKind::NodeActionChanged) => action = true,
                Some(WorkspaceChangeKind::NodeVisibilityChanged) => visibility = true,
                Some(WorkspaceChangeKind::NodeRelationChanged) => relation = true,
                _ => {}
            }
        }
    }
    if reordered && (field_exposed(before) || field_exposed(after)) {
        field = true;
        reapproval = true;
    }
    if reordered && (action_exposed(before) || action_exposed(after)) {
        action = true;
        reapproval = true;
    }
    if reordered && (visibility_exposed(before) || visibility_exposed(after)) {
        visibility = true;
        reapproval = true;
    }
    if reordered && (relation_exposed(before) || relation_exposed(after)) {
        relation = true;
        reapproval = true;
    }
    if field && !field_pushed {
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodeFieldChanged,
            page_id,
            node_id,
        ));
    }
    if action {
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodeActionChanged,
            page_id,
            node_id,
        ));
    }
    if visibility {
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodeVisibilityChanged,
            page_id,
            node_id,
        ));
    }
    if relation {
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodeRelationChanged,
            page_id,
            node_id,
        ));
    }
    reapproval
}

fn added_privilege(
    changes: &mut Vec<WorkspaceChange>,
    node_id: &str,
    after: &NodeInfo,
) -> bool {
    let page_id = after.page_id.as_str();
    let mut action = false;
    let mut visibility = false;
    let mut relation = false;
    let mut field = false;
    let component = after.component.to_ascii_lowercase();
    if sale_trigger_text(&component)
        || vip_reward_text(&component)
        || reduced_approval_text(&component)
        || workflow_action_text(&component)
    {
        action = true;
    }
    if audience_marked(Some(&NodePropValue::Text(component.clone()))) {
        visibility = true;
    }
    if component.contains("recipient")
        || component.contains("notif")
        || component.contains("send_to")
        || component.contains("addressee")
        || component.contains("party")
        || component.contains("beneficiar")
        || component.contains("payee")
    {
        relation = true;
        action = true;
    }
    if relation_marked(Some(&NodePropValue::Text(component.clone())))
        || component.contains("graph")
        || component.contains("menu_link")
    {
        relation = true;
    }
    for (name, value) in &after.props {
        match prop_kind(name) {
            Some(WorkspaceChangeKind::NodeActionChanged) => action = true,
            Some(WorkspaceChangeKind::NodeVisibilityChanged) => visibility = true,
            Some(WorkspaceChangeKind::NodeRelationChanged) => relation = true,
            _ => {}
        }
        if name.to_ascii_lowercase().contains("field") {
            field = true;
        }
        if audience_marked(Some(value)) {
            visibility = true;
        }
        if bare_roles(Some(value)).is_some_and(|roles| roles.len() > 1) {
            visibility = true;
        }
        if action_marked(Some(value)) {
            action = true;
        }
        if relation_marked(Some(value)) {
            relation = true;
        }
        if field_marked(Some(value)) {
            field = true;
        }
        if param_marked(Some(value)) {
            action = true;
        }
    }
    let label_value = after
        .label
        .as_ref()
        .map(|value| NodePropValue::Text(value.clone()));
    if audience_marked(label_value.as_ref()) {
        visibility = true;
    }
    if bare_roles(label_value.as_ref()).is_some_and(|roles| roles.len() > 1) {
        visibility = true;
    }
    if action_marked(label_value.as_ref()) {
        action = true;
    }
    if relation_marked(label_value.as_ref()) {
        relation = true;
    }
    if field_marked(label_value.as_ref()) {
        field = true;
    }
    if param_marked(label_value.as_ref()) {
        action = true;
    }
    let text_value = after
        .text
        .as_ref()
        .map(|value| NodePropValue::Text(value.clone()));
    if audience_marked(text_value.as_ref()) {
        visibility = true;
    }
    if bare_roles(text_value.as_ref()).is_some_and(|roles| roles.len() > 1) {
        visibility = true;
    }
    if action_marked(text_value.as_ref()) {
        action = true;
    }
    if relation_marked(text_value.as_ref()) {
        relation = true;
    }
    if field_marked(text_value.as_ref()) {
        field = true;
    }
    if param_marked(text_value.as_ref()) {
        action = true;
    }
    let field_value = after
        .field
        .as_ref()
        .map(|value| NodePropValue::Text(value.clone()));
    if audience_marked(field_value.as_ref()) {
        visibility = true;
    }
    if bare_roles(field_value.as_ref()).is_some_and(|roles| roles.len() > 1) {
        visibility = true;
    }
    if action_marked(field_value.as_ref()) {
        action = true;
    }
    if relation_marked(field_value.as_ref()) {
        relation = true;
    }
    if field_marked(field_value.as_ref()) {
        field = true;
    }
    if param_marked(field_value.as_ref()) {
        action = true;
    }
    if field_exposed(after) {
        field = true;
    }
    if field {
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodeFieldChanged,
            page_id,
            node_id,
        ));
    }
    if action {
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodeActionChanged,
            page_id,
            node_id,
        ));
    }
    if visibility {
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodeVisibilityChanged,
            page_id,
            node_id,
        ));
    }
    if relation {
        changes.push(WorkspaceChange::node(
            WorkspaceChangeKind::NodeRelationChanged,
            page_id,
            node_id,
        ));
    }
    after.field.is_some() || field || action || visibility || relation
}

fn content_same(baseline: &WorkspaceDocument, candidate: &WorkspaceDocument) -> bool {
    baseline.title == candidate.title
        && baseline.menu_id == candidate.menu_id
        && baseline.state == candidate.state
        && baseline.pages == candidate.pages
}

fn push_reason(reasons: &mut Vec<WorkspaceImpactReason>, reason: WorkspaceImpactReason) {
    if !reasons.contains(&reason) {
        reasons.push(reason);
    }
}

fn route(
    routes: &mut BTreeMap<(ApprovalRouteKind, Option<String>), BTreeSet<WorkspaceImpactReason>>,
    kind: ApprovalRouteKind,
    role: Option<String>,
    reason: WorkspaceImpactReason,
) {
    routes.entry((kind, role)).or_default().insert(reason);
}

pub fn assess_workspace_revision(
    baseline: &WorkspaceDocument,
    candidate: &WorkspaceDocument,
    published_menu: &MenuDefinition,
    draft_menu: &MenuDefinition,
) -> Result<WorkspaceImpactAssessment, BusinessError> {
    if baseline.id.is_empty()
        || baseline.id != candidate.id
        || baseline.company_id != candidate.company_id
        || baseline.company_id != published_menu.company_id
        || candidate.company_id != draft_menu.company_id
        || baseline.menu_id != published_menu.id
        || candidate.menu_id != draft_menu.id
    {
        return Err(invalid_target());
    }
    let rebound = baseline.menu_id != candidate.menu_id;
    let menu = if rebound {
        None
    } else {
        Some(permission_impact(published_menu, draft_menu)?)
    };
    let (mut changes, props_reapproval) = diff_revisions(baseline, candidate);
    let version_not_advancing =
        !content_same(baseline, candidate) && candidate.version <= baseline.version;
    if version_not_advancing {
        changes.push(WorkspaceChange::new(
            WorkspaceChangeKind::VersionNotAdvancing,
        ));
    }
    let structural = changes.iter().any(|change| change.kind.structural());
    let mut reasons: Vec<WorkspaceImpactReason> = Vec::new();
    let mut routes: BTreeMap<(ApprovalRouteKind, Option<String>), BTreeSet<WorkspaceImpactReason>> =
        BTreeMap::new();
    if structural {
        push_reason(&mut reasons, WorkspaceImpactReason::StructuralChange);
        route(
            &mut routes,
            ApprovalRouteKind::Organization,
            None,
            WorkspaceImpactReason::StructuralChange,
        );
    }
    if rebound {
        push_reason(&mut reasons, WorkspaceImpactReason::MenuRebound);
        route(
            &mut routes,
            ApprovalRouteKind::Organization,
            None,
            WorkspaceImpactReason::MenuRebound,
        );
    }
    if version_not_advancing {
        push_reason(&mut reasons, WorkspaceImpactReason::VersionNotAdvancing);
        route(
            &mut routes,
            ApprovalRouteKind::Organization,
            None,
            WorkspaceImpactReason::VersionNotAdvancing,
        );
    }
    let reapproval_required = props_reapproval
        || changes.iter().any(|change| {
            matches!(
                change.kind,
                WorkspaceChangeKind::NodeActionChanged
                    | WorkspaceChangeKind::NodeVisibilityChanged
                    | WorkspaceChangeKind::NodeRelationChanged
            )
        });
    if reapproval_required {
        push_reason(&mut reasons, WorkspaceImpactReason::ReapprovalRequired);
        route(
            &mut routes,
            ApprovalRouteKind::Organization,
            None,
            WorkspaceImpactReason::ReapprovalRequired,
        );
    }
    let mut widened = rebound || reapproval_required;
    if let Some(menu_impact) = &menu {
        for change in &menu_impact.gained_by_change {
            widened = true;
            for tag in &change.tags {
                if tag == "*" {
                    push_reason(
                        &mut reasons,
                        WorkspaceImpactReason::PermissionWidenedToUniversal,
                    );
                    route(
                        &mut routes,
                        ApprovalRouteKind::Organization,
                        None,
                        WorkspaceImpactReason::PermissionWidenedToUniversal,
                    );
                } else {
                    push_reason(&mut reasons, WorkspaceImpactReason::PermissionWidened);
                    route(
                        &mut routes,
                        ApprovalRouteKind::Role,
                        Some(tag.clone()),
                        WorkspaceImpactReason::PermissionWidened,
                    );
                }
            }
        }
        for change in &menu_impact.denied_by_change {
            push_reason(&mut reasons, WorkspaceImpactReason::PermissionNarrowed);
            for tag in &change.tags {
                if tag == "*" {
                    route(
                        &mut routes,
                        ApprovalRouteKind::Organization,
                        None,
                        WorkspaceImpactReason::PermissionNarrowed,
                    );
                } else {
                    route(
                        &mut routes,
                        ApprovalRouteKind::Role,
                        Some(tag.clone()),
                        WorkspaceImpactReason::PermissionNarrowed,
                    );
                }
            }
        }
    }
    if reasons.is_empty() {
        if changes.is_empty() {
            push_reason(&mut reasons, WorkspaceImpactReason::NoChange);
        } else {
            push_reason(&mut reasons, WorkspaceImpactReason::PresentationOnly);
        }
    }
    let mut level = menu
        .as_ref()
        .map(|menu_impact| menu_impact.assessment.impact.level)
        .unwrap_or(MenuImpactLevel::Unknown);
    if structural && level_rank(level) < level_rank(MenuImpactLevel::Medium) {
        level = MenuImpactLevel::Medium;
    }
    if rebound || version_not_advancing {
        level = MenuImpactLevel::Unknown;
    }
    let routes: Vec<ApprovalRoute> = routes
        .into_iter()
        .map(|((kind, role), route_reasons)| ApprovalRoute {
            kind,
            role,
            reasons: route_reasons.into_iter().collect(),
        })
        .collect();
    Ok(WorkspaceImpactAssessment {
        workspace_id: candidate.id.clone(),
        company_id: candidate.company_id.clone(),
        baseline_version: baseline.version,
        candidate_version: candidate.version,
        baseline_hash: baseline.content_hash(),
        candidate_hash: candidate.content_hash(),
        menu_hash: draft_menu.content_hash(),
        diff: WorkspaceRevisionDiff {
            workspace_id: candidate.id.clone(),
            company_id: candidate.company_id.clone(),
            baseline_version: baseline.version,
            candidate_version: candidate.version,
            baseline_hash: baseline.content_hash(),
            candidate_hash: candidate.content_hash(),
            structural,
            changes,
        },
        menu,
        reasons,
        level,
        routes,
        requires_reapproval: widened,
    })
}

pub fn apply_decision(
    assessment: &WorkspaceImpactAssessment,
    decision: &WorkspaceDecision,
) -> Result<WorkspaceImpactDecision, BusinessError> {
    if decision.candidate_hash != assessment.candidate_hash
        || decision.baseline_hash != assessment.baseline_hash
        || decision.menu_hash != assessment.menu_hash
        || decision.candidate_version != assessment.candidate_version
        || decision.baseline_version != assessment.baseline_version
    {
        return Err(stale_decision());
    }
    if assessment.requires_reapproval
        && decision.decision == MenuHumanDecision::PublishApproved
        && !decision.widened_permissions
    {
        return Err(stale_decision());
    }
    Ok(WorkspaceImpactDecision {
        assessment: assessment.clone(),
        decision: decision.decision,
        actor_id: decision.actor_id.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{
        MenuDefinitionState, MenuField, MenuFieldKind, MenuStorageBinding,
    };

    fn menu(version: i64, state: MenuDefinitionState, audience: Vec<String>) -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version,
            state,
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
                    audience,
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

    fn published_menu() -> MenuDefinition {
        menu(
            1,
            MenuDefinitionState::Published,
            vec!["managers".to_owned()],
        )
    }

    fn draft_menu() -> MenuDefinition {
        menu(2, MenuDefinitionState::Draft, vec!["managers".to_owned()])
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

    fn field_node(id: &str, field: &str) -> DocumentNode {
        let mut value = node(id, "menu_field_value");
        value.field = Some(field.to_owned());
        value.label = Some("Note".to_owned());
        value
    }

    fn document(version: i64) -> WorkspaceDocument {
        let mut section = node("node-main", "section");
        section.children = vec![field_node("node-note", "note"), node("node-intro", "text")];
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version,
            state: MenuDefinitionState::Draft,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![super::super::workspace_document::PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![section],
            }],
        }
    }

    fn assess(
        baseline: &WorkspaceDocument,
        candidate: &WorkspaceDocument,
    ) -> WorkspaceImpactAssessment {
        assess_workspace_revision(baseline, candidate, &published_menu(), &draft_menu()).unwrap()
    }

    fn kinds(assessment: &WorkspaceImpactAssessment) -> Vec<WorkspaceChangeKind> {
        assessment
            .diff
            .changes
            .iter()
            .map(|change| change.kind)
            .collect()
    }

    #[test]
    fn identical_and_version_bump_only_are_no_change() {
        let assessment = assess(&document(1), &document(2));
        assert!(assessment.diff.changes.is_empty());
        assert!(!assessment.diff.structural);
        assert_eq!(assessment.reasons, vec![WorkspaceImpactReason::NoChange]);
        assert!(assessment.routes.is_empty());
        assert!(!assessment.requires_reapproval);
    }

    #[test]
    fn presentation_changes_are_not_structural() {
        let mut candidate = document(2);
        candidate.title = "Shift boards".to_owned();
        candidate.pages[0].title = "Overview".to_owned();
        let section = &mut candidate.pages[0].children[0];
        section.children[0].label = Some("Shift note".to_owned());
        let mut text = node("node-intro", "text");
        text.text = Some("Welcome".to_owned());
        section.children[1] = text;
        let assessment = assess(&document(1), &candidate);
        assert!(!assessment.diff.structural);
        assert_eq!(
            assessment.reasons,
            vec![WorkspaceImpactReason::PresentationOnly]
        );
        assert!(assessment.routes.is_empty());
        assert!(!assessment.requires_reapproval);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::WorkspaceTitleChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::PageTitleChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeLabelChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeTextChanged));
    }

    #[test]
    fn structural_changes_route_to_organization() {
        let mut candidate = document(2);
        candidate.pages[0].route = "ext/shift-board".to_owned();
        candidate.pages[0].children[0]
            .children
            .push(field_node("node-hours", "hours"));
        candidate.pages[0].children[0].children.swap(0, 1);
        let assessment = assess(&document(1), &candidate);
        assert!(assessment.diff.structural);
        assert!(assessment.contains(WorkspaceImpactReason::StructuralChange));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::PageRouteChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeAdded));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeOrderChanged));
        assert_eq!(assessment.routes.len(), 1);
        assert_eq!(assessment.routes[0].kind, ApprovalRouteKind::Organization);
        assert_eq!(assessment.routes[0].role, None);
    }

    #[test]
    fn node_move_component_and_field_rebind_are_structural() {
        let mut candidate = document(2);
        let moved = candidate.pages[0].children[0].children.remove(0);
        candidate.pages[0].children.push(moved);
        let assessment = assess(&document(1), &candidate);
        assert!(assessment.diff.structural);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeMoved));

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].component = "menu_status".to_owned();
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeComponentChanged));

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].field = Some("hours".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.diff.structural);

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0]
            .props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(true));
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodePropsChanged));
        assert!(assessment.diff.structural);
    }

    #[test]
    fn wider_named_audience_routes_to_role_and_requires_reapproval() {
        let wide = menu(
            2,
            MenuDefinitionState::Draft,
            vec!["managers".to_owned(), "auditors".to_owned()],
        );
        let assessment =
            assess_workspace_revision(&document(1), &document(2), &published_menu(), &wide)
                .unwrap();
        assert!(assessment.requires_reapproval);
        assert!(assessment.contains(WorkspaceImpactReason::PermissionWidened));
        assert_eq!(assessment.routes.len(), 1);
        assert_eq!(assessment.routes[0].kind, ApprovalRouteKind::Role);
        assert_eq!(assessment.routes[0].role.as_deref(), Some("auditors"));
    }

    #[test]
    fn wider_universal_audience_routes_to_organization() {
        let wide = menu(2, MenuDefinitionState::Draft, Vec::new());
        let assessment =
            assess_workspace_revision(&document(1), &document(2), &published_menu(), &wide)
                .unwrap();
        assert!(assessment.requires_reapproval);
        assert!(assessment.contains(WorkspaceImpactReason::PermissionWidenedToUniversal));
        assert!(assessment.contains(WorkspaceImpactReason::PermissionNarrowed));
        assert_eq!(assessment.routes.len(), 2);
        assert_eq!(assessment.routes[0].kind, ApprovalRouteKind::Organization);
        assert_eq!(assessment.routes[0].role, None);
        assert_eq!(assessment.routes[1].kind, ApprovalRouteKind::Role);
        assert_eq!(assessment.routes[1].role.as_deref(), Some("managers"));
    }

    #[test]
    fn narrower_audience_routes_to_lost_role_without_reapproval() {
        let published = menu(
            1,
            MenuDefinitionState::Published,
            vec!["managers".to_owned(), "auditors".to_owned()],
        );
        let assessment =
            assess_workspace_revision(&document(1), &document(2), &published, &draft_menu())
                .unwrap();
        assert!(!assessment.requires_reapproval);
        assert!(assessment.contains(WorkspaceImpactReason::PermissionNarrowed));
        assert_eq!(assessment.routes.len(), 1);
        assert_eq!(assessment.routes[0].kind, ApprovalRouteKind::Role);
        assert_eq!(assessment.routes[0].role.as_deref(), Some("auditors"));
    }

    #[test]
    fn decision_applies_only_to_the_revision_it_reviewed() {
        let assessment = assess(&document(1), &document(2));
        let decision = assessment.decide(
            MenuHumanDecision::PublishApproved,
            Some("approver".to_owned()),
        );
        let applied = apply_decision(&assessment, &decision).unwrap();
        assert_eq!(applied.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(applied.actor_id.as_deref(), Some("approver"));

        let mut newer = document(3);
        newer.pages[0].title = "Overview".to_owned();
        let current = assess(&document(1), &newer);
        assert_eq!(
            apply_decision(&current, &decision).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn approval_never_carries_across_a_permission_widening() {
        let assessment = assess(&document(1), &document(2));
        let decision = assessment.decide(MenuHumanDecision::PublishApproved, None);
        let wide = menu(
            3,
            MenuDefinitionState::Draft,
            vec!["managers".to_owned(), "auditors".to_owned()],
        );
        let current =
            assess_workspace_revision(&document(1), &document(2), &published_menu(), &wide)
                .unwrap();
        assert!(current.requires_reapproval);
        assert_eq!(
            apply_decision(&current, &decision).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let fresh = current.decide(MenuHumanDecision::PublishApproved, None);
        assert!(fresh.widened_permissions);
        apply_decision(&current, &fresh).unwrap();
    }

    #[test]
    fn forged_unwidened_approval_is_rejected_when_permissions_widened() {
        let wide = menu(
            2,
            MenuDefinitionState::Draft,
            vec!["managers".to_owned(), "auditors".to_owned()],
        );
        let assessment =
            assess_workspace_revision(&document(1), &document(2), &published_menu(), &wide)
                .unwrap();
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn forged_widened_overclaim_is_left_to_caller_without_expansion() {
        let assessment = assess(&document(1), &document(2));
        assert!(!assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = true;
        let applied = apply_decision(&assessment, &forged).unwrap();
        assert!(!applied.assessment.requires_reapproval);
        assert_eq!(applied.decision, MenuHumanDecision::PublishApproved);
        let mut denied = assessment.decide(MenuHumanDecision::PublishDenied, None);
        denied.widened_permissions = true;
        let applied = apply_decision(&assessment, &denied).unwrap();
        assert!(!applied.assessment.requires_reapproval);
        assert_eq!(applied.decision, MenuHumanDecision::PublishDenied);
    }

    #[test]
    fn unwidened_denied_and_pending_skip_reapproval_guard() {
        let wide = menu(
            2,
            MenuDefinitionState::Draft,
            vec!["managers".to_owned(), "auditors".to_owned()],
        );
        let assessment =
            assess_workspace_revision(&document(1), &document(2), &published_menu(), &wide)
                .unwrap();
        assert!(assessment.requires_reapproval);
        let mut denied = assessment.decide(MenuHumanDecision::PublishDenied, None);
        denied.widened_permissions = false;
        assert!(apply_decision(&assessment, &denied).is_ok());
        let mut pending = assessment.decide(MenuHumanDecision::Pending, None);
        pending.widened_permissions = false;
        assert!(apply_decision(&assessment, &pending).is_ok());
        let mut approved = assessment.decide(MenuHumanDecision::PublishApproved, None);
        approved.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &approved).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn changed_content_without_version_advance_needs_organization_review() {
        let mut candidate = document(1);
        candidate.pages[0].title = "Overview".to_owned();
        let assessment = assess(&document(1), &candidate);
        assert!(assessment.contains(WorkspaceImpactReason::VersionNotAdvancing));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::VersionNotAdvancing));
        assert_eq!(assessment.routes.len(), 1);
        assert_eq!(assessment.routes[0].kind, ApprovalRouteKind::Organization);
    }

    #[test]
    fn mismatched_workspace_or_menu_is_an_invalid_target() {
        let mut candidate = document(2);
        candidate.id = "workspace-other".to_owned();
        assert_eq!(
            assess_workspace_revision(&document(1), &candidate, &published_menu(), &draft_menu())
                .unwrap_err()
                .code,
            "WORKSPACE_IMPACT_INVALID_TARGET"
        );
        let mut candidate = document(2);
        candidate.company_id = "other-company".to_owned();
        assert_eq!(
            assess_workspace_revision(&document(1), &candidate, &published_menu(), &draft_menu())
                .unwrap_err()
                .code,
            "WORKSPACE_IMPACT_INVALID_TARGET"
        );
    }

    #[test]
    fn menu_rebound_routes_to_organization_and_requires_reapproval() {
        let mut candidate = document(2);
        candidate.menu_id = "menu-other-record".to_owned();
        let other = MenuDefinition {
            id: "menu-other-record".to_owned(),
            ..draft_menu()
        };
        let assessment =
            assess_workspace_revision(&document(1), &candidate, &published_menu(), &other).unwrap();
        assert!(assessment.menu.is_none());
        assert!(assessment.requires_reapproval);
        assert!(assessment.contains(WorkspaceImpactReason::MenuRebound));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::MenuRebound));
        assert_eq!(assessment.routes.len(), 1);
        assert_eq!(assessment.routes[0].kind, ApprovalRouteKind::Organization);
    }

    #[test]
    fn action_binding_change_requires_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0]
            .props
            .insert("action".to_owned(), NodePropValue::Text("approve".to_owned()));
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
        assert!(assessment.routes.iter().any(|route| route.kind
            == ApprovalRouteKind::Organization
            && route
                .reasons
                .contains(&WorkspaceImpactReason::ReapprovalRequired)));
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn role_visibility_change_requires_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0]
            .props
            .insert(
                "visible_to".to_owned(),
                NodePropValue::Text("auditors".to_owned()),
            );
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
    }

    #[test]
    fn field_visibility_expansion_to_another_role_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0]
            .props
            .insert("hint".to_owned(), NodePropValue::Text("managers".to_owned()));
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0]
            .props
            .insert(
                "hint".to_owned(),
                NodePropValue::Text("managers,auditors".to_owned()),
            );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(!kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].label = Some("managers".to_owned());
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].label =
            Some("managers,auditors".to_owned());
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(!kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn relation_destination_change_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0]
            .props
            .insert(
                "target_collection".to_owned(),
                NodePropValue::Text("ext_shift_records".to_owned()),
            );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0]
            .props
            .insert(
                "target_collection".to_owned(),
                NodePropValue::Text("ext_other_records".to_owned()),
            );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
    }

    #[test]
    fn unrecognized_prop_change_requires_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0]
            .props
            .insert(
                "custom_binding".to_owned(),
                NodePropValue::Text("unreviewed".to_owned()),
            );
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodePropsChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn nested_binding_audience_widening_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "binding".to_owned(),
            NodePropValue::Text("field=note;roles=managers".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "binding".to_owned(),
            NodePropValue::Text("field=note;roles=managers,auditors".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "label_binding".to_owned(),
            NodePropValue::Text("roles=managers".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "label_binding".to_owned(),
            NodePropValue::Text("roles=managers,auditors".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn presentation_prop_change_stays_distinct_from_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].label = Some("Shift note".to_owned());
        candidate.pages[0].children[0].children[0]
            .props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(true));
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodePropsChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeLabelChanged));
        assert!(!assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(!assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
    }

    #[test]
    fn permission_restriction_removal_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("roles=managers".to_owned()),
        );
        let assessment = assess(&baseline, &document(2));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("roles=managers".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0]
            .props
            .insert("hint".to_owned(), NodePropValue::Text("Welcome".to_owned()));
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("roles=managers".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("roles=managers,auditors".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0]
            .props
            .insert("hint".to_owned(), NodePropValue::Text("Welcome".to_owned()));
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("roles=managers,auditors".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        let mut added = node("node-added-hint", "text");
        added.props.insert(
            "hint".to_owned(),
            NodePropValue::Text("roles=managers,auditors".to_owned()),
        );
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn field_rebind_same_layout_requires_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].field = Some("hours".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let stale = assess(&document(1), &document(2))
            .decide(MenuHumanDecision::PublishApproved, None);
        assert_eq!(
            apply_decision(&assessment, &stale).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        assert!(forged.widened_permissions);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn relation_value_in_label_binding_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "label_binding".to_owned(),
            NodePropValue::Text("collection=ext_shift_records".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "label_binding".to_owned(),
            NodePropValue::Text("collection=ext_other_records".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn privilege_values_in_payload_require_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "payload".to_owned(),
            NodePropValue::Text("roles=managers".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "payload".to_owned(),
            NodePropValue::Text("roles=managers,auditors".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "payload".to_owned(),
            NodePropValue::Text("target=ext_shift_records".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "payload".to_owned(),
            NodePropValue::Text("target=ext_other_records".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn relation_and_visibility_prop_names_require_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "menu_id".to_owned(),
            NodePropValue::Text("menu-shift-record".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "menu_id".to_owned(),
            NodePropValue::Text("menu-other-record".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "source_menu_id".to_owned(),
            NodePropValue::Text("menu-shift-record".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "source_menu_id".to_owned(),
            NodePropValue::Text("menu-other-record".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "can_view".to_owned(),
            NodePropValue::Text("managers".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "can_view".to_owned(),
            NodePropValue::Text("managers,auditors".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn added_field_and_relation_nodes_require_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0]
            .children
            .push(field_node("node-hours", "hours"));
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeAdded));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        let mut related = node("node-related", "relatedmenu");
        related.props.insert(
            "target_collection".to_owned(),
            NodePropValue::Text("ext_other_records".to_owned()),
        );
        candidate.pages[0].children[0].children.push(related);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn nested_form_action_switch_and_edit_widening_require_reapproval() {
        let mut baseline = document(1);
        let mut form = node("node-form", "menu_form");
        let mut leaf = field_node("node-form-note", "note");
        leaf.props.insert(
            "hint".to_owned(),
            NodePropValue::Text("action=approve".to_owned()),
        );
        form.children = vec![leaf];
        baseline.pages[0].children[0].children.push(form);
        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[2].children[0]
            .props
            .insert(
                "hint".to_owned(),
                NodePropValue::Text("action=delete".to_owned()),
            );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut baseline = document(1);
        let mut form = node("node-form", "menu_form");
        let mut leaf = field_node("node-form-note", "note");
        leaf.props.insert(
            "binding".to_owned(),
            NodePropValue::Text("editors=managers".to_owned()),
        );
        form.children = vec![leaf];
        baseline.pages[0].children[0].children.push(form);
        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[2].children[0]
            .props
            .insert(
                "binding".to_owned(),
                NodePropValue::Text("editors=managers,auditors".to_owned()),
            );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        let mut form = node("node-form", "menu_form");
        let mut leaf = field_node("node-form-note", "note");
        leaf.props
            .insert("readonly".to_owned(), NodePropValue::Boolean(true));
        form.children = vec![leaf];
        baseline.pages[0].children[0].children.push(form);
        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[2].children[0]
            .props
            .insert("readonly".to_owned(), NodePropValue::Boolean(false));
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn graph_target_in_presentation_prop_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("target=ext_shift_records".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("target=ext_other_records".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn permission_selector_in_label_and_text_slots_requires_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].label =
            Some("roles=managers,auditors".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].label =
            Some("selector=managers,auditors".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[1].text =
            Some("target=ext_other_records".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn hidden_field_binding_and_added_targets_require_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "label_binding".to_owned(),
            NodePropValue::Text("field=note".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "label_binding".to_owned(),
            NodePropValue::Text("field=hours".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        let mut added = node("node-added-target", "text");
        added.props.insert(
            "hint".to_owned(),
            NodePropValue::Text("target=ext_other_records".to_owned()),
        );
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        let mut added = node("node-added-hidden", "menu_field_value");
        added.props.insert(
            "hidden_field".to_owned(),
            NodePropValue::Text("amount".to_owned()),
        );
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        let mut added = node("node-added-selector", "text");
        added.label = Some("selector=managers,auditors".to_owned());
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn graph_action_param_to_sensitive_field_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("graph_action_param=note".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("graph_action_param=amount".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        let mut added = node("node-added-graph-action", "text");
        added.props.insert(
            "hint".to_owned(),
            NodePropValue::Text("parameter mapping=amount".to_owned()),
        );
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].label =
            Some("param=amount".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn nested_relation_field_and_audience_encodings_require_reapproval() {
        let mut baseline = document(1);
        let mut form = node("node-form", "menu_form");
        let mut leaf = field_node("node-form-note", "note");
        leaf.props
            .insert("hint".to_owned(), NodePropValue::Text("Overview".to_owned()));
        form.children = vec![leaf];
        baseline.pages[0].children[0].children.push(form);

        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[2].children[0].label =
            Some("can_see=managers,auditors".to_owned());
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[2].children[0].text =
            Some("target ext_other_records".to_owned());
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[2].children[0].text =
            Some("/ext/record?menu=menu-other-record".to_owned());
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[2].children[0]
            .props
            .insert(
                "hint".to_owned(),
                NodePropValue::Text("field_name=amount".to_owned()),
            );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn new_sensitive_field_visibility_through_nested_bindings_requires_reapproval() {
        let mut candidate = document(2);
        let mut added = node("node-added-amount", "menu_field_value");
        added.field = Some("amount".to_owned());
        added.props.insert(
            "binding".to_owned(),
            NodePropValue::Text("field=amount;can_read=managers,auditors".to_owned()),
        );
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        let mut added = node("node-added-amount-binding", "menu_field_value");
        added.field = Some("amount;roles=managers,auditors".to_owned());
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].field =
            Some("amount;can_read=managers,auditors".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn recipient_binding_in_presentation_slots_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("recipient=user-a".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("recipient=user-b".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].label =
            Some("recipient=user-a".to_owned());
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].label =
            Some("recipient=user-b".to_owned());
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "recipient_binding".to_owned(),
            NodePropValue::Text("user-a".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "recipient_binding".to_owned(),
            NodePropValue::Text("user-b".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = document(2);
        let mut added = node("node-added-recipient", "text");
        added.props.insert(
            "recipient".to_owned(),
            NodePropValue::Text("user-b".to_owned()),
        );
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
    }

    #[test]
    fn approved_sale_trigger_in_presentation_slots_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("Pending review".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("Approved sale trigger".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[1].text =
            Some("Approved sale trigger".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "approved_sale_trigger".to_owned(),
            NodePropValue::Boolean(false),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "approved_sale_trigger".to_owned(),
            NodePropValue::Boolean(true),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
    }

    #[test]
    fn manager_role_change_in_presentation_slots_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("Welcome".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("Managers only".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].label =
            Some("Manager role".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "manager".to_owned(),
            NodePropValue::Text("viewer".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "manager".to_owned(),
            NodePropValue::Text("editor".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].field = Some("manager".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
    }

    #[test]
    fn vip_reward_recipient_routing_and_reduced_approval_require_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("Welcome".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("apply_vip_reward".to_owned()),
        );
        candidate.pages[0].children[0].children[0].label = Some("Shift note".to_owned());
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        candidate.pages[0].children[0]
            .children
            .push(node("node-added-vip-reward", "vip_reward_action"));
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("party_id=party-1".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("party_id=party-2".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("approver=cashier-1".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("approver=manager-1".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("approval_required=true".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("approval_required=false".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = document(2);
        let mut added = node("node-added-auto-approve", "text");
        added.props.insert(
            "auto_approve".to_owned(),
            NodePropValue::Boolean(true),
        );
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
    }

    #[test]
    fn workflow_authority_change_on_stable_component_requires_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("workflow=none".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("workflow=approve".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "workflow_authority".to_owned(),
            NodePropValue::Text("cashier".to_owned()),
        );
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "workflow_authority".to_owned(),
            NodePropValue::Text("manager".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[1].component = "workflow_action".to_owned();
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].label =
            Some("can_authorize=true".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[1].text =
            Some("workflow;approve".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
    }

    #[test]
    fn new_field_visibility_on_stable_component_requires_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].label =
            Some("auditors,cashiers".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("auditors,supervisors".to_owned()),
        );
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].field = Some("auditors".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[1].component = "cashier_panel".to_owned();
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeComponentChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));

        let mut candidate = document(2);
        candidate.pages[0].children[0]
            .children
            .push(node("node-added-cashier", "cashier_panel"));
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeAdded));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        assert!(!assessment.contains(WorkspaceImpactReason::PresentationOnly));
    }

    #[test]
    fn reordered_action_and_field_exposure_requires_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0].children.swap(0, 1);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeOrderChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        candidate.pages[0].children[0].children.swap(0, 1);
        candidate.pages[0].children[0].children[1].field = Some("hours".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeOrderChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        candidate.pages[0].children[0].children.swap(0, 1);
        candidate.pages[0].children[0].children[0]
            .props
            .insert("action".to_owned(), NodePropValue::Text("approve".to_owned()));
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeOrderChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeActionChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );
    }

    #[test]
    fn reordered_visibility_relation_and_graph_targets_require_reapproval() {
        let mut baseline = document(1);
        baseline.pages[0].children[0].children[0].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("roles=managers".to_owned()),
        );
        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children.swap(0, 1);
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeOrderChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[1].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("target=ext_shift_records".to_owned()),
        );
        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children.swap(0, 1);
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeOrderChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[1].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("next=/menus".to_owned()),
        );
        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[1].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("next=/graph/graph-foreign".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[1].props.insert(
            "ref_id".to_owned(),
            NodePropValue::Text("record-a".to_owned()),
        );
        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[1].props.insert(
            "ref_id".to_owned(),
            NodePropValue::Text("record-b".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[1].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("shown_to=staff".to_owned()),
        );
        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children[1].props.insert(
            "hint".to_owned(),
            NodePropValue::Text("shown_to=staff,contractors".to_owned()),
        );
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[1].component = "graph_browser".to_owned();
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeComponentChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[1].component = "menu_field_value".to_owned();
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeComponentChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        candidate.pages[0].children[0]
            .children
            .push(node("node-graph", "graph_browser"));
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeAdded));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);
    }

    #[test]
    fn cross_product_link_and_bare_audience_visibility_require_reapproval() {
        let mut candidate = document(2);
        candidate.pages[0].children[0].children[1].component = "menu_link".to_owned();
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeComponentChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.contains(WorkspaceImpactReason::ReapprovalRequired));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        candidate.pages[0].children[0]
            .children
            .push(node("node-added-link", "menu_link"));
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeAdded));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeRelationChanged));
        assert!(assessment.requires_reapproval);

        let mut baseline = document(1);
        baseline.pages[0].children[0].children[1].label = Some("contractors,staff".to_owned());
        let mut candidate = baseline.clone();
        candidate.version = 2;
        candidate.pages[0].children[0].children.swap(0, 1);
        let assessment = assess(&baseline, &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeOrderChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);
        let mut forged = assessment.decide(MenuHumanDecision::PublishApproved, None);
        forged.widened_permissions = false;
        assert_eq!(
            apply_decision(&assessment, &forged).unwrap_err().code,
            "WORKSPACE_IMPACT_STALE_DECISION"
        );

        let mut candidate = document(2);
        candidate.pages[0].children[0].children[0].field = Some("contractors,staff".to_owned());
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeFieldChanged));
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);

        let mut candidate = document(2);
        let mut added = node("node-added-bare", "menu_field_value");
        added.field = Some("contractors,staff".to_owned());
        candidate.pages[0].children[0].children.push(added);
        let assessment = assess(&document(1), &candidate);
        assert!(kinds(&assessment).contains(&WorkspaceChangeKind::NodeVisibilityChanged));
        assert!(assessment.requires_reapproval);
    }
}
