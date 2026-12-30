use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_admin_product_ui::port::{
    Access, AccountInvitation, AdminError, AdminPort, Agent, AgentVersion, Assignment,
    AssignmentChange,
    BillingAccount, BillingAudit,
    BillingCost, BillingEnrollment, BillingInvoice, BillingJob, BillingLine, BillingPeriod,
    BillingPlan,
    BillingWorkspace, BrandActive, BrandCategory, BrandDraft, BrandEvent, BrandIdentity,
    BrandLock, BrandMedia, BrandVersion, BrandWorkspace, DirectoryWork, DirectoryWorkJob,
    DirectoryWorkStep, EvidenceWorkspace, Fut,
    GovernanceWorkspace, HttpAdminPort, IamAssignment, IamChange, IamGroup, IamRole, IamWorkspace,
    Invocation,
    InvitationReceipt,
    ControlHealthRow, OperationsWorkspace, PlatformDeadLetterRow, PlatformHoldingOp,
    PlatformProvisionRow, PlatformSlot, Pool,
    ReadinessEvidenceEntry, ReadinessEvidenceFile, ReadinessGate, ReadinessInputs,
    ReadinessRelease, ReadinessScope, ReadinessWorkspace, RecoverDeadLetterDraft,
    RecoverDeadLetterResult, RecordDetail, RunMigrationDraft, RunMigrationResult,
    RecordKind, Session, SessionAction, SessionChange, TechnologyApplication,
    TechnologyOperation, TechnologyOrganizationNode, TechnologyOrganizationWorkspace,
    TechnologyWorkspace, UsageGroup,
};
use erpx_admin_product_ui::screens::{
    AgentRecord, ApprovalsTemplatesScreen, ApprovalsTemplatesSection, AssignmentRecord,
    AssignmentRecordSection, BillingCostRecord, BillingLineRecord, BillingLineRecordSection,
    BillingStatementRecord,
    BillingStatementRecordSection, BillingWorkspaceScreen, BranchRecordSection,
    BrandDraftRecord,
    BrandDraftRecordSection, BrandVersionRecord, BrandVersionRecordSection,
    BrandWorkspaceScreen, DirectoryWorkScreen,
    AdminEntry, EvidenceSection, EvidenceWorkspaceScreen, GovernanceWorkspaceScreen,
    IamAssignmentRecord,
    IamAssignmentRecordSection, IamGroupRecord, IamGroupRecordSection, IamWorkspaceScreen,
    InvocationRecord, InvocationRecordSection, OperationsWorkspaceScreen, PoolRecord,
    PoolRecordSection,
    ReadinessWorkspaceScreen, SessionRecord, TechnologyWorkspaceScreen, TeamRecordSection,
    UsageGroupRecord, VersionRecord,
    VersionRecordSection,
};
use erpx_client::{Context, Transport, TransportResponse};

#[derive(Clone)]
struct Port(Arc<dyn AdminPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    holding_slug: String,
    id: String,
}

fn invocation_root(props: RootProps) -> Element {
    InvocationRecord(props.port.0, props.holding_slug, props.id)
}

fn session_root(props: RootProps) -> Element {
    SessionRecord(props.port.0, props.holding_slug, props.id)
}

fn evidence_root(props: RootProps) -> Element {
    EvidenceWorkspaceScreen(props.port.0, props.holding_slug)
}

fn pool_root(props: RootProps) -> Element {
    PoolRecord(props.port.0, props.holding_slug, props.id)
}

fn assignment_root(props: RootProps) -> Element {
    AssignmentRecord(props.port.0, props.holding_slug, props.id)
}

fn version_root(props: RootProps) -> Element {
    VersionRecord(props.port.0, props.holding_slug, props.id)
}

fn agent_root(props: RootProps) -> Element {
    AgentRecord(props.port.0, props.holding_slug, props.id)
}

fn governance_root(props: RootProps) -> Element {
    GovernanceWorkspaceScreen(props.port.0, props.holding_slug)
}

fn iam_assignment_root(props: RootProps) -> Element {
    IamAssignmentRecord(props.port.0, props.holding_slug, props.id)
}

fn iam_workspace_root(props: RootProps) -> Element {
    IamWorkspaceScreen(props.port.0, props.holding_slug)
}

fn technology_root(props: RootProps) -> Element {
    TechnologyWorkspaceScreen(props.port.0, props.holding_slug)
}

fn brand_workspace_root(props: RootProps) -> Element {
    BrandWorkspaceScreen(props.port.0, props.holding_slug)
}

fn brand_draft_root(props: RootProps) -> Element {
    BrandDraftRecord(props.port.0, props.holding_slug, props.id)
}

fn brand_version_root(props: RootProps) -> Element {
    BrandVersionRecord(props.port.0, props.holding_slug, props.id)
}

fn billing_workspace_root(props: RootProps) -> Element {
    BillingWorkspaceScreen(props.port.0, props.holding_slug)
}

fn billing_cost_root(props: RootProps) -> Element {
    BillingCostRecord(props.port.0, props.holding_slug, props.id)
}

fn billing_statement_root(props: RootProps) -> Element {
    BillingStatementRecord(props.port.0, props.holding_slug, props.id)
}

fn billing_line_root(props: RootProps) -> Element {
    BillingLineRecord(props.port.0, props.holding_slug, props.id)
}

fn iam_group_root(props: RootProps) -> Element {
    IamGroupRecord(props.port.0, props.holding_slug, props.id)
}

fn usage_group_root(props: RootProps) -> Element {
    UsageGroupRecord(props.port.0, props.holding_slug, props.id)
}

fn directory_work_root(props: RootProps) -> Element {
    DirectoryWorkScreen(props.port.0, props.holding_slug, None)
}

#[derive(Clone, PartialEq, Props)]
struct SectionProps {
    port: Port,
    holding_slug: String,
    id: String,
    section: String,
}

fn billing_statement_section_root(props: SectionProps) -> Element {
    BillingStatementRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn billing_line_section_root(props: SectionProps) -> Element {
    BillingLineRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn assignment_section_root(props: SectionProps) -> Element {
    AssignmentRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn brand_version_section_root(props: SectionProps) -> Element {
    BrandVersionRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn invocation_section_root(props: SectionProps) -> Element {
    InvocationRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn pool_section_root(props: SectionProps) -> Element {
    PoolRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn version_section_root(props: SectionProps) -> Element {
    VersionRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn iam_assignment_section_root(props: SectionProps) -> Element {
    IamAssignmentRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn brand_draft_section_root(props: SectionProps) -> Element {
    BrandDraftRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn iam_group_section_root(props: SectionProps) -> Element {
    IamGroupRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn branch_section_root(props: SectionProps) -> Element {
    BranchRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn team_section_root(props: SectionProps) -> Element {
    TeamRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn admin_entry_root(props: SectionProps) -> Element {
    AdminEntry(
        props.port.0,
        props.holding_slug,
        if props.section.is_empty() {
            None
        } else {
            Some(props.section)
        },
        if props.id.is_empty() {
            None
        } else {
            Some(props.id)
        },
    )
}

fn evidence_section_root(props: SectionProps) -> Element {
    EvidenceSection(
        props.port.0,
        props.holding_slug,
        if props.section.is_empty() {
            None
        } else {
            RecordKind::parse(&props.section)
        },
        if props.id.is_empty() {
            None
        } else {
            Some(props.id)
        },
    )
}

fn readiness_root(props: RootProps) -> Element {
    ReadinessWorkspaceScreen(props.port.0, props.holding_slug)
}

fn operations_root(props: RootProps) -> Element {
    OperationsWorkspaceScreen(props.port.0, props.holding_slug)
}

fn approvals_templates_root(props: RootProps) -> Element {
    ApprovalsTemplatesScreen(props.port.0, props.holding_slug)
}

fn approvals_templates_section_root(props: RootProps) -> Element {
    ApprovalsTemplatesSection(
        props.port.0,
        props.holding_slug,
        None,
        if props.id.is_empty() {
            None
        } else {
            Some(props.id)
        },
    )
}

#[derive(Clone, PartialEq, Props)]
struct SwitchProps {
    old: Port,
    next: Port,
    holding_slug: String,
    id: String,
}

fn switchable_session_root(props: SwitchProps) -> Element {
    let first = props.old.clone();
    let mut current = use_signal(move || first.clone());
    let next = props.next.clone();
    let on_switch = Callback::new(move |_: MouseEvent| {
        let mut current = current;
        current.set(next.clone());
    });
    let here = current.read().clone();
    rsx! {
        div {
            button { class: "ad-btn ad-btn-ghost", onclick: on_switch, "Switch actor" }
            {SessionRecord(here.0, props.holding_slug.clone(), props.id.clone())}
        }
    }
}

fn switchable_assignment_root(props: SwitchProps) -> Element {
    let first = props.old.clone();
    let mut current = use_signal(move || first.clone());
    let next = props.next.clone();
    let on_switch = Callback::new(move |_: MouseEvent| {
        let mut current = current;
        current.set(next.clone());
    });
    let here = current.read().clone();
    rsx! {
        div {
            button { class: "ad-btn ad-btn-ghost", onclick: on_switch, "Switch actor" }
            {AssignmentRecord(here.0, props.holding_slug.clone(), props.id.clone())}
        }
    }
}

fn switchable_iam_assignment_root(props: SwitchProps) -> Element {
    let first = props.old.clone();
    let mut current = use_signal(move || first.clone());
    let next = props.next.clone();
    let on_switch = Callback::new(move |_: MouseEvent| {
        let mut current = current;
        current.set(next.clone());
    });
    let here = current.read().clone();
    rsx! {
        div {
            button { class: "ad-btn ad-btn-ghost", onclick: on_switch, "Switch actor" }
            {IamAssignmentRecord(here.0, props.holding_slug.clone(), props.id.clone())}
        }
    }
}

fn switchable_evidence_root(props: SwitchProps) -> Element {
    let first = props.old.clone();
    let mut current = use_signal(move || first.clone());
    let next = props.next.clone();
    let on_switch = Callback::new(move |_: MouseEvent| {
        let mut current = current;
        current.set(next.clone());
    });
    let here = current.read().clone();
    rsx! {
        div {
            button { class: "ad-btn ad-btn-ghost", onclick: on_switch, "Switch actor" }
            {EvidenceWorkspaceScreen(here.0, props.holding_slug.clone())}
        }
    }
}

fn switchable_directory_work_root(props: SwitchProps) -> Element {
    let first = props.old.clone();
    let mut current = use_signal(move || first.clone());
    let next = props.next.clone();
    let on_switch = Callback::new(move |_: MouseEvent| {
        let mut current = current;
        current.set(next.clone());
    });
    let here = current.read().clone();
    rsx! {
        div {
            button { class: "ad-btn ad-btn-ghost", onclick: on_switch, "Switch actor" }
            {DirectoryWorkScreen(here.0, props.holding_slug.clone(), None)}
        }
    }
}

fn sample_operations_workspace() -> OperationsWorkspace {
    OperationsWorkspace {
        actor_role: "platform_admin".into(),
        generated_at: 1730003000000,
        control_health: vec![ControlHealthRow {
            service: "jobs".into(),
            heartbeat_at: 1730003000000,
            details: "workers running".into(),
        }],
        provision_rows: vec![PlatformProvisionRow {
            id: "prov-1".into(),
            holding_id: "h004".into(),
            slug: "northstar".into(),
            display_name: "Northstar".into(),
            status: "active".into(),
            version: 2,
            error: None,
        }],
        slots: vec![PlatformSlot {
            id: "h005".into(),
            write_binding: "H005_DB".into(),
            read_binding: "H005_READ_DB".into(),
            files_binding: "H005_FILES".into(),
            beta: false,
            internal: false,
        }],
        holdings: vec![PlatformHoldingOp {
            id: "h004".into(),
            slug: "northstar".into(),
            display_name: "Northstar".into(),
            status: "attention".into(),
            pending_events: 2,
            dead_letter_events: 1,
            claimed_events: 0,
            oldest_pending_at: Some(1730001000000),
            job_heartbeat_at: Some(1730002000000),
            error: None,
            dead_letters: vec![PlatformDeadLetterRow {
                id: "evt-1".into(),
                event_type: "job.retry".into(),
                aggregate_id: "agg-1".into(),
                aggregate_version: 3,
                attempts: 4,
                last_error: Some("boom".into()),
            }],
            migration_track: "holding-write".into(),
            migration_applied: 7,
            migration_pending: Vec::new(),
            migration_latest: Some("0007_x".into()),
            migration_error: None,
        }],
        total_holdings: 1,
        total_pending: 2,
        total_dead: 1,
        total_claimed: 0,
    }
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    tags: Vec<String>,
}

impl Rendered {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text.contains(needle))
    }

    fn short_texts(&self) -> Vec<&str> {
        self.texts
            .iter()
            .map(String::as_str)
            .filter(|text| text.len() <= 160)
            .collect()
    }
}

fn collect(out: &mut Rendered, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.texts.push(value.clone());
            }
            Mutation::CreateElement { tag, .. } => out.tags.push(tag.clone()),
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.texts.push(value.clone()),
            _ => {}
        }
    }
}

fn render<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Rendered {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Rendered::default();
    collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    on: Vec<String>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

impl El {
    fn blank(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            text: String::new(),
            attrs: Vec::new(),
            on: Vec::new(),
            kids: Vec::new(),
            parent: None,
        }
    }
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El::blank("#root")],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = El {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            on: src.on.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(El::blank(&tag));
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    let mut el = El::blank("");
                    el.text = value;
                    self.els.push(el);
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                    let kids = std::mem::take(&mut self.els[node].kids);
                    for kid in kids {
                        self.els[kid].parent = None;
                    }
                }
                Mutation::NewEventListener { name } => {
                    let node = self.top();
                    if !self.els[node].on.contains(&name) {
                        self.els[node].on.push(name);
                    }
                }
                Mutation::RemoveEventListener { name } => {
                    let node = self.top();
                    self.els[node].on.retain(|on| *on != name);
                }
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut out = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            out.push_str(&self.text_of(kid));
        }
        out
    }

    fn id_of(&self, idx: usize) -> Option<ElementId> {
        self.by_id
            .iter()
            .find(|(_, node)| **node == idx)
            .map(|(raw, _)| ElementId::from_raw(*raw))
    }
}

fn live_els(tree: &Tree) -> Vec<usize> {
    fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
        out.push(idx);
        for kid in tree.els[idx].kids.clone() {
            walk(tree, kid, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, 0, &mut out);
    out
}

fn field_id(tree: &Tree, html_id: &str) -> ElementId {
    let idx = live_els(tree)
        .into_iter()
        .find(|idx| {
            tree.els[*idx]
                .attrs
                .iter()
                .any(|(key, value)| key == "id" && value == html_id)
        })
        .expect("field not found");
    tree.id_of(idx).expect("field element id")
}

fn button_id(tree: &Tree, needle: &str) -> ElementId {
    let idx = live_els(tree)
        .into_iter()
        .find(|idx| tree.els[*idx].tag == "button" && tree.text_of(*idx).contains(needle))
        .expect("button not found");
    tree.id_of(idx).expect("button element id")
}

fn view_idx(tree: &Tree, row: &str) -> Option<usize> {
    live_els(tree).into_iter().find(|idx| {
        tree.els[*idx].tag == "button"
            && tree.text_of(*idx) == "View"
            && {
                let mut cur = tree.els[*idx].parent;
                let mut found = false;
                while let Some(p) = cur {
                    if tree.els[p].tag == "li" {
                        found = tree.text_of(p).contains(row);
                        break;
                    }
                    cur = tree.els[p].parent;
                }
                found
            }
    })
}

fn view_button_id(tree: &Tree, row: &str) -> ElementId {
    let idx = view_idx(tree, row).expect("view button not found");
    tree.id_of(idx).expect("view button element id")
}

fn overlay_idx(tree: &Tree) -> Option<usize> {
    live_els(tree).into_iter().find(|idx| {
        let el = &tree.els[*idx];
        el.tag == "aside"
            && el.attrs.iter().any(|(key, value)| {
                (key == "role" && value == "dialog")
                    || (key == "class" && value.contains("ad-overlay"))
            })
    })
}

fn overlay_id(tree: &Tree) -> Option<ElementId> {
    overlay_idx(tree).and_then(|idx| tree.id_of(idx))
}

fn root_idx(tree: &Tree) -> Option<usize> {
    live_els(tree).into_iter().find(|idx| {
        let el = &tree.els[*idx];
        el.tag == "div"
            && el.attrs
                .iter()
                .any(|(key, value)| key == "class" && value == "ad-root")
    })
}

fn root_id(tree: &Tree) -> Option<ElementId> {
    root_idx(tree).and_then(|idx| tree.id_of(idx))
}

fn esc_ready(tree: &Tree, row: &str) -> bool {
    let Some(dialog) = overlay_idx(tree) else {
        return false;
    };
    if tree.els[dialog]
        .attrs
        .iter()
        .any(|(key, _)| key == "tabindex" || key == "autofocus")
    {
        return true;
    }
    let Some(view) = view_idx(tree, row) else {
        return false;
    };
    let mut cur = Some(view);
    while let Some(idx) = cur {
        if tree.els[idx].on.iter().any(|on| on == "keydown") {
            return true;
        }
        cur = tree.els[idx].parent;
    }
    false
}

struct Gate {
    open: Mutex<bool>,
    waker: Mutex<Option<std::task::Waker>>,
}

impl Gate {
    fn shut() -> Self {
        Self {
            open: Mutex::new(false),
            waker: Mutex::new(None),
        }
    }

    fn release(&self) {
        *self.open.lock().expect("gate lock") = true;
        if let Some(waker) = self.waker.lock().expect("gate lock").take() {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            if *self.open.lock().expect("gate lock") {
                return std::task::Poll::Ready(());
            }
            *self.waker.lock().expect("gate lock") = Some(cx.waker().clone());
            if *self.open.lock().expect("gate lock") {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        })
        .await;
    }
}

struct FormText {
    value: String,
}

impl dioxus::html::HasFileData for FormText {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for FormText {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
        vec![(
            "value".to_owned(),
            dioxus::html::FormValue::Text(self.value.clone()),
        )]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Click;

impl dioxus::html::InteractionLocation for Click {
    fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
        dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
        dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
        dioxus::html::geometry::PagePoint::new(0.0, 0.0)
    }
}

impl dioxus::html::InteractionElementOffset for Click {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for Click {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for Click {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for Click {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct KeyData {
    key: dioxus::html::Key,
    code: dioxus::html::Code,
}

impl dioxus::html::ModifiersInteraction for KeyData {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::HasKeyboardData for KeyData {
    fn key(&self) -> dioxus::html::Key {
        self.key.clone()
    }

    fn code(&self) -> dioxus::html::Code {
        self.code
    }

    fn location(&self) -> dioxus::html::Location {
        dioxus::html::Location::Standard
    }

    fn is_auto_repeating(&self) -> bool {
        false
    }

    fn is_composing(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl dioxus::html::HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
        let data = e.downcast::<FormText>().expect("form text events carry text");
        dioxus::html::FormData::new(FormText {
            value: data.value.clone(),
        })
    }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData {
        let data = e.downcast::<KeyData>().expect("key events carry key data");
        dioxus::html::KeyboardData::new(KeyData {
            key: data.key.clone(),
            code: data.code,
        })
    }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<Click>().expect("click events carry click data");
        dioxus::html::MouseData::new(Click)
    }
    fn convert_pointer_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData { panic!("unsupported") }
    fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
    fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
    fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
    fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
    fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
    fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
    fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
    fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
}

fn install_converter() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
}

impl Live {
    fn start(root: fn(RootProps) -> Element, fake: Fake, id: &str) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(root, props(fake, id)),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switchable(switch: SwitchProps) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(switchable_session_root, switch),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switchable_assignment(switch: SwitchProps) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(switchable_assignment_root, switch),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switchable_iam_assignment(switch: SwitchProps) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(switchable_iam_assignment_root, switch),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switchable_evidence(switch: SwitchProps) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(switchable_evidence_root, switch),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switchable_directory_work(switch: SwitchProps) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(switchable_directory_work_root, switch),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn dispatch(&mut self, id: ElementId) {
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
        self.settle();
    }

    fn click(&mut self, needle: &str) {
        let id = button_id(&self.tree, needle);
        self.dispatch(id);
    }

    fn fill(&mut self, html_id: &str, value: &str) {
        let id = field_id(&self.tree, html_id);
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                value: value.to_owned(),
            }))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
        self.settle();
    }

    fn choose(&mut self, html_id: &str, value: &str) {
        let id = field_id(&self.tree, html_id);
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                value: value.to_owned(),
            }))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "change", event, id);
        self.settle();
    }

    fn click_view(&mut self, row: &str) {
        let id = view_button_id(&self.tree, row);
        self.dispatch(id);
    }

    fn press_overlay(&mut self, key: dioxus::html::Key, code: dioxus::html::Code) {
        overlay_id(&self.tree).expect("assignment overlay dialog");
        let id = root_id(&self.tree).expect("admin root");
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(KeyData {
                key,
                code,
            }))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "keydown", event, id);
        self.settle();
    }

    fn escape_overlay(&mut self) {
        self.press_overlay(
            dioxus::html::Key::Named(dioxus::html::NamedKey::Escape),
            dioxus::html::Code::Escape,
        );
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

fn assert_has(rendered: &Rendered, needle: &str) {
    assert!(
        rendered.has(needle),
        "missing {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn assert_lacks(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has(needle),
        "unexpected {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

fn section_props(fake: Fake, id: &str, section: &str) -> SectionProps {
    SectionProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    }
}

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn sample_invocation() -> Invocation {
    Invocation {
        id: "ai-1".into(),
        session_id: "s-1".into(),
        turn_id: "t-1".into(),
        company_id: "co1".into(),
        user_id: "u1".into(),
        agent_version_id: Some("v1".into()),
        question_digest: DIGEST.into(),
        sources_digest: DIGEST.into(),
        outcome: "succeeded".into(),
        input_tokens: Some(120),
        output_tokens: Some(45),
        error: None,
        created_at: 1730000000000,
    }
}

fn sample_session() -> Session {
    Session {
        id: "s-1".into(),
        company_id: "co1".into(),
        user_id: "u1".into(),
        assignment_id: "asg1".into(),
        conversation_key: "conv-1".into(),
        generation: 2,
        created_at: 1730000000000,
        status: "active".into(),
        expires_at: 1730003600000,
        legal_hold: false,
        hold_reason: None,
        version: 3,
        last_used_at: 1730001000000,
        updated_at: 1730001000000,
        effective_status: "active".into(),
    }
}

fn sample_pool() -> Pool {
    Pool {
        id: "pool-1".into(),
        company_id: "co1".into(),
        name: "Support agents".into(),
        status: "active".into(),
        created_by: "u1".into(),
        version: 2,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_assignment() -> Assignment {
    Assignment {
        id: "asg-1".into(),
        company_id: "co1".into(),
        agent_version_id: "ver-1".into(),
        version_number: 3,
        agent_name: "Desk assistant".into(),
        pool_id: None,
        user_id: Some("u1".into()),
        scope_path: "/finance/invoices".into(),
        status: "active".into(),
        created_by: "u1".into(),
        revoked_by: None,
        version: 1,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_version() -> AgentVersion {
    AgentVersion {
        id: "ver-1".into(),
        agent_id: "agent-1".into(),
        agent_name: "Desk assistant".into(),
        version_number: 3,
        status: "approved".into(),
        created_by: "u1".into(),
        reviewed_by: Some("u2".into()),
        version: 2,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_agent() -> Agent {
    Agent {
        id: "agent-1".into(),
        company_id: "co1".into(),
        name: "Desk assistant".into(),
        purpose: "Answer invoice questions".into(),
        status: "draft".into(),
        created_by: "u1".into(),
        reviewed_by: None,
        version: 1,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_evidence() -> EvidenceWorkspace {
    EvidenceWorkspace {
        now: 1730002000000,
        invocations: vec![sample_invocation()],
        sessions: vec![sample_session()],
    }
}

fn sample_iam_assignment() -> IamAssignment {
    IamAssignment {
        id: "iam-asg-1".into(),
        user_id: "u-target".into(),
        role: "employee".into(),
        company_id: "co1".into(),
        branch_id: None,
        valid_from: 1730000000000,
        valid_until: 1730003600000,
        revoked_at: None,
        version: 1,
        scope_kind: "branch".into(),
        scope_node_id: Some("branch-9".into()),
        source: "manual".into(),
        active: true,
    }
}

fn sample_iam_workspace() -> IamWorkspace {
    IamWorkspace {
        assignments: vec![sample_iam_assignment()],
        roles: vec![IamRole {
            id: "employee".into(),
            name: "Employee".into(),
            status: "active".into(),
            revision: 3,
        }],
        groups: vec![sample_iam_group()],
        evaluated_at: 1730002000000,
        current_assignment_id: "asg-admin".into(),
        current_user_id: "admin-1".into(),
        scope_kind: "holding".into(),
        scope_node_id: None,
    }
}

fn sample_technology_application() -> TechnologyApplication {
    TechnologyApplication {
        id: "app-1".into(),
        company_id: "co1".into(),
        person_id: "person-1".into(),
        engagement_id: "eng-1".into(),
        position_id: Some("pos-1".into()),
        package_id: "pkg-standard".into(),
        package_revision: 2,
        source_kind: "position".into(),
        valid_from: 1730000000000,
        valid_until: 1733000000000,
        ended_at: None,
        created_at: 1730000000000,
        active: true,
    }
}

fn sample_technology_operation() -> TechnologyOperation {
    TechnologyOperation {
        id: "op-1".into(),
        status: "retry".into(),
        version: 2,
        last_error: Some("FRESH_MFA_REQUIRED".into()),
        created_at: 1730001000000,
        reviews_pending: 1,
    }
}

fn sample_technology_workspace() -> TechnologyWorkspace {
    TechnologyWorkspace {
        applications: vec![sample_technology_application()],
        operations: vec![sample_technology_operation()],
    }
}

fn sample_directory_work() -> DirectoryWork {
    DirectoryWork {
        jobs: vec![DirectoryWorkJob {
            id: "op-1".into(),
            connection_id: "conn-1".into(),
            status: "pending_review".into(),
            version: 2,
            action_kind: "account.create".into(),
            reason: "needs access".into(),
            last_error: None,
            review_id: Some("rev-1".into()),
            approval_mode: Some("direct".into()),
            created_at: 950,
            steps: vec![DirectoryWorkStep {
                index: 0,
                status: "completed".into(),
            }],
        }],
        can_apply: true,
        can_manage: true,
        can_review: true,
    }
}

fn sample_iam_group() -> IamGroup {
    IamGroup {
        id: "conn-1:ext-9".into(),
        connection_id: "conn-1".into(),
        external_id: "ext-9".into(),
        name: "Operations".into(),
        company_id: "co1".into(),
    }
}

fn sample_usage_group() -> UsageGroup {
    UsageGroup {
        id: "co1".into(),
        name: "Acme company".into(),
        period: "2026-06".into(),
        holding_id: "h001".into(),
        company_id: Some("co1".into()),
        branch_id: None,
        unassigned: false,
    }
}

fn sample_organization_workspace() -> TechnologyOrganizationWorkspace {
    TechnologyOrganizationWorkspace {
        company_id: "co1".into(),
        actor_id: "admin-1".into(),
        can_manage: true,
        can_move_people: false,
        people: Vec::new(),
        positions: Vec::new(),
        nodes: vec![
            TechnologyOrganizationNode {
                id: "branch-1".into(),
                kind: "branch".into(),
                slug: "ops".into(),
                display_name: "Operations branch".into(),
                branch_id: None,
                status: "active".into(),
                hierarchy_revision: 7,
            },
            TechnologyOrganizationNode {
                id: "team-1".into(),
                kind: "team".into(),
                slug: "support".into(),
                display_name: "Support team".into(),
                branch_id: Some("branch-1".into()),
                status: "active".into(),
                hierarchy_revision: 7,
            },
        ],
        levels: Vec::new(),
    }
}

fn sample_governance() -> GovernanceWorkspace {
    GovernanceWorkspace {
        agents: vec![sample_agent()],
        pools: vec![sample_pool()],
        assignments: vec![sample_assignment()],
        versions: vec![sample_version()],
    }
}

fn sample_brand_identity(short: &str) -> BrandIdentity {
    BrandIdentity {
        short_name: short.to_owned(),
        tagline: "Approved goods".to_owned(),
        accent_color: "#224488".to_owned(),
        logo_publication_id: None,
    }
}

fn sample_brand_draft() -> BrandDraft {
    BrandDraft {
        id: "bd-1".to_owned(),
        company_id: "co1".to_owned(),
        based_revision: 2,
        identity: BrandIdentity {
            tagline: "Draft tagline".to_owned(),
            accent_color: "#112233".to_owned(),
            logo_publication_id: Some("logo-1".to_owned()),
            ..sample_brand_identity("Acme New")
        },
        status: "draft".to_owned(),
        version: 3,
        created_by: "u2".to_owned(),
        updated_by: "u3".to_owned(),
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_brand_version() -> BrandVersion {
    BrandVersion {
        id: "bv-1".to_owned(),
        company_id: "co1".to_owned(),
        revision: 1,
        identity: sample_brand_identity("Acme"),
        draft_id: "bd-0".to_owned(),
        draft_version: 2,
        created_by: "u2".to_owned(),
        published_by: "u9".to_owned(),
        published_at: 1720000000000,
    }
}

fn sample_brand_workspace() -> BrandWorkspace {
    let active_identity = sample_brand_identity("Acme Two");
    BrandWorkspace {
        drafts: vec![sample_brand_draft()],
        versions: vec![
            BrandVersion {
                id: "bv-2".to_owned(),
                revision: 2,
                identity: active_identity.clone(),
                draft_id: "bd-9".to_owned(),
                draft_version: 3,
                published_at: 1730002000000,
                ..sample_brand_version()
            },
            sample_brand_version(),
        ],
        locks: vec![
            BrandLock {
                company_id: "co1".to_owned(),
                category: BrandCategory::Identity,
                locked: true,
                version: 2,
                updated_by: "owner-1".to_owned(),
                reason: "Protect the approved identity".to_owned(),
                updated_at: 1730000500000,
            },
            BrandLock {
                company_id: "co1".to_owned(),
                category: BrandCategory::Visual,
                locked: false,
                version: 1,
                updated_by: "owner-1".to_owned(),
                reason: "Keep the visual category open".to_owned(),
                updated_at: 1730000500000,
            },
        ],
        history: vec![BrandEvent {
            id: "ev-1".to_owned(),
            company_id: "co1".to_owned(),
            record_id: "bd-1".to_owned(),
            action: "brand.identity.save".to_owned(),
            version: 3,
            actor_id: "u2".to_owned(),
            reason: "Saved the reviewed draft".to_owned(),
            created_at: 1730001000000,
        }],
        active: Some(BrandActive {
            id: "bv-2".to_owned(),
            company_id: "co1".to_owned(),
            revision: 2,
            identity: active_identity.clone(),
            draft_id: "bd-9".to_owned(),
            draft_version: 3,
            created_by: "u2".to_owned(),
            published_by: "u9".to_owned(),
            published_at: 1730002000000,
            active_version: 4,
        }),
        initial: active_identity,
        media: vec![
            BrandMedia {
                id: "logo-1".to_owned(),
                name: Some("Acme logo".to_owned()),
            },
            BrandMedia {
                id: "logo-2".to_owned(),
                name: None,
            },
        ],
        actor_id: "admin-1".to_owned(),
        can_manage: true,
        can_lock: true,
    }
}

fn sample_billing_workspace() -> BillingWorkspace {
    BillingWorkspace {
        now: 1733000000000,
        account: Some(BillingAccount {
            holding_id: "h001".into(),
            version: 7,
            customer_id: Some("cus_1".into()),
            payment_mode: "manual".into(),
            consent_at: Some(1730000000000),
            setup_state: Some("ready".into()),
            card_present: true,
        }),
        enrollment: Some(BillingEnrollment {
            id: "enr-1".into(),
            plan_id: "standard".into(),
            started_at: 1730000000000,
            ended_at: None,
            pending_plan: None,
            pending_end: false,
            effective_at: None,
        }),
        plans: vec![BillingPlan {
            id: "standard".into(),
            revision: 2,
            name: "Standard".into(),
            support_satang: 9900,
            effective_month: "2026-01".into(),
        }],
        periods: vec![BillingPeriod {
            id: "per-1".into(),
            month: "2026-11".into(),
            start_at: 1730000000000,
            end_at: 1733000000000,
            plan_id: "standard".into(),
            plan_revision: 2,
            support_satang: 9900,
            costs_complete: false,
            closed_at: None,
        }],
        costs: vec![
            BillingCost {
                id: "bc-1".into(),
                period_id: "per-1".into(),
                category: "hosting".into(),
                amount_satang: 12500,
                service_start: 1730000000000,
                service_end: 1731000000000,
                note: "November hosting".into(),
                simulated: false,
                evidence_id: Some("ev-1".into()),
                invoice_id: None,
                original_invoice_id: None,
            },
            BillingCost {
                id: "bc-2".into(),
                period_id: "per-1".into(),
                category: "adjustment".into(),
                amount_satang: -500,
                service_start: 1730000000000,
                service_end: 1731000000000,
                note: "Hosting correction".into(),
                simulated: true,
                evidence_id: None,
                invoice_id: Some("inv-1".into()),
                original_invoice_id: Some("inv-1".into()),
            },
        ],
        invoices: vec![BillingInvoice {
            id: "inv-1".into(),
            period_id: "per-1".into(),
            kind: "main".into(),
            status: "open".into(),
            total_satang: 22400,
            line_count: 2,
            stripe_id: Some("in_1".into()),
            has_hosted_url: true,
            has_pdf_url: false,
            due_at: Some(1734000000000),
            payment_state: None,
            created_at: 1732000000000,
            original_invoice_id: None,
        }],
        audit: vec![BillingAudit {
            id: "au-1".into(),
            actor: "admin-1".into(),
            action: "cost".into(),
            reason: "Recorded November hosting".into(),
            created_at: 1731000000000,
        }],
        jobs: vec![BillingJob {
            id: "job-1".into(),
            state: "idle".into(),
            last_error: None,
        }],
        legacy: None,
        can_manage: true,
    }
}

fn sample_readiness_workspace() -> ReadinessWorkspace {
    let sha = "d".repeat(64);
    ReadinessWorkspace {
        state: "pending".into(),
        inputs: ReadinessInputs {
            scope_version: "legal-th-operations-v1".into(),
            software_version: "rel-1".into(),
            configuration_revision: 3,
            setup_version: 2,
            setup_accepted: true,
            establishment_count: 1,
            currency_compatible: true,
        },
        release: Some(ReadinessRelease {
            id: "rel-1".into(),
            version: 2,
            requested_by: "requester-1".into(),
            reason: "Submit the legal release for independent review".into(),
            scope_version: "legal-th-operations-v1".into(),
            software_version: "rel-1".into(),
            configuration_revision: 3,
            setup_version: 2,
            evidence_sha256: sha.clone(),
            evidence: ReadinessScope::Legal
                .criteria()
                .iter()
                .map(|(id, _)| ReadinessEvidenceEntry {
                    criterion_id: (*id).to_owned(),
                    summary: "Reviewed evidence for this criterion".into(),
                    files: vec![ReadinessEvidenceFile {
                        reference: format!("files/{id}.pdf"),
                        sha256: sha.clone(),
                    }],
                })
                .collect(),
            revoked_at: None,
            created_at: 1730000000000,
        }),
        gates: ReadinessScope::Legal
            .criteria()
            .iter()
            .map(|(id, permission)| ReadinessGate {
                id: (*id).to_owned(),
                label: format!("{id} label"),
                owner: "Legal owner".into(),
                permission: (*permission).to_owned(),
                state: "pending".into(),
                reviewer_id: None,
                reason: None,
                reviewed_at: None,
            })
            .collect(),
        blockers: vec!["Legal workflows: independent acceptance pending.".into()],
        can_submit: true,
        permissions: vec!["organization.manage".into(), "legal.manage".into()],
        current_user_id: Some("reviewer-1".into()),
    }
}

fn sample_invitations() -> Vec<AccountInvitation> {
    vec![
        AccountInvitation {
            id: "invite-1".into(),
            person_id: "person-1".into(),
            email: "person1@example.test".into(),
            status: "pending".into(),
            expires_at: 1730600000000,
            delivery_state: Some("failed".into()),
            attempts: Some(2),
            error: Some("SMTP_DOWN".into()),
            sent_at: Some(1730001000000),
        },
        AccountInvitation {
            id: "invite-2".into(),
            person_id: "person-2".into(),
            email: "person2@example.test".into(),
            status: "accepted".into(),
            expires_at: 1730600000000,
            delivery_state: None,
            attempts: None,
            error: None,
            sent_at: None,
        },
    ]
}

#[derive(Clone)]
struct Fake {
    evidence: Option<EvidenceWorkspace>,
    governance: Option<GovernanceWorkspace>,
    iam: Option<IamWorkspace>,
    invitations: Vec<AccountInvitation>,
    technology: Option<TechnologyWorkspace>,
    organization: Option<TechnologyOrganizationWorkspace>,
    iam_groups: Vec<IamGroup>,
    usage_groups: Vec<UsageGroup>,
    brand: Option<BrandWorkspace>,
    billing: Option<BillingWorkspace>,
    readiness: Option<ReadinessWorkspace>,
    operations: Option<OperationsWorkspace>,
    directory_work: Option<DirectoryWork>,
    access: Access,
    fail: Option<AdminError>,
    detail_fail: Option<AdminError>,
    pending: bool,
    invitation_writes: Arc<Mutex<Vec<String>>>,
    invitation_write_hangs: bool,
    session_gate: Option<Arc<Gate>>,
    session_writes: Arc<Mutex<Vec<String>>>,
    assignment_writes: Arc<Mutex<Vec<String>>>,
    iam_assignment_writes: Arc<Mutex<Vec<String>>>,
    governance_reads: Arc<Mutex<usize>>,
    recover_writes: Arc<Mutex<Vec<String>>>,
    migration_writes: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            evidence: Some(sample_evidence()),
            governance: Some(sample_governance()),
            iam: Some(sample_iam_workspace()),
            invitations: sample_invitations(),
            technology: Some(sample_technology_workspace()),
            organization: Some(sample_organization_workspace()),
            iam_groups: vec![sample_iam_group()],
            usage_groups: vec![sample_usage_group()],
            brand: Some(sample_brand_workspace()),
            billing: Some(sample_billing_workspace()),
            readiness: Some(sample_readiness_workspace()),
            operations: Some(sample_operations_workspace()),
            directory_work: Some(sample_directory_work()),
            access: Access {
                ai_read: true,
                iam_read: true,
                ai_manage: true,
                iam_manage: true,
                directory_apply: true,
                directory_manage: true,
                iam_roles_manage: true,
                iam_review: true,
                iam_self: false,
                manage_erpx_access: true,
                automation_cross_company_manage: false,
                modules: Vec::new(),
                scope_kind: None,
                deployment_edition: None,
                role: Some("admin".to_owned()),
            },
            fail: None,
            detail_fail: None,
            pending: false,
            invitation_writes: Arc::new(Mutex::new(Vec::new())),
            invitation_write_hangs: false,
            session_gate: None,
            session_writes: Arc::new(Mutex::new(Vec::new())),
            assignment_writes: Arc::new(Mutex::new(Vec::new())),
            iam_assignment_writes: Arc::new(Mutex::new(Vec::new())),
            governance_reads: Arc::new(Mutex::new(0)),
            recover_writes: Arc::new(Mutex::new(Vec::new())),
            migration_writes: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn view_only() -> Self {
        let mut fake = Self::sample();
        fake.access = Access {
            ai_read: true,
            iam_read: true,
            ai_manage: false,
            iam_manage: false,
            directory_apply: false,
            directory_manage: false,
            iam_roles_manage: false,
            iam_review: false,
            iam_self: false,
            manage_erpx_access: false,
            automation_cross_company_manage: false,
            modules: Vec::new(),
            scope_kind: None,
            deployment_edition: None,
            role: Some("viewer".to_owned()),
        };
        fake
    }

    fn failing(error: AdminError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn empty() -> Self {
        Self {
            evidence: Some(EvidenceWorkspace {
                now: 1730002000000,
                invocations: Vec::new(),
                sessions: Vec::new(),
            }),
            governance: Some(GovernanceWorkspace {
                agents: Vec::new(),
                pools: Vec::new(),
                assignments: Vec::new(),
                versions: Vec::new(),
            }),
            iam: Some(IamWorkspace {
                assignments: Vec::new(),
                roles: Vec::new(),
                groups: Vec::new(),
                evaluated_at: 1730002000000,
                current_assignment_id: "asg-admin".into(),
                current_user_id: "admin-1".into(),
                scope_kind: "holding".into(),
                scope_node_id: None,
            }),
            invitations: Vec::new(),
            brand: Some(BrandWorkspace {
                drafts: Vec::new(),
                versions: Vec::new(),
                locks: Vec::new(),
                history: Vec::new(),
                active: None,
                initial: sample_brand_identity("Acme"),
                media: Vec::new(),
                actor_id: "admin-1".into(),
                can_manage: true,
                can_lock: true,
            }),
            billing: Some(BillingWorkspace {
                now: 1733000000000,
                account: None,
                enrollment: None,
                plans: Vec::new(),
                periods: Vec::new(),
                costs: Vec::new(),
                invoices: Vec::new(),
                audit: Vec::new(),
                jobs: Vec::new(),
                legacy: None,
                can_manage: true,
            }),
            technology: Some(TechnologyWorkspace {
                applications: Vec::new(),
                operations: Vec::new(),
            }),
            organization: Some(TechnologyOrganizationWorkspace {
                company_id: "co1".into(),
                actor_id: "admin-1".into(),
                can_manage: true,
                can_move_people: false,
                people: Vec::new(),
                positions: Vec::new(),
                nodes: Vec::new(),
                levels: Vec::new(),
            }),
            iam_groups: Vec::new(),
            usage_groups: Vec::new(),
            readiness: Some(sample_readiness_workspace()),
            operations: Some(OperationsWorkspace {
                actor_role: "platform_admin".into(),
                generated_at: 1,
                control_health: Vec::new(),
                provision_rows: Vec::new(),
                slots: Vec::new(),
                holdings: Vec::new(),
                total_holdings: 0,
                total_pending: 0,
                total_dead: 0,
                total_claimed: 0,
            }),
            directory_work: Some(DirectoryWork {
                jobs: Vec::new(),
                can_apply: true,
                can_manage: true,
                can_review: true,
            }),
            access: Access {
                ai_read: true,
                iam_read: true,
                ai_manage: true,
                iam_manage: true,
                directory_apply: true,
                directory_manage: true,
                iam_roles_manage: true,
                iam_review: true,
                iam_self: false,
                manage_erpx_access: true,
                automation_cross_company_manage: false,
                modules: Vec::new(),
                scope_kind: None,
                deployment_edition: None,
                role: Some("admin".to_owned()),
            },
            fail: None,
            detail_fail: None,
            pending: false,
            invitation_writes: Arc::new(Mutex::new(Vec::new())),
            invitation_write_hangs: false,
            session_gate: None,
            session_writes: Arc::new(Mutex::new(Vec::new())),
            assignment_writes: Arc::new(Mutex::new(Vec::new())),
            iam_assignment_writes: Arc::new(Mutex::new(Vec::new())),
            governance_reads: Arc::new(Mutex::new(0)),
            recover_writes: Arc::new(Mutex::new(Vec::new())),
            migration_writes: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn hanging() -> Self {
        let mut fake = Self::sample();
        fake.pending = true;
        fake
    }
}

impl AdminPort for Fake {
    fn get_record<'a>(&'a self, kind: RecordKind, id: &'a str) -> Fut<'a, Option<RecordDetail>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        if let Some(error) = &self.detail_fail {
            let error = error.clone();
            return Box::pin(async move { Err(error) });
        }
        let gate = if matches!(kind, RecordKind::AgentSession) {
            self.session_gate.clone()
        } else {
            None
        };
        if let Some(error) = &self.fail {
            let error = error.clone();
            let gate = gate.clone();
            return Box::pin(async move {
                if let Some(gate) = gate {
                    gate.wait().await;
                }
                Err(error)
            });
        }
        let found = match kind {
            RecordKind::AgentInvocation => self
                .evidence
                .as_ref()
                .and_then(|page| page.invocations.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Invocation),
            RecordKind::AgentSession => self
                .evidence
                .as_ref()
                .and_then(|page| page.sessions.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Session),
            RecordKind::AgentPool => self
                .governance
                .as_ref()
                .and_then(|page| page.pools.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Pool),
            RecordKind::AgentAssignment => self
                .governance
                .as_ref()
                .and_then(|page| page.assignments.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Assignment),
            RecordKind::AgentVersion => self
                .governance
                .as_ref()
                .and_then(|page| page.versions.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::Version),
            RecordKind::IamAssignment => self
                .iam
                .as_ref()
                .and_then(|page| page.assignments.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::IamAssignment),
            RecordKind::IamGroup => self
                .iam_groups
                .iter()
                .find(|row| row.id == id)
                .cloned()
                .map(RecordDetail::IamGroup),
            RecordKind::UsageGroup => self
                .usage_groups
                .iter()
                .find(|row| row.id == id)
                .cloned()
                .map(RecordDetail::UsageGroup),
            RecordKind::BrandDraft => self
                .brand
                .as_ref()
                .and_then(|page| page.drafts.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::BrandDraft),
            RecordKind::BrandVersion => self
                .brand
                .as_ref()
                .and_then(|page| page.versions.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::BrandVersion),
            RecordKind::BillingCost => self
                .billing
                .as_ref()
                .and_then(|page| page.costs.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::BillingCost),
            RecordKind::BillingStatement => self
                .billing
                .as_ref()
                .and_then(|page| page.invoices.iter().find(|row| row.id == id).cloned())
                .map(RecordDetail::BillingStatement),
            RecordKind::BillingLine => {
                let (invoice_id, index) = id.rsplit_once(':').unwrap_or(("", ""));
                self.billing
                    .as_ref()
                    .and_then(|page| {
                        page.invoices
                            .iter()
                            .find(|row| row.id == invoice_id && index == "0")
                            .cloned()
                    })
                    .map(|invoice| {
                        RecordDetail::BillingLine(BillingLine {
                            id: id.to_owned(),
                            invoice_id: invoice.id,
                            description: "November hosting".into(),
                            amount_satang: 12500,
                            service_start: 1730000000000,
                            service_end: 1731000000000,
                            cost_id: Some("bc-1".into()),
                            simulated: false,
                        })
                    })
            }
            _ => None,
        };
        let supported = matches!(
            kind,
            RecordKind::AgentInvocation
                | RecordKind::AgentSession
                | RecordKind::AgentPool
                | RecordKind::AgentAssignment
                | RecordKind::AgentVersion
                | RecordKind::IamAssignment
                | RecordKind::IamGroup
                | RecordKind::BrandDraft
                | RecordKind::BrandVersion
                | RecordKind::BillingCost
                | RecordKind::BillingStatement
                | RecordKind::BillingLine
                | RecordKind::UsageGroup
        );
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.wait().await;
            }
            if !supported {
                return Err(AdminError::Unavailable(format!(
                    "{} record read is not available in this workspace.",
                    kind.as_str()
                )));
            }
            Ok(found)
        })
    }

    fn get_evidence_workspace<'a>(&'a self) -> Fut<'a, EvidenceWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.evidence.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "agent evidence workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_governance_workspace<'a>(&'a self) -> Fut<'a, GovernanceWorkspace> {
        *self.governance_reads.lock().unwrap() += 1;
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.governance.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "agent governance workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_iam_workspace<'a>(&'a self) -> Fut<'a, IamWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.iam.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "iam assignment workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_account_invitations<'a>(&'a self) -> Fut<'a, Vec<AccountInvitation>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.invitations.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            Ok(found)
        })
    }

    fn retry_invitation<'a>(
        &'a self,
        person_id: &'a str,
        invitation_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, InvitationReceipt> {
        self.invitation_writes
            .lock()
            .unwrap()
            .push(format!("retry:{person_id}:{invitation_id}:{key}"));
        if self.invitation_write_hangs {
            return Box::pin(std::future::pending());
        }
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "invitation delivery outcome unknown".into(),
            ))
        })
    }

    fn revoke_invitation<'a>(
        &'a self,
        person_id: &'a str,
        invitation_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, InvitationReceipt> {
        self.invitation_writes
            .lock()
            .unwrap()
            .push(format!("revoke:{person_id}:{invitation_id}:{key}"));
        if self.invitation_write_hangs {
            return Box::pin(std::future::pending());
        }
        Box::pin(async move {
            Err(AdminError::Unavailable(
                "invitation revoke outcome unknown".into(),
            ))
        })
    }

    fn get_technology_workspace<'a>(&'a self) -> Fut<'a, TechnologyWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.technology.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "technology workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_technology_organization<'a>(
        &'a self,
    ) -> Fut<'a, TechnologyOrganizationWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.organization.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "technology organization read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_operations_workspace<'a>(&'a self) -> Fut<'a, OperationsWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.operations.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "platform operations are not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_directory_work<'a>(&'a self) -> Fut<'a, DirectoryWork> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.directory_work.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "directory work read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn recover_dead_letter<'a>(
        &'a self,
        draft: &'a RecoverDeadLetterDraft,
        key: &'a str,
    ) -> Fut<'a, RecoverDeadLetterResult> {
        self.recover_writes.lock().unwrap().push(format!(
            "{}:{}:{}:{}:{}:{}",
            draft.holding_id,
            draft.event_id,
            draft.expected_attempts,
            draft.expected_last_error.as_deref().unwrap_or_default(),
            draft.reason,
            key
        ));
        let draft = draft.clone();
        Box::pin(async move {
            Ok(RecoverDeadLetterResult {
                event_id: draft.event_id.clone(),
                holding_id: draft.holding_id.clone(),
                status: "queued".to_owned(),
                previous_attempts: draft.expected_attempts,
                previous_error: draft.expected_last_error.clone(),
                recovered_at: 1730004000000,
            })
        })
    }

    fn run_holding_migration<'a>(
        &'a self,
        draft: &'a RunMigrationDraft,
        key: &'a str,
    ) -> Fut<'a, RunMigrationResult> {
        self.migration_writes.lock().unwrap().push(format!(
            "{}:{}:{}",
            draft.holding_id, draft.reason, key
        ));
        let holding_id = draft.holding_id.clone();
        Box::pin(async move {
            Ok(RunMigrationResult {
                run_id: "run-syn-1".to_owned(),
                holding_id,
                track: "holding-write".to_owned(),
                status: "succeeded".to_owned(),
                applied_before: 7,
                applied_after: 8,
                pending: Vec::new(),
                finished_at: 1730004000000,
            })
        })
    }

    fn get_readiness_workspace<'a>(&'a self) -> Fut<'a, ReadinessWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.readiness.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "business readiness is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let fail = self.fail.clone();
        let access = self.access.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(access),
            }
        })
    }

    fn change_session<'a>(
        &'a self,
        id: &'a str,
        action: SessionAction,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, SessionChange> {
        self.session_writes.lock().unwrap().push(format!(
            "{id}:{}:{expected_version}:{reason}:{key}",
            action.as_str()
        ));
        Box::pin(async move {
            Ok(SessionChange {
                id: id.to_owned(),
                action,
                version: expected_version + 1,
            })
        })
    }

    fn change_assignment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, AssignmentChange> {
        self.assignment_writes
            .lock()
            .unwrap()
            .push(format!("{id}:{expected_version}:{reason}:{key}"));
        Box::pin(async move {
            Ok(AssignmentChange {
                id: id.to_owned(),
                status: "revoked".to_owned(),
                version: expected_version + 1,
            })
        })
    }

    fn revoke_iam_assignment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, IamChange> {
        self.iam_assignment_writes
            .lock()
            .unwrap()
            .push(format!("{id}:{expected_version}:{reason}:{key}"));
        Box::pin(async move {
            Ok(IamChange {
                id: id.to_owned(),
                status: "revoked".to_owned(),
                version: expected_version + 1,
            })
        })
    }

    fn get_brand_workspace<'a>(&'a self) -> Fut<'a, BrandWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        if let Some(error) = self.detail_fail.clone() {
            return Box::pin(async move { Err(error) });
        }
        let fail = self.fail.clone();
        let found = self.brand.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "brand identity workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }

    fn get_billing_workspace<'a>(&'a self) -> Fut<'a, BillingWorkspace> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        let found = self.billing.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(page) => Ok(page),
                None => Err(AdminError::Unavailable(
                    "billing workspace read is not available in this workspace.".into(),
                )),
            }
        })
    }
}

#[test]
fn evidence_workspace_renders_invocations_and_sessions() {
    let rendered = render(evidence_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Agent evidence");
    assert_has(&rendered, "acme");
    assert_has(&rendered, "Invocations");
    assert_has(&rendered, "ai-1");
    assert_has(&rendered, "succeeded · v1");
    assert_has(&rendered, "165 tok");
    assert_has(&rendered, "Sessions");
    assert_has(&rendered, "s-1");
    assert_has(&rendered, "active · u1");
    assert!(rendered.tags.iter().any(|tag| tag == "li"));
}

#[test]
fn evidence_workspace_empty_shows_empty_states() {
    let rendered = render(evidence_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Agent evidence");
    assert_has(&rendered, "No invocations in this workspace.");
    assert_has(&rendered, "No sessions in this workspace.");
    assert_lacks(&rendered, "165 tok");
    assert_lacks(&rendered, "ai-1");
}

#[test]
fn evidence_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        evidence_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "165 tok");
    assert_lacks(&rendered, "Invocations");
}

#[test]
fn evidence_workspace_pending_shows_loading() {
    let rendered = render(evidence_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Agent evidence");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Invocations");
    assert_lacks(&rendered, "165 tok");
}

#[test]
fn evidence_workspace_navigation_denied_and_stale_clear_sensitive_state() {
    let mut live = Live::start(evidence_root, Fake::sample(), "");
    assert!(live.showing("View"));
    assert!(live.showing("165 tok"));
    assert!(live.showing("ai-1"));
    assert!(live.showing("s-1"));
    assert!(!live.showing("Back to Agent evidence"));
    assert!(!live.showing("No permission"));
    live.click_view("ai-1");
    assert!(live.showing("Back to Agent evidence"));
    assert!(live.showing("Agent invocation"));
    assert!(live.showing("t-1"));
    assert!(live.showing("165 tok"));
    assert!(!live.showing("Invocations"));
    live.click("Back to Agent evidence");
    assert!(live.showing("Invocations"));
    assert!(live.showing("View"));
    assert!(!live.showing("Agent invocation"));

    let denied = render(
        evidence_root,
        props(Fake::failing(AdminError::Forbidden), ""),
    );
    assert_has(&denied, "No permission");
    assert_has(
        &denied,
        "You don't have permission to do this in this workspace.",
    );
    assert_lacks(&denied, "View");
    assert_lacks(&denied, "165 tok");
    assert_lacks(&denied, "Invocations");
    assert_lacks(&denied, "Back to Agent evidence");

    let stale = render(
        evidence_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&stale, "Sign-in required");
    assert_has(&stale, "session has expired");
    assert_lacks(&stale, "View");
    assert_lacks(&stale, "165 tok");
    assert_lacks(&stale, "Invocations");
}

#[test]
fn invocation_record_renders_detail() {
    let rendered = render(invocation_root, props(Fake::sample(), "ai-1"));
    assert_has(&rendered, "Agent invocation");
    assert_has(&rendered, "Outcome");
    assert_has(&rendered, "succeeded");
    assert_has(&rendered, "Session");
    assert_has(&rendered, "s-1");
    assert_has(&rendered, "Turn");
    assert_has(&rendered, "t-1");
    assert_has(&rendered, "Agent version");
    assert_has(&rendered, "v1");
    assert_has(&rendered, "165 tok");
    assert!(rendered.tags.iter().any(|tag| tag == "dl"));
}

#[test]
fn invocation_record_scoped_miss_shows_owner_index() {
    let rendered = render(invocation_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent evidence");
    assert_has(&rendered, "Invocations");
    assert_lacks(&rendered, "Agent invocation not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "t-1");
}

#[test]
fn invocation_record_unauthorized_shows_sign_in() {
    let rendered = render(
        invocation_root,
        props(Fake::failing(AdminError::Unauthorized), "ai-1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "165 tok");
}

#[test]
fn session_record_renders_detail_and_actions() {
    let rendered = render(session_root, props(Fake::sample(), "s-1"));
    assert_has(&rendered, "Agent session");
    assert_has(&rendered, "Status");
    assert_has(&rendered, "active");
    assert_has(&rendered, "Conversation");
    assert_has(&rendered, "conv-1");
    assert_has(&rendered, "Generation");
    assert_has(&rendered, "Reason");
    assert_has(&rendered, "Place legal hold");
    assert_has(&rendered, "Release hold");
    assert_has(&rendered, "Expire session");
    assert_has(&rendered, "does not have a legal hold to release");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn session_record_view_only_shows_permission_note() {
    let rendered = render(session_root, props(Fake::view_only(), "s-1"));
    assert_has(&rendered, "Agent session");
    assert_has(&rendered, "conv-1");
    assert_has(&rendered, "Your role can view sessions but cannot change them");
    assert_has(&rendered, "Place legal hold");
}

#[test]
fn session_record_scoped_miss_shows_owner_index() {
    let rendered = render(session_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent evidence");
    assert_lacks(&rendered, "Agent session not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Place legal hold");
}

#[test]
fn session_record_forbidden_shows_owner_index() {
    let mut fake = Fake::sample();
    fake.detail_fail = Some(AdminError::Forbidden);
    let rendered = render(session_root, props(fake, "s-1"));
    assert_has(&rendered, "Agent evidence");
    assert_lacks(&rendered, "No permission");
    assert_lacks(&rendered, "Place legal hold");
}

#[test]
fn session_record_forbidden_shows_no_permission() {
    let rendered = render(
        session_root,
        props(Fake::failing(AdminError::Forbidden), "s-1"),
    );
    assert_has(&rendered, "No permission");
    assert_has(&rendered, "You don't have permission to do this in this workspace.");
    assert_lacks(&rendered, "Place legal hold");
}

#[test]
fn session_record_pending_shows_loading() {
    let rendered = render(session_root, props(Fake::hanging(), "s-1"));
    assert_has(&rendered, "Agent session");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Place legal hold");
}

#[test]
fn pool_record_renders_detail_and_actions() {
    let rendered = render(pool_root, props(Fake::sample(), "pool-1"));
    assert_has(&rendered, "Agent pool");
    assert_has(&rendered, "Support agents");
    assert_has(&rendered, "Status");
    assert_has(&rendered, "active");
    assert_has(&rendered, "Pool members");
    assert_has(&rendered, "Retire pool");
    assert_has(&rendered, "Replace members");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn pool_record_scoped_miss_shows_owner_index() {
    let rendered = render(pool_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent governance");
    assert_lacks(&rendered, "Agent pool not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Retire pool");
}

#[test]
fn pool_record_denied_and_stale_suppress_actions() {
    let ok = render(pool_root, props(Fake::sample(), "pool-1"));
    assert_has(&ok, "Support agents");
    assert_has(&ok, "Retire pool");
    assert_has(&ok, "Replace members");
    assert_lacks(&ok, "cannot change them");

    let denied = render(
        pool_root,
        props(Fake::failing(AdminError::Forbidden), "pool-1"),
    );
    assert_has(&denied, "No permission");
    assert_has(
        &denied,
        "You don't have permission to do this in this workspace.",
    );
    assert_lacks(&denied, "Retire pool");
    assert_lacks(&denied, "Replace members");
    assert_lacks(&denied, "Support agents");

    let stale = render(
        pool_root,
        props(Fake::failing(AdminError::Unauthorized), "pool-1"),
    );
    assert_has(&stale, "Sign-in required");
    assert_has(&stale, "session has expired");
    assert_lacks(&stale, "Retire pool");
    assert_lacks(&stale, "Replace members");
    assert_lacks(&stale, "Support agents");

    let view = render(pool_root, props(Fake::view_only(), "pool-1"));
    assert_has(&view, "Support agents");
    assert_has(
        &view,
        "Your role can view agent pools but cannot change them",
    );
    assert_has(&view, "ai.manage permission");
}

#[test]
fn pool_record_section_overview_renders_pool_and_wrong_id_shows_owner_index() {
    let rendered = render(
        pool_section_root,
        section_props(Fake::sample(), "pool-1", "overview"),
    );
    assert_has(&rendered, "Agent pool");
    assert_has(&rendered, "Support agents");
    assert_has(&rendered, "Status");
    assert_has(&rendered, "active");
    assert_has(&rendered, "Pool members");
    assert_has(&rendered, "Retire pool");
    assert_has(&rendered, "Replace members");
    assert_lacks(&rendered, "Agent pool not found");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    let wrong = render(
        pool_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&wrong, "Agent governance");
    assert_has(&wrong, "Agent pools");
    assert_lacks(&wrong, "Agent pool not found");
    assert_lacks(&wrong, "That record was not found.");
    assert_lacks(&wrong, "Retire pool");
    assert_lacks(&wrong, "Replace members");
}

#[test]
fn pool_record_section_denied_hides_existing_pool() {
    let rendered = render(
        pool_section_root,
        section_props(Fake::sample(), "pool-1", "history"),
    );
    assert_has(&rendered, "Agent pool not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Support agents");
    assert_lacks(&rendered, "Retire pool");
    assert_lacks(&rendered, "Replace members");
    assert_lacks(&rendered, "Loading…");
    let blank = render(
        pool_section_root,
        section_props(Fake::sample(), "", "overview"),
    );
    assert_has(&blank, "Agent pool not found");
    assert_lacks(&blank, "Support agents");
    assert_lacks(&blank, "Retire pool");
}

#[test]
fn assignment_record_renders_detail_and_revoke() {
    let rendered = render(assignment_root, props(Fake::sample(), "asg-1"));
    assert_has(&rendered, "Agent assignment");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "Scope");
    assert_has(&rendered, "/finance/invoices");
    assert_has(&rendered, "Revoke assignment");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn assignment_record_scoped_miss_shows_owner_index() {
    let rendered = render(assignment_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent governance");
    assert_lacks(&rendered, "Agent assignment not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Revoke assignment");
}

#[test]
fn assignment_record_denied_and_stale_suppress_revoke() {
    let ok = render(assignment_root, props(Fake::sample(), "asg-1"));
    assert_has(&ok, "/finance/invoices");
    assert_has(&ok, "Revoke assignment");
    assert_lacks(&ok, "Assignment changes need the ai.manage permission");

    let denied = render(
        assignment_root,
        props(Fake::failing(AdminError::Forbidden), "asg-1"),
    );
    assert_has(&denied, "No permission");
    assert_has(
        &denied,
        "You don't have permission to do this in this workspace.",
    );
    assert_lacks(&denied, "Revoke assignment");
    assert_lacks(&denied, "/finance/invoices");
    assert_lacks(&denied, "Desk assistant");

    let stale = render(
        assignment_root,
        props(Fake::failing(AdminError::Unauthorized), "asg-1"),
    );
    assert_has(&stale, "Sign-in required");
    assert_has(&stale, "session has expired");
    assert_lacks(&stale, "Revoke assignment");
    assert_lacks(&stale, "/finance/invoices");

    let view = render(assignment_root, props(Fake::view_only(), "asg-1"));
    assert_has(&view, "/finance/invoices");
    assert_has(
        &view,
        "Your role can view agent assignments but cannot change them",
    );
    assert_has(&view, "ai.manage permission");
}

#[test]
fn assignment_record_section_overview_renders_assignment() {
    let rendered = render(
        assignment_section_root,
        section_props(Fake::sample(), "asg-1", "overview"),
    );
    assert_has(&rendered, "Agent assignment");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "/finance/invoices");
    assert_has(&rendered, "Revoke assignment");
    assert_lacks(&rendered, "Agent assignment not found");
}

#[test]
fn assignment_record_section_invalid_hides_existing_assignment() {
    let rendered = render(
        assignment_section_root,
        section_props(Fake::sample(), "asg-1", "history"),
    );
    assert_has(&rendered, "Agent assignment not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "/finance/invoices");
    assert_lacks(&rendered, "Revoke assignment");
    assert_lacks(&rendered, "Loading…");
    let empty = render(
        assignment_section_root,
        section_props(Fake::sample(), "asg-1", ""),
    );
    assert_has(&empty, "/finance/invoices");
    assert_has(&empty, "Revoke assignment");
    assert_lacks(&empty, "Agent assignment not found");
}

#[test]
fn assignment_record_section_overview_wrong_id_shows_owner_index() {
    let rendered = render(
        assignment_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&rendered, "Agent governance");
    assert_lacks(&rendered, "Agent assignment not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Revoke assignment");
}

#[derive(Clone)]
struct AssignmentGet {
    body: String,
    urls: Arc<Mutex<Vec<String>>>,
}

impl Transport for AssignmentGet {
    fn get(
        &self,
        url: &str,
        _headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.urls.lock().unwrap().push(url.to_owned());
        Ok(TransportResponse {
            status: 200,
            body: self.body.clone(),
        })
    }

    fn post(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("post is not used by assignment governance read".to_owned())
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by assignment governance read".to_owned())
    }
}

fn assignment_body(company: &str) -> String {
    const BODY: &str = r##"{"data":{"agents":[],"pools":[],"assignments":[{"id":"asg-1","company_id":"__COMPANY__","agent_version_id":"ver-1","version_number":3,"agent_name":"Desk assistant","pool_id":null,"user_id":"u1","scope_path":"/finance/invoices","status":"active","created_by":"u1","revoked_by":null,"version":1,"created_at":1730000000000,"updated_at":1730001000000}],"versions":[]}}"##;
    BODY.replace("__COMPANY__", company)
}

fn assignment_http_props(body: String, urls: Arc<Mutex<Vec<String>>>) -> RootProps {
    let transport = AssignmentGet { body, urls };
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "acme", Vec::new(), transport)
        .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("assignment context"));
    RootProps {
        port: Port(Arc::new(port)),
        holding_slug: "acme".to_owned(),
        id: "asg-1".to_owned(),
    }
}

#[test]
fn assignment_record_http_wrong_company_rejected_and_hides_detail() {
    let allowed_urls = Arc::new(Mutex::new(Vec::new()));
    let allowed = render(
        assignment_root,
        assignment_http_props(assignment_body("co1"), allowed_urls.clone()),
    );
    assert_has(&allowed, "Agent assignment");
    assert_has(&allowed, "Desk assistant");
    assert_has(&allowed, "/finance/invoices");
    assert_lacks(&allowed, "company mismatch in agent governance workspace");
    let allowed_urls = allowed_urls.lock().unwrap();
    assert!(!allowed_urls.is_empty());
    assert!(allowed_urls
        .iter()
        .all(|url| url == "http://127.0.0.1:4100/api/v1/holdings/acme/agents"));
    drop(allowed_urls);

    let wrong_urls = Arc::new(Mutex::new(Vec::new()));
    let wrong = render(
        assignment_root,
        assignment_http_props(assignment_body("co2"), wrong_urls.clone()),
    );
    assert_has(&wrong, "company mismatch in agent governance workspace");
    assert_lacks(&wrong, "Desk assistant");
    assert_lacks(&wrong, "/finance/invoices");
    assert_lacks(&wrong, "Revoke assignment");
    let wrong_urls = wrong_urls.lock().unwrap();
    assert!(!wrong_urls.is_empty());
    assert!(wrong_urls
        .iter()
        .all(|url| url == "http://127.0.0.1:4100/api/v1/holdings/acme/agents"));
}

#[test]
fn version_record_renders_detail_and_actions() {
    let rendered = render(version_root, props(Fake::sample(), "ver-1"));
    assert_has(&rendered, "Agent version");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "v3");
    assert_has(&rendered, "approved");
    assert_has(&rendered, "Approve version");
    assert_has(&rendered, "Reject version");
    assert_has(&rendered, "Retire version");
    assert_has(&rendered, "Only a draft agent version can be approved.");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn version_record_scoped_miss_shows_owner_index() {
    let rendered = render(version_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent governance");
    assert_lacks(&rendered, "Agent version not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Approve version");
}

#[test]
fn version_record_denied_and_stale_suppress_actions() {
    let ok = render(version_root, props(Fake::sample(), "ver-1"));
    assert_has(&ok, "Desk assistant");
    assert_has(&ok, "Approve version");
    assert_lacks(&ok, "cannot change them");

    let denied = render(
        version_root,
        props(Fake::failing(AdminError::Forbidden), "ver-1"),
    );
    assert_has(&denied, "No permission");
    assert_has(
        &denied,
        "You don't have permission to do this in this workspace.",
    );
    assert_lacks(&denied, "Approve version");
    assert_lacks(&denied, "Reject version");
    assert_lacks(&denied, "Desk assistant");

    let stale = render(
        version_root,
        props(Fake::failing(AdminError::Unauthorized), "ver-1"),
    );
    assert_has(&stale, "Sign-in required");
    assert_has(&stale, "session has expired");
    assert_lacks(&stale, "Approve version");
    assert_lacks(&stale, "Desk assistant");

    let view = render(version_root, props(Fake::view_only(), "ver-1"));
    assert_has(&view, "Desk assistant");
    assert_has(
        &view,
        "Your role can view agent versions but cannot change them",
    );
    assert_has(&view, "ai.manage permission");
}

#[test]
fn agent_record_renders_detail_and_actions() {
    let rendered = render(agent_root, props(Fake::sample(), "agent-1"));
    assert_has(&rendered, "Agent");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "Answer invoice questions");
    assert_has(&rendered, "draft");
    assert_has(&rendered, "Approve agent");
    assert_has(&rendered, "Reject agent");
    assert_has(&rendered, "Retire agent");
    assert_has(&rendered, "Only an approved agent can be retired.");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn agent_record_scoped_miss_shows_owner_index() {
    let rendered = render(agent_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Agent governance");
    assert_lacks(&rendered, "Agent not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Approve agent");
}

#[test]
fn governance_workspace_renders_lists_and_create_form() {
    let rendered = render(governance_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Agent governance");
    assert_has(&rendered, "Agents");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "draft · agent-1");
    assert_has(&rendered, "Agent pools");
    assert_has(&rendered, "Support agents");
    assert_has(&rendered, "active · pool-1");
    assert_has(&rendered, "Agent assignments");
    assert_has(&rendered, "active · /finance/invoices");
    assert_has(&rendered, "Agent versions");
    assert_has(&rendered, "approved · v3");
    assert_has(&rendered, "New agent");
    assert_has(&rendered, "Name");
    assert_has(&rendered, "Purpose");
    assert_has(&rendered, "Create agent");
    assert_has(&rendered, "New agent pool");
    assert_has(&rendered, "Pool name");
    assert_has(&rendered, "Member user ids");
    assert_has(&rendered, "Create pool");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn governance_workspace_empty_shows_empty_states() {
    let rendered = render(governance_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Agent governance");
    assert_has(&rendered, "No agents in this workspace.");
    assert_has(&rendered, "No agent pools in this workspace.");
    assert_has(&rendered, "No agent assignments in this workspace.");
    assert_has(&rendered, "No agent versions in this workspace.");
    assert_has(&rendered, "New agent");
    assert_lacks(&rendered, "Desk assistant");
}

#[test]
fn governance_workspace_view_only_shows_create_note() {
    let rendered = render(governance_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Agent governance");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "Agent creation needs the ai.manage permission.");
    assert_has(&rendered, "Create agent");
    assert_has(&rendered, "Pool creation needs the ai.manage permission.");
    assert_has(&rendered, "Create pool");
}

#[test]
fn governance_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        governance_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "New agent");
    assert_lacks(&rendered, "Desk assistant");
}

#[test]
fn governance_workspace_pending_shows_loading() {
    let rendered = render(governance_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Agent governance");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "New agent");
}

#[test]
fn governance_workspace_navigation_denied_and_stale_clear_sensitive_state() {
    let mut live = Live::start(governance_root, Fake::sample(), "");
    assert!(live.showing("View"));
    assert!(live.showing("Support agents"));
    assert!(live.showing("Desk assistant"));
    assert!(!live.showing("Back to Agent governance"));
    assert!(!live.showing("No permission"));
    live.click_view("pool-1");
    assert!(live.showing("Back to Agent governance"));
    assert!(live.showing("Retire pool"));
    assert!(live.showing("Support agents"));
    assert!(!live.showing("New agent"));
    live.click("Back to Agent governance");
    assert!(live.showing("Agent governance"));
    assert!(live.showing("New agent"));
    assert!(live.showing("View"));
    assert!(!live.showing("Retire pool"));

    let denied = render(
        governance_root,
        props(Fake::failing(AdminError::Forbidden), ""),
    );
    assert_has(&denied, "No permission");
    assert_has(
        &denied,
        "You don't have permission to do this in this workspace.",
    );
    assert_lacks(&denied, "View");
    assert_lacks(&denied, "Support agents");
    assert_lacks(&denied, "Desk assistant");
    assert_lacks(&denied, "New agent");
    assert_lacks(&denied, "Back to Agent governance");

    let stale = render(
        governance_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&stale, "Sign-in required");
    assert_has(&stale, "session has expired");
    assert_lacks(&stale, "View");
    assert_lacks(&stale, "Support agents");
    assert_lacks(&stale, "New agent");
}

#[test]
fn assignment_overlay_escape_dismisses_and_refreshes_list() {
    let mut fake = Fake::sample();
    let reads = fake.governance_reads.clone();
    let writes = fake.assignment_writes.clone();
    let mut live = Live::start(governance_root, fake, "");
    assert!(live.showing("Agent assignments"));
    assert!(live.showing("active · /finance/invoices"));
    assert!(overlay_id(&live.tree).is_none());
    live.click_view("/finance/invoices");
    assert!(live.showing("Agent assignments"));
    assert!(live.showing("Revoke assignment"));
    assert!(overlay_id(&live.tree).is_some());
    assert!(esc_ready(&live.tree, "/finance/invoices"));
    live.fill("ad-assignment-reason", "revoke assignment via escape");
    live.click("Revoke assignment");
    assert!(live.showing("Assignment revoked saved — version 2."));
    assert_eq!(writes.lock().unwrap().len(), 1);
    assert!(writes.lock().unwrap()[0].starts_with("asg-1:1:revoke assignment via escape:"));
    let before = *reads.lock().unwrap();
    live.escape_overlay();
    assert!(overlay_id(&live.tree).is_none());
    assert!(!live.showing("Revoke assignment"));
    assert!(!live.showing("Assignment revoked saved"));
    assert!(live.showing("Agent assignments"));
    assert!(live.showing("active · /finance/invoices"));
    assert!(live.showing("New agent"));
    assert!(view_idx(&live.tree, "/finance/invoices").is_some());
    assert!(*reads.lock().unwrap() > before);
    assert_eq!(writes.lock().unwrap().len(), 1);

    let stale = Live::start(
        governance_root,
        Fake::failing(AdminError::Unauthorized),
        "",
    );
    assert!(overlay_id(&stale.tree).is_none());
    assert!(view_idx(&stale.tree, "/finance/invoices").is_none());
    assert!(stale.showing("Sign-in required"));
    assert!(!stale.showing("Agent assignments"));
    assert!(!stale.showing("/finance/invoices"));
    assert!(!stale.showing("Revoke assignment"));
}

#[test]
fn assignment_drawer_escape_without_write_dismisses_and_refreshes_list() {
    let mut fake = Fake::sample();
    let reads = fake.governance_reads.clone();
    let writes = fake.assignment_writes.clone();
    let mut live = Live::start(governance_root, fake, "");
    assert!(live.showing("active · /finance/invoices"));
    assert!(overlay_id(&live.tree).is_none());
    live.click_view("/finance/invoices");
    assert!(overlay_id(&live.tree).is_some());
    assert!(live.showing("Revoke assignment"));
    assert!(esc_ready(&live.tree, "/finance/invoices"));
    live.fill("ad-assignment-reason", "discard assignment draft");
    live.press_overlay(
        dioxus::html::Key::Named(dioxus::html::NamedKey::Enter),
        dioxus::html::Code::Enter,
    );
    assert!(overlay_id(&live.tree).is_some());
    assert!(live.showing("Revoke assignment"));
    let before = *reads.lock().unwrap();
    live.escape_overlay();
    assert!(overlay_id(&live.tree).is_none());
    assert!(!live.showing("Revoke assignment"));
    assert!(live.showing("Agent assignments"));
    assert!(live.showing("active · /finance/invoices"));
    assert!(live.showing("New agent"));
    assert!(view_idx(&live.tree, "/finance/invoices").is_some());
    assert!(*reads.lock().unwrap() > before);
    assert_eq!(writes.lock().unwrap().len(), 0);
    live.click_view("/finance/invoices");
    assert!(overlay_id(&live.tree).is_some());
    assert!(live.showing("Revoke assignment"));
    live.escape_overlay();
    assert!(overlay_id(&live.tree).is_none());
    assert!(!live.showing("Revoke assignment"));
    assert!(live.showing("New agent"));
    assert_eq!(writes.lock().unwrap().len(), 0);
}

#[test]
fn assignment_drawer_view_only_rejects_revoke_write_and_escape_dismisses() {
    let mut fake = Fake::view_only();
    let writes = fake.assignment_writes.clone();
    let mut live = Live::start(governance_root, fake, "");
    live.click_view("/finance/invoices");
    assert!(overlay_id(&live.tree).is_some());
    assert!(live.showing("Revoke assignment"));
    assert!(live.showing("Your role can view agent assignments but cannot change them"));
    assert!(live.showing("ai.manage permission"));
    live.fill("ad-assignment-reason", "revoke inaccessible assignment");
    live.click("Revoke assignment");
    assert_eq!(writes.lock().unwrap().len(), 0);
    assert!(!live.showing("saved — version"));
    assert!(overlay_id(&live.tree).is_some());
    assert!(live.showing("Revoke assignment"));
    live.escape_overlay();
    assert!(overlay_id(&live.tree).is_none());
    assert!(!live.showing("Revoke assignment"));
    assert!(live.showing("active · /finance/invoices"));
    assert!(live.showing("New agent"));
    assert_eq!(writes.lock().unwrap().len(), 0);
}

#[test]
fn assignment_drawer_denied_workspace_hides_assignment_row() {
    let mut denied_fake = Fake::failing(AdminError::Forbidden);
    let denied_writes = denied_fake.assignment_writes.clone();
    let denied = Live::start(governance_root, denied_fake, "");
    assert!(denied.showing("No permission"));
    assert!(denied.showing("You don't have permission to do this in this workspace."));
    assert!(overlay_id(&denied.tree).is_none());
    assert!(view_idx(&denied.tree, "/finance/invoices").is_none());
    assert!(!denied.showing("Agent assignments"));
    assert!(!denied.showing("/finance/invoices"));
    assert!(!denied.showing("Desk assistant"));
    assert!(!denied.showing("Revoke assignment"));
    assert_eq!(denied_writes.lock().unwrap().len(), 0);

    let mut stale_fake = Fake::failing(AdminError::Unauthorized);
    let stale_writes = stale_fake.assignment_writes.clone();
    let stale = Live::start(governance_root, stale_fake, "");
    assert!(stale.showing("Sign-in required"));
    assert!(stale.showing("session has expired"));
    assert!(overlay_id(&stale.tree).is_none());
    assert!(view_idx(&stale.tree, "/finance/invoices").is_none());
    assert!(!stale.showing("Agent assignments"));
    assert!(!stale.showing("/finance/invoices"));
    assert!(!stale.showing("Desk assistant"));
    assert!(!stale.showing("Revoke assignment"));
    assert_eq!(stale_writes.lock().unwrap().len(), 0);
}

#[test]
fn iam_assignment_record_renders_detail_and_revoke() {
    let rendered = render(iam_assignment_root, props(Fake::sample(), "iam-asg-1"));
    assert_has(&rendered, "IAM assignment");
    assert_has(&rendered, "u-target");
    assert_has(&rendered, "employee");
    assert_has(&rendered, "branch · branch-9");
    assert_has(&rendered, "Revoke assignment");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn iam_assignment_record_view_only_shows_permission_note() {
    let rendered = render(iam_assignment_root, props(Fake::view_only(), "iam-asg-1"));
    assert_has(&rendered, "IAM assignment");
    assert_has(&rendered, "iam.manage permission");
    assert_has(&rendered, "Revoke assignment");
}

#[test]
fn iam_assignment_record_scoped_miss_shows_owner_index() {
    let rendered = render(iam_assignment_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "IAM assignments");
    assert_lacks(&rendered, "IAM assignment not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Revoke assignment");
}

#[test]
fn iam_assignment_record_section_overview_renders_assignment() {
    let rendered = render(
        iam_assignment_section_root,
        section_props(Fake::sample(), "iam-asg-1", "overview"),
    );
    assert_has(&rendered, "IAM assignment");
    assert_has(&rendered, "u-target");
    assert_has(&rendered, "employee");
    assert_has(&rendered, "branch · branch-9");
    assert_has(&rendered, "Revoke assignment");
    assert_lacks(&rendered, "IAM assignment not found");
}

#[test]
fn iam_assignment_record_section_denied_hides_existing_assignment() {
    let rendered = render(
        iam_assignment_section_root,
        section_props(Fake::sample(), "iam-asg-1", "history"),
    );
    assert_has(&rendered, "IAM assignment not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "u-target");
    assert_lacks(&rendered, "branch · branch-9");
    assert_lacks(&rendered, "Revoke assignment");
    assert_lacks(&rendered, "Loading…");
    let empty = render(
        iam_assignment_section_root,
        section_props(Fake::sample(), "iam-asg-1", ""),
    );
    assert_has(&empty, "IAM assignment not found");
    assert_lacks(&empty, "u-target");
    assert_lacks(&empty, "Revoke assignment");
}

#[test]
fn iam_assignment_record_section_overview_wrong_id_shows_owner_index() {
    let rendered = render(
        iam_assignment_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&rendered, "IAM assignments");
    assert_lacks(&rendered, "IAM assignment not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Revoke assignment");
}

#[test]
fn iam_workspace_renders_assignments_and_roles() {
    let rendered = render(iam_workspace_root, props(Fake::sample(), ""));
    assert_has(&rendered, "IAM assignments");
    assert_has(&rendered, "Assignments");
    assert_has(&rendered, "employee");
    assert_has(&rendered, "active · u-target");
    assert_has(&rendered, "Roles");
    assert_has(&rendered, "Employee");
    assert_has(&rendered, "active · employee");
}

#[test]
fn iam_workspace_empty_shows_empty_states() {
    let rendered = render(iam_workspace_root, props(Fake::empty(), ""));
    assert_has(&rendered, "IAM assignments");
    assert_has(&rendered, "No IAM assignments in this workspace.");
    assert_has(&rendered, "No IAM roles in this workspace.");
    assert_has(&rendered, "No users in this workspace.");
    assert_has(&rendered, "Suspend user");
}

#[test]
fn iam_workspace_unauthorized_shows_sign_in_and_hides_roles() {
    let rendered = render(
        iam_workspace_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Employee");
    assert_lacks(&rendered, "active · employee");
    assert_lacks(&rendered, "Save role");
}

#[test]
fn iam_workspace_pending_shows_loading_and_hides_roles() {
    let rendered = render(iam_workspace_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Employee");
    assert_lacks(&rendered, "Save role");
}

#[test]
fn iam_workspace_forbidden_hides_roles_and_forms() {
    let rendered = render(
        iam_workspace_root,
        props(Fake::failing(AdminError::Forbidden), ""),
    );
    assert_has(&rendered, "No permission");
    assert_lacks(&rendered, "Employee");
    assert_lacks(&rendered, "active · employee");
    assert_lacks(&rendered, "Save role");
    assert_lacks(&rendered, "Save role for review");
}

fn iam_platform_admin() -> Fake {
    let mut fake = Fake::sample();
    fake.access.role = Some("platform_admin".to_owned());
    fake
}

#[test]
fn iam_workspace_platform_admin_renders_user_access_form() {
    let rendered = render(iam_workspace_root, props(iam_platform_admin(), ""));
    assert_has(&rendered, "Users");
    assert_has(&rendered, "u-target");
    assert_has(&rendered, "1 assignment");
    assert_has(&rendered, "User ID");
    assert_has(&rendered, "Member version");
    assert_has(&rendered, "Suspend user");
    assert_has(&rendered, "Propose restore");
    assert_has(&rendered, "Revoke company sessions");
    assert_lacks(&rendered, "cannot change user access");
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn iam_workspace_shows_automation_boundary_denied_without_permission() {
    let rendered = render(iam_workspace_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Cross-company automation");
    assert_has(&rendered, "automation.cross_company.manage");
    assert_has(&rendered, "Not effective");
    assert_has(&rendered, "is not effective for this role");
    assert_lacks(&rendered, "can manage automatic cross-company actions");
}

#[test]
fn iam_workspace_shows_automation_boundary_granted_with_permission_and_module() {
    let mut fake = Fake::sample();
    fake.access.automation_cross_company_manage = true;
    fake.access.modules = vec!["identity_access".to_owned()];
    fake.access.scope_kind = Some("holding".to_owned());
    fake.access.deployment_edition = Some("enterprise".to_owned());
    let rendered = render(iam_workspace_root, props(fake, ""));
    assert_has(&rendered, "Cross-company automation");
    assert_has(&rendered, "Effective");
    assert_has(&rendered, "Available");
    assert_has(&rendered, "holding");
    assert_has(&rendered, "can manage automatic cross-company actions");
    assert_lacks(&rendered, "is not effective for this role");
}

#[test]
fn iam_workspace_viewer_shows_user_access_note() {
    let rendered = render(iam_workspace_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Users");
    assert_has(&rendered, "cannot change user access");
    assert_has(&rendered, "platform_admin role");
    assert_has(&rendered, "Suspend user");
    assert_has(&rendered, "Revoke company sessions");
}

#[test]
fn iam_workspace_renders_role_and_review_forms() {
    let rendered = render(iam_workspace_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Save role");
    assert_has(&rendered, "Role ID (blank for a new role)");
    assert_has(&rendered, "Role name");
    assert_has(&rendered, "Permissions (comma separated)");
    assert_has(&rendered, "Grantable permissions (comma separated)");
    assert_has(&rendered, "Scopes (holding, branch or department)");
    assert_has(&rendered, "Save role for review");
    assert_has(&rendered, "Decide review");
    assert_has(&rendered, "Review ID");
    assert_has(&rendered, "Approve review");
    assert_has(&rendered, "Reject review");
    assert_lacks(&rendered, "cannot save them");
    assert_lacks(&rendered, "cannot decide reviews");
}

#[test]
fn iam_workspace_viewer_shows_role_and_review_notes() {
    let rendered = render(iam_workspace_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "iam.roles.manage");
    assert_has(&rendered, "cannot save them");
    assert_has(&rendered, "iam.review");
    assert_has(&rendered, "cannot decide reviews");
    assert_has(&rendered, "Save role for review");
    assert_has(&rendered, "Approve review");
}

fn iam_holding_owner() -> Fake {
    let mut fake = Fake::sample();
    fake.access.role = Some("holding_owner".to_owned());
    fake
}

#[test]
fn iam_workspace_owner_renders_account_invitations() {
    let rendered = render(iam_workspace_root, props(iam_holding_owner(), ""));
    assert_has(&rendered, "Account invitations");
    assert_has(&rendered, "person1@example.test");
    assert_has(&rendered, "pending · failed");
    assert_has(&rendered, "pending");
    assert_has(&rendered, "person2@example.test");
    assert_has(&rendered, "accepted");
    assert_has(&rendered, "Retry delivery");
    assert_has(&rendered, "Revoke invitation");
    assert_has(&rendered, "Person ID");
    assert_has(&rendered, "Business role");
    assert_has(&rendered, "Send invitation");
    assert_lacks(&rendered, "Invitations need the holding owner");
    assert_lacks(&rendered, "iam.manage permission");
}

#[test]
fn iam_workspace_owner_without_manage_shows_manage_note() {
    let mut fake = iam_holding_owner();
    fake.access.iam_manage = false;
    let rendered = render(iam_workspace_root, props(fake, ""));
    assert_has(&rendered, "Account invitations");
    assert_has(&rendered, "person1@example.test");
    assert_has(&rendered, "iam.manage permission");
    assert_has(&rendered, "Send invitation");
    assert_lacks(&rendered, "Retry delivery");
    assert_lacks(&rendered, "Revoke invitation");
}

#[test]
fn iam_workspace_viewer_shows_invitation_note() {
    let rendered = render(iam_workspace_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Account invitations");
    assert_has(&rendered, "Invitations need the holding owner");
    assert_lacks(&rendered, "person1@example.test");
    assert_lacks(&rendered, "Send invitation");
    assert_lacks(&rendered, "Retry delivery");
}

#[test]
fn iam_workspace_owner_empty_invitations_shows_empty_state() {
    let mut fake = iam_holding_owner();
    fake.invitations = Vec::new();
    let rendered = render(iam_workspace_root, props(fake, ""));
    assert_has(&rendered, "Account invitations");
    assert_has(&rendered, "No account invitations yet.");
    assert_has(&rendered, "Send invitation");
}

#[test]
fn iam_invitation_retry_while_pending_blocks_second_submit() {
    let mut fake = iam_holding_owner();
    fake.invitation_write_hangs = true;
    let writes = fake.invitation_writes.clone();
    let mut live = Live::start(iam_workspace_root, fake, "");
    assert!(live.showing("Retry delivery"));
    live.click("Retry delivery");
    assert_eq!(writes.lock().unwrap().len(), 1);
    assert!(live.showing("Saving…"));
    live.click("Retry delivery");
    live.click("Revoke invitation");
    let writes = writes.lock().unwrap();
    assert_eq!(writes.len(), 1);
    assert!(writes[0].starts_with("retry:person-1:invite-1:"));
}

#[test]
fn iam_invitation_retry_after_unknown_outcome_reuses_key() {
    let fake = iam_holding_owner();
    let writes = fake.invitation_writes.clone();
    let mut live = Live::start(iam_workspace_root, fake, "");
    live.click("Retry delivery");
    assert!(live.showing("invitation delivery outcome unknown"));
    assert_eq!(writes.lock().unwrap().len(), 1);
    live.click("Retry delivery");
    let writes = writes.lock().unwrap();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0], writes[1]);
}

#[test]
fn technology_workspace_renders_lists_and_form() {
    let rendered = render(technology_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Technology provisioning");
    assert_has(&rendered, "Applied packages");
    assert_has(&rendered, "pkg-standard");
    assert_has(&rendered, "active · position · rev 2 · person-1");
    assert_has(&rendered, "Provisioning operations");
    assert_has(&rendered, "retry");
    assert_has(&rendered, "Resume operations");
    assert_has(&rendered, "Retry operation");
    assert_has(&rendered, "Preview provisioning");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
    assert!(rendered.tags.iter().any(|tag| tag == "select"));
}

#[test]
fn technology_workspace_empty_shows_empty_states() {
    let rendered = render(technology_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Technology provisioning");
    assert_has(&rendered, "No applied packages in this workspace.");
    assert_has(&rendered, "No provisioning operations in this workspace.");
    assert_has(&rendered, "Preview provisioning");
    assert_lacks(&rendered, "Retry operation");
}

#[test]
fn technology_workspace_view_only_shows_permission_note() {
    let rendered = render(technology_root, props(Fake::view_only(), ""));
    assert_has(&rendered, "Technology provisioning");
    assert_has(&rendered, "iam.directory.apply permission");
    assert_has(&rendered, "Preview provisioning");
}

#[test]
fn technology_workspace_pending_shows_loading() {
    let rendered = render(technology_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Technology provisioning");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Preview provisioning");
}

fn directory_authorized() -> Fake {
    let mut fake = Fake::sample();
    fake.access.scope_kind = Some("holding".to_owned());
    fake
}

#[test]
fn directory_work_authorized_renders_rows_without_capability_notes() {
    let rendered = render(directory_work_root, props(directory_authorized(), ""));
    assert_has(&rendered, "Directory work");
    assert_has(&rendered, "account.create");
    assert_has(&rendered, "pending review");
    assert_has(&rendered, "conn-1");
    assert_has(&rendered, "needs access");
    assert_has(&rendered, "review rev-1");
    assert_has(&rendered, "completed");
    assert_has(&rendered, "1 step");
    assert_lacks(&rendered, "iam.directory.apply permission");
    assert_lacks(&rendered, "iam.directory.manage permission");
    assert_lacks(&rendered, "iam.review permission");
    assert_lacks(&rendered, "No directory work is available");
    assert_lacks(&rendered, "cannot view directory work");
}

#[test]
fn directory_work_switch_after_access_loss_clears_stale_rows() {
    let mut live = Live::start_switchable_directory_work(SwitchProps {
        old: Port(Arc::new(directory_authorized())),
        next: Port(Arc::new(Fake::failing(AdminError::Unauthorized))),
        holding_slug: "acme".to_owned(),
        id: String::new(),
    });
    assert!(live.showing("account.create"));
    assert!(live.showing("needs access"));
    live.click("Switch actor");
    assert!(live.showing("Sign-in required"));
    assert!(live.showing("session has expired"));
    assert!(!live.showing("account.create"));
    assert!(!live.showing("needs access"));
    assert!(!live.showing("conn-1"));
    assert!(!live.showing("rev-1"));

    let mut denied = directory_authorized();
    denied.access.iam_read = false;
    let mut live = Live::start_switchable_directory_work(SwitchProps {
        old: Port(Arc::new(directory_authorized())),
        next: Port(Arc::new(denied)),
        holding_slug: "acme".to_owned(),
        id: String::new(),
    });
    assert!(live.showing("account.create"));
    live.click("Switch actor");
    assert!(live.showing("cannot view directory work"));
    assert!(live.showing("iam.read permission"));
    assert!(!live.showing("account.create"));
    assert!(!live.showing("needs access"));
    assert!(!live.showing("conn-1"));
    assert!(!live.showing("rev-1"));
}

fn brand_view_only() -> Fake {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.brand {
        page.can_manage = false;
        page.can_lock = false;
    }
    fake
}

#[test]
fn brand_workspace_renders_lists_and_forms() {
    let rendered = render(brand_workspace_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "Published identity");
    assert_has(&rendered, "Acme Two");
    assert_has(&rendered, "Drafts");
    assert_has(&rendered, "Acme New");
    assert_has(&rendered, "Published versions");
    assert_has(&rendered, "Category protection");
    assert_has(&rendered, "Unlock identity category");
    assert_has(&rendered, "Lock visual category");
    assert_has(&rendered, "Identity history");
    assert_has(&rendered, "brand.identity.save");
    assert_has(&rendered, "Approved logos");
    assert_has(&rendered, "logo-1");
    assert_has(&rendered, "New Brand draft");
    assert_has(&rendered, "Save draft");
    assert_has(&rendered, "Draft version 3 preview");
    assert_has(&rendered, "Draft tagline");
    assert_has(&rendered, "#112233");
    assert_has(&rendered, "Identity preview");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
    assert!(rendered.tags.iter().any(|tag| tag == "select"));
}

#[test]
fn brand_workspace_empty_shows_empty_states() {
    let rendered = render(brand_workspace_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "Using the existing profile");
    assert_has(&rendered, "No Brand drafts in this workspace.");
    assert_has(&rendered, "No published Brand versions in this workspace.");
    assert_has(&rendered, "No Brand category locks in this workspace.");
    assert_has(&rendered, "No approved Brand logos in this workspace.");
}

#[test]
fn brand_workspace_view_only_shows_permission_notes() {
    let rendered = render(brand_workspace_root, props(brand_view_only(), ""));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "organization.manage permission");
    assert_has(&rendered, "company.owner permission");
    assert_has(&rendered, "Save draft");
}

#[test]
fn brand_workspace_view_only_denies_media_and_hides_logos() {
    let rendered = render(brand_workspace_root, props(brand_view_only(), ""));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "cannot open brand media");
    assert_lacks(&rendered, "logo-1");
    assert_lacks(&rendered, "Acme logo");
    assert_lacks(&rendered, "Draft version 3 preview");
    assert_lacks(&rendered, "Draft tagline");
    assert_lacks(&rendered, "#112233");
    assert_lacks(&rendered, "Identity preview");
}

#[test]
fn brand_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        brand_workspace_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Save draft");
}

#[test]
fn brand_workspace_pending_shows_loading() {
    let rendered = render(brand_workspace_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "Loading…");
    assert_lacks(&rendered, "Save draft");
}

#[derive(Clone)]
struct BrandGet {
    body: String,
    urls: Arc<Mutex<Vec<String>>>,
}

impl Transport for BrandGet {
    fn get(
        &self,
        url: &str,
        _headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.urls.lock().unwrap().push(url.to_owned());
        Ok(TransportResponse {
            status: 200,
            body: self.body.clone(),
        })
    }

    fn post(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("post is not used by brand workspace read".to_owned())
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by brand workspace read".to_owned())
    }
}

fn brand_body(company: &str) -> String {
    const IDENTITY: &str = r##"{\"identity\":{\"shortName\":\"Acme\",\"tagline\":\"Approved goods\"},\"visual\":{\"accentColor\":\"#224488\",\"logoPublicationId\":null}}"##;
    const BODY: &str = r##"{"data":{"drafts":[{"id":"bd-1","company_id":"__COMPANY__","based_revision":2,"identity_json":"__IDENTITY__","status":"draft","version":3,"created_by":"u2","updated_by":"u3","created_at":1730000000000,"updated_at":1730001000000}],"versions":[{"id":"bv-1","company_id":"__COMPANY__","revision":1,"identity_json":"__IDENTITY__","draft_id":"bd-0","draft_version":2,"created_by":"u2","published_by":"u9","published_at":1720000000000}],"locks":[],"history":[],"media":[],"active":null,"initial":{"identity":{"shortName":"Acme","tagline":"Approved goods"},"visual":{"accentColor":"#224488","logoPublicationId":null}},"actor_id":"admin-1","can_manage":true,"can_lock":true}}"##;
    BODY.replace("__COMPANY__", company)
        .replace("__IDENTITY__", IDENTITY)
}

fn brand_http_props(body: String, urls: Arc<Mutex<Vec<String>>>) -> RootProps {
    let transport = BrandGet { body, urls };
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "acme", Vec::new(), transport)
        .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("brand context"));
    RootProps {
        port: Port(Arc::new(port)),
        holding_slug: "acme".to_owned(),
        id: String::new(),
    }
}

#[test]
fn brand_workspace_http_wrong_company_rejected_and_hides_identity() {
    let allowed_urls = Arc::new(Mutex::new(Vec::new()));
    let allowed = render(
        brand_workspace_root,
        brand_http_props(brand_body("co1"), allowed_urls.clone()),
    );
    assert_has(&allowed, "Brand identity");
    assert_has(&allowed, "Acme");
    assert_has(&allowed, "Published versions");
    assert_has(&allowed, "Save draft");
    assert_lacks(&allowed, "company mismatch");
    let allowed_urls = allowed_urls.lock().unwrap();
    assert!(!allowed_urls.is_empty());
    assert!(allowed_urls
        .iter()
        .all(|url| url == "http://127.0.0.1:4100/api/v1/holdings/acme/brand"));
    drop(allowed_urls);

    let wrong_urls = Arc::new(Mutex::new(Vec::new()));
    let wrong = render(
        brand_workspace_root,
        brand_http_props(brand_body("co2"), wrong_urls.clone()),
    );
    assert_has(&wrong, "Brand identity");
    assert_has(&wrong, "company mismatch in brand identity workspace");
    assert_lacks(&wrong, "Acme");
    assert_lacks(&wrong, "Published versions");
    assert_lacks(&wrong, "Save draft");
    let wrong_urls = wrong_urls.lock().unwrap();
    assert!(!wrong_urls.is_empty());
    assert!(wrong_urls
        .iter()
        .all(|url| url == "http://127.0.0.1:4100/api/v1/holdings/acme/brand"));
}

#[test]
fn brand_draft_record_renders_detail_and_actions() {
    let rendered = render(brand_draft_root, props(Fake::sample(), "bd-1"));
    assert_has(&rendered, "Brand draft");
    assert_has(&rendered, "Acme New");
    assert_has(&rendered, "Draft tagline");
    assert_has(&rendered, "Save reviewed changes");
    assert_has(&rendered, "Identity preview");
    assert_has(&rendered, "Publish identity");
    assert_has(&rendered, "Cancel draft");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn brand_draft_record_own_draft_shows_independent_note() {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.brand {
        page.actor_id = "u2".to_owned();
    }
    let rendered = render(brand_draft_root, props(fake, "bd-1"));
    assert_has(&rendered, "Brand draft");
    assert_has(&rendered, "A different person must publish this draft");
    assert_has(&rendered, "Cancel draft");
}

#[test]
fn brand_draft_record_view_only_shows_permission_note() {
    let rendered = render(brand_draft_root, props(brand_view_only(), "bd-1"));
    assert_has(&rendered, "Brand draft");
    assert_has(&rendered, "Draft tagline");
    assert_has(&rendered, "organization.manage permission");
    assert_has(&rendered, "Publish identity");
    assert_lacks(&rendered, "Identity preview");
}

#[test]
fn brand_draft_record_scoped_miss_shows_owner_index() {
    let rendered = render(brand_draft_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Brand identity");
    assert_lacks(&rendered, "Brand draft not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Publish identity");
}

#[test]
fn brand_draft_record_forbidden_shows_owner_index() {
    let mut fake = Fake::sample();
    fake.detail_fail = Some(AdminError::Forbidden);
    let rendered = render(brand_draft_root, props(fake, "bd-1"));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "No permission");
    assert_lacks(&rendered, "Publish identity");
    assert_lacks(&rendered, "Save reviewed changes");
    assert_lacks(&rendered, "Acme New");
    assert_lacks(&rendered, "Draft tagline");
}

#[test]
fn brand_draft_record_section_overview_renders_draft() {
    let rendered = render(
        brand_draft_section_root,
        section_props(Fake::sample(), "bd-1", "overview"),
    );
    assert_has(&rendered, "Brand draft");
    assert_has(&rendered, "Acme New");
    assert_has(&rendered, "Draft tagline");
    assert_has(&rendered, "Publish identity");
    assert_lacks(&rendered, "Brand draft not found");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn brand_draft_record_section_denied_hides_existing_draft() {
    let rendered = render(
        brand_draft_section_root,
        section_props(Fake::sample(), "bd-1", "history"),
    );
    assert_has(&rendered, "Brand draft not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Acme New");
    assert_lacks(&rendered, "Publish identity");
    assert_lacks(&rendered, "Loading…");
    let empty = render(
        brand_draft_section_root,
        section_props(Fake::sample(), "bd-1", ""),
    );
    assert_has(&empty, "Brand draft not found");
    assert_lacks(&empty, "Acme New");
    assert_lacks(&empty, "Publish identity");
}

#[test]
fn brand_draft_record_section_overview_wrong_id_shows_owner_index() {
    let rendered = render(
        brand_draft_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&rendered, "Brand identity");
    assert_lacks(&rendered, "Brand draft not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Publish identity");
}

#[test]
fn brand_version_record_renders_detail_and_rollback() {
    let rendered = render(brand_version_root, props(Fake::sample(), "bv-1"));
    assert_has(&rendered, "Brand version");
    assert_has(&rendered, "Acme");
    assert_has(&rendered, "Restore this published version");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn brand_version_record_active_shows_already_published_note() {
    let rendered = render(brand_version_root, props(Fake::sample(), "bv-2"));
    assert_has(&rendered, "Brand version");
    assert_has(&rendered, "already the published identity");
    assert_has(&rendered, "Restore this published version");
}

#[test]
fn brand_version_record_scoped_miss_shows_owner_index() {
    let rendered = render(brand_version_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Brand identity");
    assert_lacks(&rendered, "Brand version not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Restore this published version");
}

#[test]
fn brand_version_record_forbidden_shows_owner_index() {
    let mut fake = Fake::sample();
    fake.detail_fail = Some(AdminError::Forbidden);
    let rendered = render(brand_version_root, props(fake, "bv-1"));
    assert_has(&rendered, "Brand identity");
    assert_has(&rendered, "No permission");
    assert_lacks(&rendered, "Restore this published version");
    assert_lacks(&rendered, "Acme");
}

#[test]
fn brand_version_record_section_overview_renders_version() {
    let rendered = render(
        brand_version_section_root,
        section_props(Fake::sample(), "bv-1", "overview"),
    );
    assert_has(&rendered, "Brand version");
    assert_has(&rendered, "Acme");
    assert_has(&rendered, "Restore this published version");
    assert_lacks(&rendered, "Brand version not found");
}

#[test]
fn brand_version_record_section_denied_hides_existing_version() {
    let rendered = render(
        brand_version_section_root,
        section_props(Fake::sample(), "bv-1", "history"),
    );
    assert_has(&rendered, "Brand version not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Restore this published version");
    assert_lacks(&rendered, "Loading…");
    let empty = render(
        brand_version_section_root,
        section_props(Fake::sample(), "bv-1", ""),
    );
    assert_has(&empty, "Brand version not found");
    assert_has(&empty, "That record was not found.");
    assert_lacks(&empty, "Restore this published version");
}

#[test]
fn brand_version_record_section_overview_wrong_id_shows_owner_index() {
    let rendered = render(
        brand_version_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&rendered, "Brand identity");
    assert_lacks(&rendered, "Brand version not found");
    assert_lacks(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Restore this published version");
}

fn billing_view_only() -> Fake {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.billing {
        page.can_manage = false;
    }
    fake
}

#[test]
fn billing_workspace_renders_lists_and_forms() {
    let rendered = render(billing_workspace_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Billing");
    assert_has(&rendered, "Periods");
    assert_has(&rendered, "2026-11");
    assert_has(&rendered, "hosting");
    assert_has(&rendered, "125.00");
    assert_has(&rendered, "Statements");
    assert_has(&rendered, "224.00");
    assert_has(&rendered, "Record cost");
    assert_has(&rendered, "Save cost review");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn billing_workspace_empty_shows_empty_states() {
    let rendered = render(billing_workspace_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Billing");
    assert_has(&rendered, "not enrolled for Billing yet");
    assert_has(&rendered, "No billing periods in this workspace.");
    assert_has(&rendered, "No billing costs in this workspace.");
    assert_has(&rendered, "Record cost");
}

#[test]
fn billing_workspace_view_only_shows_permission_notes() {
    let rendered = render(billing_workspace_root, props(billing_view_only(), ""));
    assert_has(&rendered, "platform administrator");
    assert_has(&rendered, "Record cost");
}

#[test]
fn billing_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        billing_workspace_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
}

#[test]
fn billing_workspace_pending_shows_loading() {
    let rendered = render(billing_workspace_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Loading…");
}

#[test]
fn billing_cost_record_renders_detail_and_remove() {
    let rendered = render(billing_cost_root, props(Fake::sample(), "bc-1"));
    assert_has(&rendered, "Billing cost");
    assert_has(&rendered, "November hosting");
    assert_has(&rendered, "125.00");
    assert_has(&rendered, "Remove this cost");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn billing_cost_record_issued_shows_frozen_note() {
    let rendered = render(billing_cost_root, props(Fake::sample(), "bc-2"));
    assert_has(&rendered, "Billing cost");
    assert_has(&rendered, "Issued costs cannot be removed.");
    assert_has(&rendered, "Remove this cost");
}

#[test]
fn billing_cost_record_view_only_shows_permission_note() {
    let rendered = render(billing_cost_root, props(billing_view_only(), "bc-1"));
    assert_has(&rendered, "Billing cost");
    assert_has(&rendered, "platform administrator");
    assert_has(&rendered, "Remove this cost");
}

#[test]
fn billing_cost_record_not_found_shows_empty_state() {
    let rendered = render(billing_cost_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Billing cost not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Remove this cost");
}

#[test]
fn billing_cost_record_forbidden_hides_detail() {
    let rendered = render(
        billing_cost_root,
        props(Fake::failing(AdminError::Forbidden), "bc-1"),
    );
    assert_has(&rendered, "No permission");
    assert_has(
        &rendered,
        "You don't have permission to do this in this workspace.",
    );
    assert_lacks(&rendered, "Billing cost not found");
    assert_lacks(&rendered, "November hosting");
    assert_lacks(&rendered, "Hosting correction");
    assert_lacks(&rendered, "125.00");
    assert_lacks(&rendered, "Remove this cost");
}

#[test]
fn billing_statement_record_renders_detail() {
    let rendered = render(billing_statement_root, props(Fake::sample(), "inv-1"));
    assert_has(&rendered, "Billing statement");
    assert_has(&rendered, "224.00");
    assert_has(&rendered, "open");
}

#[test]
fn billing_statement_record_not_found_shows_empty_state() {
    let rendered = render(billing_statement_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Billing statement not found");
    assert_has(&rendered, "That record was not found.");
}

#[test]
fn billing_statement_record_section_denied_hides_existing_statement() {
    let rendered = render(
        billing_statement_section_root,
        section_props(Fake::sample(), "inv-1", "history"),
    );
    assert_has(&rendered, "Billing statement not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "224.00");
    assert_lacks(&rendered, "Loading…");
    let empty = render(
        billing_statement_section_root,
        section_props(Fake::sample(), "inv-1", ""),
    );
    assert_has(&empty, "Billing statement not found");
    assert_lacks(&empty, "224.00");
}

#[test]
fn billing_statement_record_section_overview_renders_statement() {
    let rendered = render(
        billing_statement_section_root,
        section_props(Fake::sample(), "inv-1", "overview"),
    );
    assert_has(&rendered, "Billing statement");
    assert_has(&rendered, "224.00");
    assert_has(&rendered, "open");
}

#[test]
fn billing_line_record_renders_detail() {
    let rendered = render(billing_line_root, props(Fake::sample(), "inv-1:0"));
    assert_has(&rendered, "Billing line");
    assert_has(&rendered, "November hosting");
    assert_has(&rendered, "125.00");
    assert_has(&rendered, "inv-1");
    assert_has(&rendered, "bc-1");
    assert_lacks(&rendered, "Billing line not found");
}

#[test]
fn billing_line_record_not_found_shows_empty_state() {
    let rendered = render(billing_line_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Billing line not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "November hosting");
}

#[test]
fn billing_line_record_forbidden_hides_detail() {
    let mut fake = Fake::sample();
    fake.detail_fail = Some(AdminError::Forbidden);
    let rendered = render(billing_line_root, props(fake, "inv-1:0"));
    assert_has(&rendered, "No permission");
    assert_lacks(&rendered, "November hosting");
    assert_lacks(&rendered, "125.00");
}

#[test]
fn billing_line_record_section_overview_renders_line() {
    let rendered = render(
        billing_line_section_root,
        section_props(Fake::sample(), "inv-1:0", "overview"),
    );
    assert_has(&rendered, "Billing line");
    assert_has(&rendered, "November hosting");
    assert_has(&rendered, "125.00");
    assert_lacks(&rendered, "Billing line not found");
}

#[test]
fn billing_line_record_section_denied_hides_existing_line() {
    let rendered = render(
        billing_line_section_root,
        section_props(Fake::sample(), "inv-1:0", "history"),
    );
    assert_has(&rendered, "Billing line not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "November hosting");
    assert_lacks(&rendered, "Loading…");
    let empty = render(
        billing_line_section_root,
        section_props(Fake::sample(), "inv-1:0", ""),
    );
    assert_has(&empty, "Billing line not found");
    assert_lacks(&empty, "November hosting");
}

#[derive(Clone)]
struct BillingGet {
    body: String,
    urls: Arc<Mutex<Vec<String>>>,
}

impl Transport for BillingGet {
    fn get(
        &self,
        url: &str,
        _headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.urls.lock().unwrap().push(url.to_owned());
        Ok(TransportResponse {
            status: 200,
            body: self.body.clone(),
        })
    }

    fn post(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("post is not used by billing workspace read".to_owned())
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by billing workspace read".to_owned())
    }
}

fn billing_http_body(holding_id: &str) -> String {
    const BODY: &str = r##"{"data":{"sandbox":true,"now":1733000000000,"account":{"holding_id":"__HOLDING__","version":7,"customer_id":"cus_1","payment_mode":"manual","consent_at":1730000000000,"setup_state":"ready","card_json":"{\"brand\":\"visa\"}"},"enrollment":{"id":"enr-1","plan_id":"standard","started_at":1730000000000,"ended_at":null,"pending_plan":null,"pending_end":false,"effective_at":null},"plans":[{"id":"standard","revision":2,"name":"Standard","support_satang":9900,"effective_month":"2026-01"}],"periods":[{"id":"per-1","month":"2026-11","start_at":1730000000000,"end_at":1733000000000,"plan_id":"standard","plan_revision":2,"support_satang":9900,"costs_complete":false,"closed_at":null}],"costs":[{"id":"bc-1","period_id":"per-1","category":"hosting","amount_satang":12500,"service_start":1730000000000,"service_end":1731000000000,"note":"November hosting","simulated":false,"evidence_id":"ev-1","invoice_id":null,"original_invoice_id":null}],"invoices":[{"id":"inv-1","period_id":"per-1","kind":"main","status":"open","total_satang":22400,"lines_json":"[{\"label\":\"support\"},{\"label\":\"hosting\"}]","stripe_id":"in_1","hosted_url":"https://example.test/h/inv-1","pdf_url":null,"due_at":1734000000000,"payment_state":null,"created_at":1732000000000,"original_invoice_id":null}],"audit":[{"id":"au-1","actor":"admin-1","action":"cost","reason":"Recorded November hosting","created_at":1731000000000}],"jobs":[{"id":"job-1","state":"idle","last_error":null}],"legacy":null},"context":{"userId":"admin-1","holdingId":"__HOLDING__","platform":true,"role":"platform_admin","assignmentId":"asg-1","expiresAt":null}}"##;
    BODY.replace("__HOLDING__", holding_id)
}

fn billing_http_props(body: String, urls: Arc<Mutex<Vec<String>>>, id: &str) -> RootProps {
    let transport = BillingGet { body, urls };
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "acme", Vec::new(), transport)
        .with_context(Context::new("co1", "asg1", 7, 3, None, None).expect("billing context"));
    RootProps {
        port: Port(Arc::new(port)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

#[test]
fn billing_invoices_http_allowed_statement_and_wrong_id_hides_detail() {
    let workspace_urls = Arc::new(Mutex::new(Vec::new()));
    let workspace = render(
        billing_workspace_root,
        billing_http_props(
            billing_http_body("h001"),
            workspace_urls.clone(),
            "",
        ),
    );
    assert_has(&workspace, "Statements");
    assert_has(&workspace, "224.00");
    assert_has(&workspace, "2026-11");
    let workspace_urls = workspace_urls.lock().unwrap();
    assert!(!workspace_urls.is_empty());
    assert!(workspace_urls
        .iter()
        .all(|url| url == "http://127.0.0.1:4100/api/v1/holdings/acme/billing"));
    drop(workspace_urls);

    let allowed_urls = Arc::new(Mutex::new(Vec::new()));
    let allowed = render(
        billing_statement_root,
        billing_http_props(billing_http_body("h001"), allowed_urls.clone(), "inv-1"),
    );
    assert_has(&allowed, "Billing statement");
    assert_has(&allowed, "224.00");
    assert_has(&allowed, "open");
    assert_has(&allowed, "in_1");
    assert_lacks(&allowed, "Billing statement not found");
    let allowed_urls = allowed_urls.lock().unwrap();
    assert!(!allowed_urls.is_empty());
    assert!(allowed_urls
        .iter()
        .all(|url| url == "http://127.0.0.1:4100/api/v1/holdings/acme/billing"));
    drop(allowed_urls);

    let wrong_urls = Arc::new(Mutex::new(Vec::new()));
    let wrong = render(
        billing_statement_root,
        billing_http_props(billing_http_body("h001"), wrong_urls.clone(), "gone"),
    );
    assert_has(&wrong, "Billing statement not found");
    assert_has(&wrong, "That record was not found.");
    assert_lacks(&wrong, "224.00");
    assert_lacks(&wrong, "in_1");
    let wrong_urls = wrong_urls.lock().unwrap();
    assert!(!wrong_urls.is_empty());
    assert!(wrong_urls
        .iter()
        .all(|url| url == "http://127.0.0.1:4100/api/v1/holdings/acme/billing"));
}

#[test]
fn invocation_record_section_denied_hides_existing_invocation() {
    let rendered = render(
        invocation_section_root,
        section_props(Fake::sample(), "ai-1", "history"),
    );
    assert_has(&rendered, "Agent invocation not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "165 tok");
    assert_lacks(&rendered, "Loading…");
    let blank = render(
        invocation_section_root,
        section_props(Fake::sample(), "", "overview"),
    );
    assert_has(&blank, "Agent invocation not found");
    assert_lacks(&blank, "165 tok");
}

#[test]
fn version_record_section_denied_hides_existing_version() {
    let rendered = render(
        version_section_root,
        section_props(Fake::sample(), "ver-1", "history"),
    );
    assert_has(&rendered, "Agent version not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Approve version");
    assert_lacks(&rendered, "Loading…");
    let blank = render(
        version_section_root,
        section_props(Fake::sample(), "", "overview"),
    );
    assert_has(&blank, "Agent version not found");
    assert_lacks(&blank, "Approve version");
}

#[test]
fn readiness_workspace_renders_gates_release_and_submit_form() {
    let rendered = render(readiness_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Business readiness");
    assert_has(&rendered, "Release acceptance");
    assert_has(&rendered, "legal_workflows");
    assert_has(&rendered, "legal.manage");
    assert_has(&rendered, "rel-1");
    assert_has(&rendered, "requester-1");
    assert_has(&rendered, "Submit release for independent review");
    assert_has(&rendered, "Record review");
    assert_has(&rendered, "Revoke release");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn readiness_workspace_without_permission_shows_submit_note() {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.readiness {
        page.can_submit = false;
        page.permissions = vec!["records.read".into()];
    }
    let rendered = render(readiness_root, props(fake, ""));
    assert_has(&rendered, "Business readiness");
    assert_has(&rendered, "organization.manage");
}

#[test]
fn readiness_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        readiness_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
}

#[test]
fn readiness_workspace_pending_shows_loading() {
    let rendered = render(readiness_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Loading…");
}

#[test]
fn operations_workspace_renders_holdings_slots_and_forms() {
    let rendered = render(operations_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Platform operations");
    assert_has(&rendered, "Northstar");
    assert_has(&rendered, "h005");
    assert_has(&rendered, "job.retry");
    assert_has(&rendered, "Provision a Holding");
    assert_has(&rendered, "Recover a failed job");
    assert_has(&rendered, "Run a Holding migration");
    assert_has(&rendered, "holding-write");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn operations_workspace_auditor_shows_manage_note() {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.operations {
        page.actor_role = "platform_auditor".into();
    }
    let rendered = render(operations_root, props(fake, ""));
    assert_has(&rendered, "Platform operations");
    assert_has(&rendered, "platform_admin role");
}

fn operations_recovery_fake() -> Fake {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.operations {
        page.holdings[0].dead_letters.push(PlatformDeadLetterRow {
            id: "evt-2".into(),
            event_type: "job.bill".into(),
            aggregate_id: "agg-2".into(),
            aggregate_version: 1,
            attempts: 7,
            last_error: Some("kaboom".into()),
        });
    }
    fake
}

#[test]
fn operations_recover_uses_seeded_selected_event() {
    let fake = operations_recovery_fake();
    let writes = fake.recover_writes.clone();
    let mut live = Live::start(operations_root, fake, "");
    assert!(live.showing("job.retry"));
    live.fill("ad-ops-recover-reason", "Retry after fixing the worker");
    live.click("Recover failed job");
    assert!(live.showing("Failed job evt-1 in h004 was queued again after 4 attempts."));
    let writes = writes.lock().unwrap();
    assert_eq!(writes.len(), 1);
    assert!(
        writes[0].starts_with("h004:evt-1:4:boom:Retry after fixing the worker:"),
        "unexpected recovery write {:?}",
        writes[0]
    );
}

#[test]
fn operations_recover_uses_edited_selected_event() {
    let fake = operations_recovery_fake();
    let writes = fake.recover_writes.clone();
    let mut live = Live::start(operations_root, fake, "");
    live.choose("ad-ops-recover-event", "evt-2");
    live.fill("ad-ops-recover-reason", "Retry after fixing the worker");
    live.click("Recover failed job");
    assert!(live.showing("Failed job evt-2 in h004 was queued again after 7 attempts."));
    let writes = writes.lock().unwrap();
    assert_eq!(writes.len(), 1);
    assert!(
        writes[0].starts_with("h004:evt-2:7:kaboom:Retry after fixing the worker:"),
        "unexpected recovery write {:?}",
        writes[0]
    );
}

#[test]
fn operations_auditor_cannot_recover_failed_job() {
    let mut fake = operations_recovery_fake();
    if let Some(page) = &mut fake.operations {
        page.actor_role = "platform_auditor".into();
    }
    let writes = fake.recover_writes.clone();
    let mut live = Live::start(operations_root, fake, "");
    assert!(live.showing("Your role can view Platform operations but cannot change them"));
    live.fill("ad-ops-recover-reason", "Retry after fixing the worker");
    live.click("Recover failed job");
    assert_eq!(writes.lock().unwrap().len(), 0);
    assert!(!live.showing("was queued again"));
}

#[test]
fn operations_migration_runs_synthetic_receipt_for_seeded_holding() {
    let fake = Fake::sample();
    let writes = fake.migration_writes.clone();
    let mut live = Live::start(operations_root, fake, "");
    assert!(live.showing("Run a Holding migration"));
    live.fill("ad-ops-migrate-reason", "Apply reviewed write migrations");
    live.click("Run holding migration");
    assert!(live.showing(
        "Migration run-syn-1 for h004 succeeded: 7 applied before, 8 after, 0 pending."
    ));
    let writes = writes.lock().unwrap();
    assert_eq!(writes.len(), 1);
    assert!(
        writes[0].starts_with("h004:Apply reviewed write migrations:"),
        "unexpected migration write {:?}",
        writes[0]
    );
}

#[test]
fn operations_auditor_cannot_run_migration() {
    let mut fake = Fake::sample();
    if let Some(page) = &mut fake.operations {
        page.actor_role = "platform_auditor".into();
    }
    let writes = fake.migration_writes.clone();
    let mut live = Live::start(operations_root, fake, "");
    assert!(live.showing("Your role can view Platform operations but cannot change them"));
    live.fill("ad-ops-migrate-reason", "Apply reviewed write migrations");
    live.click("Run holding migration");
    assert_eq!(writes.lock().unwrap().len(), 0);
    assert!(!live.showing("Migration run-syn-1"));
}

#[test]
fn operations_workspace_unauthorized_shows_sign_in() {
    let rendered = render(
        operations_root,
        props(Fake::failing(AdminError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
}

#[test]
fn operations_workspace_pending_shows_loading() {
    let rendered = render(operations_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Loading…");
}

fn session_row(user: &str, version: i64) -> Session {
    Session {
        user_id: user.to_owned(),
        conversation_key: format!("conv-{user}"),
        version,
        ..sample_session()
    }
}

fn session_switch(
    old: Fake,
    new: Fake,
) -> (Live, Arc<Gate>, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<String>>>) {
    let gate = Arc::new(Gate::shut());
    let old_writes = old.session_writes.clone();
    let new_writes = new.session_writes.clone();
    let mut old = old;
    old.session_gate = Some(gate.clone());
    let live = Live::start_switchable(SwitchProps {
        old: Port(Arc::new(old)),
        next: Port(Arc::new(new)),
        holding_slug: "acme".to_owned(),
        id: "s-1".to_owned(),
    });
    (live, gate, old_writes, new_writes)
}

fn new_session_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.evidence = Some(EvidenceWorkspace {
        now: 1730002000000,
        invocations: Vec::new(),
        sessions: vec![session_row("new-actor-user", 7)],
    });
    fake
}

fn assert_new_session_scope(
    live: &mut Live,
    new_writes: &Arc<Mutex<Vec<String>>>,
    old_writes: &Arc<Mutex<Vec<String>>>,
) {
    assert!(live.showing("new-actor-user"));
    live.fill("ad-session-reason", "review needed for hold");
    live.click("Place legal hold");
    assert!(live.showing("Session hold saved — version 8."));
    assert!(live.showing("new-actor-user"));
    assert_eq!(old_writes.lock().unwrap().len(), 0);
    let writes = new_writes.lock().unwrap();
    assert_eq!(writes.len(), 1);
    assert!(
        writes[0].starts_with("s-1:hold:7:review needed for hold:"),
        "unexpected session write {:?}",
        writes[0]
    );
}

#[test]
fn session_record_switch_drops_old_inflight_error_and_keeps_new_scope() {
    let mut old = Fake::sample();
    old.fail = Some(AdminError::Unavailable(
        "OLD_ACTOR_STALE_ERROR".to_owned(),
    ));
    let (mut live, gate, old_writes, new_writes) = session_switch(old, new_session_fake());
    assert!(live.showing("Loading…"));
    live.click("Switch actor");
    assert!(live.showing("new-actor-user"));
    gate.release();
    live.settle();
    assert!(!live.showing("OLD_ACTOR_STALE_ERROR"));
    assert!(live.showing("new-actor-user"));
    assert_new_session_scope(&mut live, &new_writes, &old_writes);
    assert!(!live.showing("OLD_ACTOR_STALE_ERROR"));
}

#[test]
fn session_record_switch_drops_old_inflight_content_and_keeps_new_scope() {
    let mut old = Fake::sample();
    old.evidence = Some(EvidenceWorkspace {
        now: 1730002000000,
        invocations: Vec::new(),
        sessions: vec![session_row("old-actor-user", 3)],
    });
    let (mut live, gate, old_writes, new_writes) = session_switch(old, new_session_fake());
    assert!(live.showing("Loading…"));
    live.click("Switch actor");
    assert!(live.showing("new-actor-user"));
    assert!(!live.showing("old-actor-user"));
    gate.release();
    live.settle();
    assert!(!live.showing("old-actor-user"));
    assert!(live.showing("new-actor-user"));
    assert_new_session_scope(&mut live, &new_writes, &old_writes);
    assert!(!live.showing("old-actor-user"));
}

fn assignment_switch(
    old: Fake,
    new: Fake,
) -> (Live, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<String>>>) {
    let old_writes = old.assignment_writes.clone();
    let new_writes = new.assignment_writes.clone();
    let live = Live::start_switchable_assignment(SwitchProps {
        old: Port(Arc::new(old)),
        next: Port(Arc::new(new)),
        holding_slug: "acme".to_owned(),
        id: "asg-1".to_owned(),
    });
    (live, old_writes, new_writes)
}

fn iam_assignment_switch(
    old: Fake,
    new: Fake,
) -> (Live, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<String>>>) {
    let old_writes = old.iam_assignment_writes.clone();
    let new_writes = new.iam_assignment_writes.clone();
    let live = Live::start_switchable_iam_assignment(SwitchProps {
        old: Port(Arc::new(old)),
        next: Port(Arc::new(new)),
        holding_slug: "acme".to_owned(),
        id: "iam-asg-1".to_owned(),
    });
    (live, old_writes, new_writes)
}

fn new_assignment_fake() -> Fake {
    let mut fake = Fake::sample();
    if let Some(gov) = &mut fake.governance {
        gov.assignments[0].scope_path = "/legal/contracts".to_owned();
        gov.assignments[0].agent_name = "New actor agent".to_owned();
        gov.assignments[0].version = 7;
    }
    fake
}

fn new_iam_assignment_fake() -> Fake {
    let mut fake = Fake::sample();
    if let Some(iam) = &mut fake.iam {
        iam.assignments[0].role = "manager".to_owned();
        iam.assignments[0].version = 7;
    }
    fake
}

#[test]
fn assignment_record_switch_to_denied_hides_actions_and_blocks_stale_write() {
    let (mut live, old_writes, new_writes) = assignment_switch(
        Fake::sample(),
        Fake::failing(AdminError::Forbidden),
    );
    assert!(live.showing("/finance/invoices"));
    assert!(live.showing("Revoke assignment"));
    live.fill("ad-assignment-reason", "revoke stale assignment");
    live.click("Switch actor");
    assert!(live.showing("No permission"));
    assert!(!live.showing("Revoke assignment"));
    assert!(!live.showing("/finance/invoices"));
    assert!(!live.showing("Desk assistant"));
    assert_eq!(old_writes.lock().unwrap().len(), 0);
    assert_eq!(new_writes.lock().unwrap().len(), 0);
}

#[test]
fn assignment_record_switch_to_stale_hides_actions_and_blocks_stale_write() {
    let (mut live, old_writes, new_writes) = assignment_switch(
        Fake::sample(),
        Fake::failing(AdminError::Unauthorized),
    );
    assert!(live.showing("/finance/invoices"));
    assert!(live.showing("Revoke assignment"));
    live.fill("ad-assignment-reason", "revoke stale assignment");
    live.click("Switch actor");
    assert!(live.showing("Sign-in required"));
    assert!(live.showing("session has expired"));
    assert!(!live.showing("Revoke assignment"));
    assert!(!live.showing("/finance/invoices"));
    assert!(!live.showing("Desk assistant"));
    assert_eq!(old_writes.lock().unwrap().len(), 0);
    assert_eq!(new_writes.lock().unwrap().len(), 0);
}

#[test]
fn assignment_record_switch_to_view_only_blocks_revoke_write() {
    let (mut live, old_writes, new_writes) =
        assignment_switch(Fake::sample(), Fake::view_only());
    assert!(live.showing("/finance/invoices"));
    live.click("Switch actor");
    assert!(live.showing("/finance/invoices"));
    assert!(live.showing("Your role can view agent assignments but cannot change them"));
    assert!(live.showing("ai.manage permission"));
    live.fill("ad-assignment-reason", "revoke stale assignment");
    live.click("Revoke assignment");
    assert!(!live.showing("saved — version"));
    assert_eq!(old_writes.lock().unwrap().len(), 0);
    assert_eq!(new_writes.lock().unwrap().len(), 0);
}

#[test]
fn assignment_record_switch_to_new_actor_writes_only_new_identity() {
    let (mut live, old_writes, new_writes) =
        assignment_switch(Fake::sample(), new_assignment_fake());
    assert!(live.showing("/finance/invoices"));
    live.click("Switch actor");
    assert!(live.showing("/legal/contracts"));
    assert!(live.showing("New actor agent"));
    assert!(!live.showing("/finance/invoices"));
    live.fill("ad-assignment-reason", "revoke stale assignment");
    live.click("Revoke assignment");
    assert!(live.showing("Assignment revoked saved — version 8."));
    assert_eq!(old_writes.lock().unwrap().len(), 0);
    let writes = new_writes.lock().unwrap();
    assert_eq!(writes.len(), 1);
    assert!(
        writes[0].starts_with("asg-1:7:revoke stale assignment:"),
        "unexpected assignment write {:?}",
        writes[0]
    );
}

#[test]
fn iam_assignment_record_switch_to_denied_hides_actions_and_blocks_stale_write() {
    let (mut live, old_writes, new_writes) = iam_assignment_switch(
        Fake::sample(),
        Fake::failing(AdminError::Forbidden),
    );
    assert!(live.showing("employee"));
    assert!(live.showing("Revoke assignment"));
    live.fill("ad-iam-assignment-reason", "revoke stale assignment");
    live.click("Switch actor");
    assert!(live.showing("No permission"));
    assert!(!live.showing("Revoke assignment"));
    assert!(!live.showing("employee"));
    assert!(!live.showing("u-target"));
    assert_eq!(old_writes.lock().unwrap().len(), 0);
    assert_eq!(new_writes.lock().unwrap().len(), 0);
}

#[test]
fn iam_assignment_record_switch_to_stale_hides_actions_and_blocks_stale_write() {
    let (mut live, old_writes, new_writes) = iam_assignment_switch(
        Fake::sample(),
        Fake::failing(AdminError::Unauthorized),
    );
    assert!(live.showing("employee"));
    assert!(live.showing("Revoke assignment"));
    live.fill("ad-iam-assignment-reason", "revoke stale assignment");
    live.click("Switch actor");
    assert!(live.showing("Sign-in required"));
    assert!(live.showing("session has expired"));
    assert!(!live.showing("Revoke assignment"));
    assert!(!live.showing("employee"));
    assert!(!live.showing("u-target"));
    assert_eq!(old_writes.lock().unwrap().len(), 0);
    assert_eq!(new_writes.lock().unwrap().len(), 0);
}

#[test]
fn iam_assignment_record_switch_to_view_only_blocks_revoke_write() {
    let (mut live, old_writes, new_writes) =
        iam_assignment_switch(Fake::sample(), Fake::view_only());
    assert!(live.showing("employee"));
    live.click("Switch actor");
    assert!(live.showing("employee"));
    assert!(live.showing("Your role can view IAM assignments but cannot revoke them"));
    assert!(live.showing("iam.manage permission"));
    live.fill("ad-iam-assignment-reason", "revoke stale assignment");
    live.click("Revoke assignment");
    assert!(!live.showing("saved — version"));
    assert_eq!(old_writes.lock().unwrap().len(), 0);
    assert_eq!(new_writes.lock().unwrap().len(), 0);
}

#[test]
fn iam_assignment_record_switch_to_new_actor_writes_only_new_identity() {
    let (mut live, old_writes, new_writes) =
        iam_assignment_switch(Fake::sample(), new_iam_assignment_fake());
    assert!(live.showing("employee"));
    live.click("Switch actor");
    assert!(live.showing("manager"));
    assert!(!live.showing("employee"));
    live.fill("ad-iam-assignment-reason", "revoke stale assignment");
    live.click("Revoke assignment");
    assert!(live.showing("Assignment revoked saved — version 8."));
    assert_eq!(old_writes.lock().unwrap().len(), 0);
    let writes = new_writes.lock().unwrap();
    assert_eq!(writes.len(), 1);
    assert!(
        writes[0].starts_with("iam-asg-1:7:revoke stale assignment:"),
        "unexpected IAM assignment write {:?}",
        writes[0]
    );
}

#[test]
fn approvals_templates_holding_scope_shows_unavailable_service() {
    let mut fake = Fake::sample();
    fake.access.scope_kind = Some("holding".to_owned());
    let rendered = render(approvals_templates_root, props(fake, ""));
    assert_has(&rendered, "Approval routing templates");
    assert_has(&rendered, "The native approval routing service is unavailable.");
    assert_lacks(&rendered, "cannot view approval routing templates");
}

#[test]
fn approvals_templates_branch_scope_is_denied() {
    let mut fake = Fake::sample();
    fake.access.scope_kind = Some("branch".to_owned());
    let rendered = render(approvals_templates_section_root, props(fake, ""));
    assert_has(&rendered, "Approval routing templates");
    assert_has(
        &rendered,
        "Your role cannot view approval routing templates in this workspace.",
    );
    assert_has(
        &rendered,
        "Approval routing templates need the holding workspace.",
    );
    assert_lacks(&rendered, "The native approval routing service is unavailable.");
}

#[test]
fn approvals_templates_section_wrong_id_not_found() {
    let mut fake = Fake::sample();
    fake.access.scope_kind = Some("holding".to_owned());
    let rendered = render(approvals_templates_section_root, props(fake, "gone"));
    assert_has(&rendered, "Approval routing template not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Approval routing templates");
    assert_lacks(&rendered, "The native approval routing service is unavailable.");
}

#[test]
fn version_record_section_overview_renders_version_and_wrong_id_shows_owner_index() {
    let rendered = render(
        version_section_root,
        section_props(Fake::sample(), "ver-1", "overview"),
    );
    assert_has(&rendered, "Agent version");
    assert_has(&rendered, "Desk assistant");
    assert_has(&rendered, "Approve version");
    let wrong = render(
        version_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&wrong, "Agent governance");
    assert_lacks(&wrong, "Agent version not found");
    assert_lacks(&wrong, "That record was not found.");
    assert_lacks(&wrong, "Approve version");
}

#[test]
fn iam_group_record_section_overview_renders_group() {
    let rendered = render(
        iam_group_section_root,
        section_props(Fake::sample(), "conn-1:ext-9", "overview"),
    );
    assert_has(&rendered, "IAM group");
    assert_has(&rendered, "Operations");
    assert_has(&rendered, "conn-1:ext-9");
    assert_has(&rendered, "conn-1");
    assert_has(&rendered, "ext-9");
    assert_lacks(&rendered, "Your role cannot view IAM groups.");
    let direct = render(iam_group_root, props(Fake::sample(), "conn-1:ext-9"));
    assert_has(&direct, "Operations");
    assert_has(&direct, "conn-1:ext-9");
}

#[test]
fn iam_group_record_section_denied_and_view_only_hide_group() {
    let rendered = render(
        iam_group_section_root,
        section_props(Fake::sample(), "conn-1:ext-9", "history"),
    );
    assert_has(&rendered, "IAM group not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Operations");
    assert_lacks(&rendered, "Loading…");
    let view = render(
        iam_group_section_root,
        section_props(Fake::view_only(), "conn-1:ext-9", "overview"),
    );
    assert_has(&view, "Your role cannot view IAM groups.");
    assert_lacks(&view, "Operations");
    let malformed = render(
        iam_group_section_root,
        section_props(Fake::sample(), "ext-9", "overview"),
    );
    assert_has(&malformed, "IAM group not found");
    assert_lacks(&malformed, "Operations");
}

#[test]
fn usage_group_record_renders_scoped_group_for_platform_role() {
    let mut fake = Fake::sample();
    fake.access.role = Some("platform_admin".to_owned());
    let rendered = render(usage_group_root, props(fake, "co1:2026-06"));
    assert_has(&rendered, "Company usage");
    assert_has(&rendered, "Acme company");
    assert_has(&rendered, "2026-06");
    assert_has(&rendered, "h001");
    assert_lacks(&rendered, "Platform usage needs the platform_admin");
}

#[test]
fn usage_group_record_denied_unscoped_and_wrong_id_hide_group() {
    let denied = render(usage_group_root, props(Fake::sample(), "co1:2026-06"));
    assert_has(&denied, "Platform usage needs the platform_admin");
    assert_lacks(&denied, "Acme company");
    let mut fake = Fake::sample();
    fake.access.role = Some("platform_admin".to_owned());
    let unscoped = render(usage_group_root, props(fake.clone(), "co1"));
    assert_has(&unscoped, "does not carry its month");
    assert_lacks(&unscoped, "Acme company");
    let wrong = render(usage_group_root, props(fake, "gone:2026-06"));
    assert_has(&wrong, "That record was not found.");
    assert_lacks(&wrong, "Acme company");
}

#[test]
fn branch_record_section_policies_and_delivery_render_branch() {
    let rendered = render(
        branch_section_root,
        section_props(Fake::sample(), "branch-1", "policies"),
    );
    assert_has(&rendered, "Branch");
    assert_has(&rendered, "Operations branch");
    assert_has(&rendered, "People in this branch");
    assert_has(&rendered, "No people are in this branch yet.");
    let delivery = render(
        branch_section_root,
        section_props(Fake::sample(), "branch-1", "delivery"),
    );
    assert_has(&delivery, "Operations branch");
    assert_lacks(&delivery, "That record was not found.");
}

#[test]
fn branch_record_section_invalid_directory_denied_and_wrong_id_hide_branch() {
    let rendered = render(
        branch_section_root,
        section_props(Fake::sample(), "branch-1", "history"),
    );
    assert_has(&rendered, "Branch not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Operations branch");
    assert_lacks(&rendered, "Loading…");
    let mut fake = Fake::sample();
    fake.access.iam_read = false;
    let denied = render(
        branch_section_root,
        section_props(fake, "branch-1", "directory"),
    );
    assert_has(
        &denied,
        "can open this branch but cannot open its directory",
    );
    assert_has(&denied, "iam.read permission");
    assert_lacks(&denied, "Operations branch");
    let wrong = render(
        branch_section_root,
        section_props(Fake::sample(), "gone", "policies"),
    );
    assert_has(&wrong, "That record was not found.");
    assert_lacks(&wrong, "Operations branch");
}

#[test]
fn team_record_section_policies_renders_team() {
    let rendered = render(
        team_section_root,
        section_props(Fake::sample(), "team-1", "policies"),
    );
    assert_has(&rendered, "Team");
    assert_has(&rendered, "Support team");
    assert_has(&rendered, "Operations branch");
    assert_has(&rendered, "People in this team");
    assert_has(&rendered, "No people are in this team yet.");
    let delivery = render(
        team_section_root,
        section_props(Fake::sample(), "team-1", "delivery"),
    );
    assert_has(&delivery, "Support team");
    assert_lacks(&delivery, "That record was not found.");
}

#[test]
fn team_record_section_invalid_directory_denied_and_wrong_id_hide_team() {
    let rendered = render(
        team_section_root,
        section_props(Fake::sample(), "team-1", "history"),
    );
    assert_has(&rendered, "Team not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Support team");
    assert_lacks(&rendered, "Loading…");
    let mut fake = Fake::sample();
    fake.access.iam_read = false;
    let denied = render(
        team_section_root,
        section_props(fake, "team-1", "directory"),
    );
    assert_has(
        &denied,
        "can open this team but cannot open its directory",
    );
    assert_has(&denied, "iam.read permission");
    assert_lacks(&denied, "Support team");
    let wrong = render(
        team_section_root,
        section_props(Fake::sample(), "gone", "policies"),
    );
    assert_has(&wrong, "That record was not found.");
    assert_lacks(&wrong, "Support team");
}

#[test]
fn bare_holding_entry_renders_evidence_workspace() {
    let entry = render(admin_entry_root, section_props(Fake::sample(), "", ""));
    assert_has(&entry, "Agent evidence");
    assert_has(&entry, "acme");
    assert_has(&entry, "Invocations");
    assert_has(&entry, "ai-1");
    assert_has(&entry, "165 tok");
    assert_has(&entry, "Sessions");
    assert_has(&entry, "s-1");
    let section = render(evidence_section_root, section_props(Fake::sample(), "", ""));
    assert_has(&section, "Agent evidence");
    assert_has(&section, "ai-1");
    assert_has(&section, "165 tok");
    assert_has(&section, "Sessions");
    assert_has(&section, "s-1");
}

#[test]
fn bare_holding_entry_denied_and_partial_selection_hide_evidence() {
    let unauthorized = render(
        admin_entry_root,
        section_props(Fake::failing(AdminError::Unauthorized), "", ""),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_lacks(&unauthorized, "165 tok");
    assert_lacks(&unauthorized, "Invocations");
    let denied = render(
        evidence_section_root,
        section_props(Fake::failing(AdminError::Forbidden), "", ""),
    );
    assert_has(&denied, "No permission");
    assert_lacks(&denied, "165 tok");
    assert_lacks(&denied, "ai-1");
    let id_only = render(admin_entry_root, section_props(Fake::sample(), "ai-1", ""));
    assert_has(&id_only, "Record not found");
    assert_has(&id_only, "That record was not found.");
    assert_lacks(&id_only, "165 tok");
    assert_lacks(&id_only, "Invocations");
    let kind_only = render(
        admin_entry_root,
        section_props(Fake::sample(), "", "agent_invocation"),
    );
    assert_has(&kind_only, "Record not found");
    assert_lacks(&kind_only, "165 tok");
    let unknown = render(
        admin_entry_root,
        section_props(Fake::sample(), "ai-1", "bogus_kind"),
    );
    assert_has(&unknown, "Record not found");
    assert_lacks(&unknown, "165 tok");
    assert_lacks(&unknown, "ai-1");
    let section_id_only = render(
        evidence_section_root,
        section_props(Fake::sample(), "ai-1", ""),
    );
    assert_has(&section_id_only, "Agent evidence record not found");
    assert_lacks(&section_id_only, "165 tok");
    let section_kind_only = render(
        evidence_section_root,
        section_props(Fake::sample(), "", "agent_session"),
    );
    assert_has(&section_kind_only, "Agent evidence record not found");
    assert_lacks(&section_kind_only, "165 tok");
}

#[test]
fn entry_and_evidence_section_select_authorized_records() {
    let invocation = render(
        admin_entry_root,
        section_props(Fake::sample(), "ai-1", "agent_invocation"),
    );
    assert_has(&invocation, "Agent invocation");
    assert_has(&invocation, "t-1");
    assert_has(&invocation, "165 tok");
    assert_lacks(&invocation, "Invocations");
    let session = render(
        admin_entry_root,
        section_props(Fake::sample(), "s-1", "agent_session"),
    );
    assert_has(&session, "Agent session");
    assert_has(&session, "conv-1");
    assert_has(&session, "Place legal hold");
    let section_invocation = render(
        evidence_section_root,
        section_props(Fake::sample(), "ai-1", "agent_invocation"),
    );
    assert_has(&section_invocation, "Agent invocation");
    assert_has(&section_invocation, "165 tok");
    let section_session = render(
        evidence_section_root,
        section_props(Fake::sample(), "s-1", "agent_session"),
    );
    assert_has(&section_session, "Agent session");
    assert_has(&section_session, "conv-1");
    let wrong_invocation = render(
        evidence_section_root,
        section_props(Fake::sample(), "gone", "agent_invocation"),
    );
    assert_has(&wrong_invocation, "Agent evidence");
    assert_has(&wrong_invocation, "Invocations");
    assert_lacks(&wrong_invocation, "Agent invocation not found");
    assert_lacks(&wrong_invocation, "That record was not found.");
    assert_lacks(&wrong_invocation, "t-1");
    let wrong_session = render(
        evidence_section_root,
        section_props(Fake::sample(), "gone", "agent_session"),
    );
    assert_has(&wrong_session, "Agent evidence");
    assert_lacks(&wrong_session, "Agent session not found");
    assert_lacks(&wrong_session, "Place legal hold");
    assert_lacks(&wrong_session, "conv-1");
}

#[test]
fn evidence_section_foreign_kind_hides_evidence() {
    let foreign = render(
        evidence_section_root,
        section_props(Fake::sample(), "pool-1", "agent_pool"),
    );
    assert_has(&foreign, "Agent evidence record not found");
    assert_has(&foreign, "That record was not found.");
    assert_lacks(&foreign, "165 tok");
    assert_lacks(&foreign, "Support agents");
    assert_lacks(&foreign, "Loading…");
    let blank = render(
        evidence_section_root,
        section_props(Fake::sample(), "  ", "agent_invocation"),
    );
    assert_has(&blank, "Agent evidence record not found");
    assert_lacks(&blank, "165 tok");
}

#[test]
fn evidence_workspace_switch_to_denied_clears_stale_data() {
    let mut live = Live::start_switchable_evidence(SwitchProps {
        old: Port(Arc::new(Fake::sample())),
        next: Port(Arc::new(Fake::failing(AdminError::Forbidden))),
        holding_slug: "acme".to_owned(),
        id: String::new(),
    });
    assert!(live.showing("ai-1"));
    assert!(live.showing("165 tok"));
    live.click("Switch actor");
    assert!(live.showing("No permission"));
    assert!(!live.showing("165 tok"));
    assert!(!live.showing("ai-1"));
    assert!(!live.showing("Invocations"));
    let mut live = Live::start_switchable_evidence(SwitchProps {
        old: Port(Arc::new(Fake::sample())),
        next: Port(Arc::new(Fake::empty())),
        holding_slug: "acme".to_owned(),
        id: String::new(),
    });
    assert!(live.showing("165 tok"));
    live.click("Switch actor");
    assert!(live.showing("No invocations in this workspace."));
    assert!(live.showing("No sessions in this workspace."));
    assert!(!live.showing("165 tok"));
    assert!(!live.showing("ai-1"));
}
