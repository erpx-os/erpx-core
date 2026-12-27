use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_it_product_ui::ai_admin::{AiActiveRevision, AiConnectionView, AiOverview, AiSelectionView};
use erpx_it_product_ui::approvals::{ApprovalQueue, QueueRow};
use erpx_it_product_ui::directory::{
    DirCase, DirConnection, DirFut, DirJob, DirectoryData,
};
use erpx_it_product_ui::executive::{ExecutiveLibrary, ReportSummary};
use erpx_it_product_ui::gpo::{
    GpoChanges, GpoFut, GpoHolder, GpoOverview, GpoPolicyInput, GpoPosition, GpoPreview,
    GpoReceipt, GpoRule, GpoTask,
};
use erpx_it_product_ui::notifications::{PushPreferences, PushSettings};
use erpx_it_product_ui::port::{
    AccessPermission, AccessRole, AccessSnapshot, AccessSubject, AccessUnit, AgentAssign,
    AgentCatalog, AgentDetail, AgentInvocation, AgentKind, AgentPage, AgentPool, AgentSession,
    AgentVersion, Assignment, AssignmentPage, Entry, EntryDetail, EntryPage, Fut, ItError, ItPort,
};
use erpx_it_product_ui::readiness::{
    Capability, Check, CompanyAcceptance, Feature, Gate, PlatformHealth, Readiness, ReleaseInputs,
    ReleaseStatus, Scenario,
};
use erpx_it_product_ui::resources::{ResFut, ResOperation, ResPackage, ResourcesData};
use erpx_it_product_ui::screens::{
    AccessSetup, AgentList, AgentRecord, AiAdminSection, ApprovalSection, AssignmentList,
    AssignmentRecord, EntryList, EntryRecord, ExecutiveSection, ItSuite, NotificationsSection,
    PlatformUsageSection, PoliciesSection, ReadinessSection, UsageSection, it_home,
};
use erpx_it_product_ui::settings::{SetFut, SetGroup, SetMapping, SetNode, SetRole, SettingsData};
use erpx_it_product_ui::usage::{
    BranchUsage, CompanyUsage, HoldingUsage, Meter, UsageReport, UsageScope,
};

#[derive(Clone)]
struct Port(Arc<dyn ItPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    slug: String,
    id: String,
    kind: String,
    month: String,
}

fn home_root(props: RootProps) -> Element {
    it_home(props.port.0, props.slug)
}

fn suite_root(props: RootProps) -> Element {
    ItSuite(props.port.0, props.slug)
}

fn entry_list_root(props: RootProps) -> Element {
    EntryList(props.port.0, props.slug)
}

fn entry_record_root(props: RootProps) -> Element {
    EntryRecord(props.port.0, props.slug, props.id)
}

fn assignment_list_root(props: RootProps) -> Element {
    AssignmentList(props.port.0, props.slug)
}

fn assignment_record_root(props: RootProps) -> Element {
    AssignmentRecord(props.port.0, props.slug, props.id)
}

fn agent_list_root(props: RootProps) -> Element {
    AgentList(props.port.0, props.slug)
}

fn agent_record_root(props: RootProps) -> Element {
    AgentRecord(props.port.0, props.slug, props.kind, props.id)
}

fn access_root(props: RootProps) -> Element {
    AccessSetup(props.port.0, props.slug)
}

fn approval_root(props: RootProps) -> Element {
    ApprovalSection(props.port.0, props.slug)
}

fn ai_root(props: RootProps) -> Element {
    AiAdminSection(props.port.0, props.slug)
}

fn notif_root(props: RootProps) -> Element {
    NotificationsSection(props.port.0, props.slug)
}

fn exec_root(props: RootProps) -> Element {
    ExecutiveSection(props.port.0, props.slug)
}

fn ready_root(props: RootProps) -> Element {
    ReadinessSection(props.port.0, props.slug)
}

fn policies_root(props: RootProps) -> Element {
    PoliciesSection(props.port.0, props.slug)
}

fn usage_root(props: RootProps) -> Element {
    UsageSection(props.port.0, props.slug, props.month)
}

fn platform_usage_root(props: RootProps) -> Element {
    PlatformUsageSection(props.port.0, props.month)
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

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El {
                tag: String::new(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }],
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
                    self.els.push(El {
                        tag,
                        text: String::new(),
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    self.els.push(El {
                        tag: String::new(),
                        text: value,
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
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
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        live
    }

    fn id_of(&self, node: usize) -> ElementId {
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("element id")
    }

    fn button_id(&self, label: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).trim() == label)
            .expect("button element");
        self.id_of(node)
    }

    fn el_id(&self, tag: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == tag)
            .expect("element by tag");
        self.id_of(node)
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
    fn convert_keyboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData { panic!("unsupported") }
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

fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

fn pump(dom: &mut VirtualDom, tree: &mut Tree, out: &mut Rendered) {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(out, &mutations);
        tree.apply(mutations);
        if done {
            break;
        }
    }
}

fn start<P: Clone + PartialEq + 'static>(
    root: fn(P) -> Element,
    props: P,
) -> (VirtualDom, Tree, Rendered) {
    install();
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut tree = Tree::new();
    let mut out = Rendered::default();
    let mutations = dom.rebuild_to_vec();
    collect(&mut out, &mutations);
    tree.apply(mutations);
    pump(&mut dom, &mut tree, &mut out);
    (dom, tree, out)
}

fn press(dom: &mut VirtualDom, tree: &Tree, label: &str) {
    let id = tree.button_id(label);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
}

fn fill(dom: &mut VirtualDom, tree: &mut Tree, out: &mut Rendered, value: &str) {
    let id = tree.el_id("textarea");
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
    pump(dom, tree, out);
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        slug: "acme".to_owned(),
        id: id.to_owned(),
        kind: String::new(),
        month: "2026-12".to_owned(),
    }
}

fn agent_props(fake: Fake, kind: &str, id: &str) -> RootProps {
    RootProps {
        kind: kind.to_owned(),
        ..props(fake, id)
    }
}

fn sample_entry() -> Entry {
    Entry {
        id: "person:p-1".to_owned(),
        kind: "person".to_owned(),
        label: "Ada".to_owned(),
        email: "ada@example.test".to_owned(),
        user_id: "u-1".to_owned(),
        person_id: "p-1".to_owned(),
        connection_id: String::new(),
        external_id: String::new(),
        source: "ERPX".to_owned(),
        status: "active".to_owned(),
        account: "ERPX account".to_owned(),
        sync: "Local record".to_owned(),
        access_status: "granted".to_owned(),
    }
}

fn sample_group() -> Entry {
    Entry {
        id: "group:c-1:g-1".to_owned(),
        kind: "group".to_owned(),
        label: "Ops".to_owned(),
        email: String::new(),
        user_id: String::new(),
        person_id: String::new(),
        connection_id: "c-1".to_owned(),
        external_id: "g-1".to_owned(),
        source: "Directory".to_owned(),
        status: "Read-only directory group".to_owned(),
        account: "Scoped ERPX mappings".to_owned(),
        sync: "Synced".to_owned(),
        access_status: String::new(),
    }
}

fn sample_assignment() -> Assignment {
    Assignment {
        id: "as-1".to_owned(),
        user_id: "u-1".to_owned(),
        role: "role-admin".to_owned(),
        scope_kind: "company".to_owned(),
        source: "manual".to_owned(),
        version: 3,
        active: true,
        company_id: "co-1".to_owned(),
        branch_id: Some("br-1".to_owned()),
        scope_node_id: Some("node-1".to_owned()),
        valid_from: 10,
        valid_until: 99000,
        revoked_at: None,
        person_id: Some("p-1".to_owned()),
        connection_id: Some("conn-1".to_owned()),
        identity_status: Some("active".to_owned()),
        login_policy: Some("directory".to_owned()),
        group_name: Some("Ops directory".to_owned()),
        connection_status: Some("connected".to_owned()),
        directory_enabled: Some(true),
    }
}

fn sample_revoked() -> Assignment {
    Assignment {
        id: "as-2".to_owned(),
        user_id: "u-2".to_owned(),
        role: "role-viewer".to_owned(),
        scope_kind: "branch".to_owned(),
        source: "directory".to_owned(),
        version: 1,
        active: false,
        company_id: "co-1".to_owned(),
        branch_id: None,
        scope_node_id: None,
        valid_from: 10,
        valid_until: 99000,
        revoked_at: Some(55),
        person_id: None,
        connection_id: None,
        identity_status: Some("suspended".to_owned()),
        login_policy: Some("local".to_owned()),
        group_name: None,
        connection_status: None,
        directory_enabled: None,
    }
}

fn sample_agents() -> AgentPage {
    AgentPage {
        catalog: vec![AgentCatalog {
            id: "agent-1".to_owned(),
            name: "Guardrail".to_owned(),
            status: "active".to_owned(),
            version: 1,
            created_at: 10,
            updated_at: 20,
        }],
        versions: vec![AgentVersion {
            id: "av-1".to_owned(),
            agent_id: "agent-1".to_owned(),
            agent_name: "Guardrail".to_owned(),
            version_number: 2,
            status: "active".to_owned(),
            version: 1,
            created_at: 10,
            updated_at: 20,
        }],
        pools: vec![AgentPool {
            id: "pool-1".to_owned(),
            name: "Ops pool".to_owned(),
            status: "active".to_owned(),
            version: 1,
            members: vec!["u-1".to_owned()],
            created_at: 10,
            updated_at: 20,
        }],
        assignments: vec![AgentAssign {
            id: "aa-1".to_owned(),
            agent_version_id: "av-1".to_owned(),
            version_number: 2,
            agent_name: "Guardrail".to_owned(),
            pool_id: "pool-1".to_owned(),
            user_id: "u-1".to_owned(),
            scope_path: "acme / Bangkok".to_owned(),
            status: "active".to_owned(),
            effective_status: "active".to_owned(),
            version: 1,
            created_at: 10,
            updated_at: 20,
        }],
        invocations: vec![AgentInvocation {
            id: "inv-1".to_owned(),
            session_id: "ses-1".to_owned(),
            turn_id: "turn-1".to_owned(),
            user_id: "u-1".to_owned(),
            agent_version_id: "av-1".to_owned(),
            outcome: "completed".to_owned(),
            input_tokens: Some(120),
            output_tokens: Some(45),
            created_at: 30,
        }],
        sessions: vec![AgentSession {
            id: "ses-1".to_owned(),
            user_id: "u-1".to_owned(),
            assignment_id: "as-1".to_owned(),
            agent_assignment_id: "aa-1".to_owned(),
            conversation_key: "conv-1".to_owned(),
            generation: 1,
            status: "active".to_owned(),
            effective_status: "active".to_owned(),
            expires_at: 99000,
            last_used_at: 40,
            created_at: 10,
            updated_at: 20,
        }],
    }
}

fn sample_snapshot() -> AccessSnapshot {
    AccessSnapshot {
        subjects: vec![AccessSubject {
            id: "u-1".to_owned(),
            name: "Ada".to_owned(),
            email: "ada@example.test".to_owned(),
            kind: "person".to_owned(),
            status: "active".to_owned(),
            has_user: true,
        }],
        roles: vec![AccessRole {
            id: "role-admin".to_owned(),
            name: "Administrator".to_owned(),
            revision: 3,
            built_in: true,
            permissions: vec!["iam.read".to_owned()],
            grantable_permissions: vec!["iam.read".to_owned()],
            scopes: vec!["company".to_owned()],
        }],
        units: vec![AccessUnit {
            id: "bkk".to_owned(),
            name: "Bangkok".to_owned(),
            kind: "branch".to_owned(),
            branch_id: Some("bkk".to_owned()),
        }],
        permissions: vec![AccessPermission {
            id: "iam.read".to_owned(),
            label: "Read access".to_owned(),
        }],
        can_apply: true,
        authorizing_until: 99000,
    }
}

fn sample_queue() -> ApprovalQueue {
    ApprovalQueue {
        evaluated_at: 1700000000000,
        approvals: vec![
            QueueRow {
                id: "apr-1".to_owned(),
                company_id: "co-1".to_owned(),
                branch_id: None,
                department_id: None,
                record_type: "expense".to_owned(),
                record_id: "ex-1".to_owned(),
                state: "pending".to_owned(),
                blocked_reason: None,
                version: 1,
                created_at: 1700000000000,
            },
            QueueRow {
                id: "apr-2".to_owned(),
                company_id: "co-1".to_owned(),
                branch_id: None,
                department_id: None,
                record_type: "leave".to_owned(),
                record_id: "lv-1".to_owned(),
                state: "blocked".to_owned(),
                blocked_reason: Some("Approver unavailable".to_owned()),
                version: 1,
                created_at: 1700000001000,
            },
        ],
    }
}

fn sample_ai() -> AiOverview {
    AiOverview {
        connections: vec![AiConnectionView {
            id: "ai-1".to_owned(),
            name: "Zen".to_owned(),
            version: 4,
            draft_revision: 2,
            active_revision: Some(2),
            disabled: false,
            base_url: "https://opencode.ai/zen/v1".to_owned(),
            auth_mode: "bearer".to_owned(),
            provider_preset: "opencode-zen".to_owned(),
            text_protocol: "responses".to_owned(),
            image_protocol: "responses".to_owned(),
            text_model: "gpt-5".to_owned(),
            image_model: None,
            text_verified: true,
            image_verified: false,
            tested_at: None,
            test_error: None,
            has_key: true,
            active: Some(AiActiveRevision {
                base_url: "https://opencode.ai/zen/v1".to_owned(),
                text_model: "gpt-5".to_owned(),
                image_model: None,
                text_protocol: "responses".to_owned(),
                image_protocol: "responses".to_owned(),
            }),
        }],
        selection: AiSelectionView {
            version: 3,
            mode: "deployment".to_owned(),
            text_connection_id: None,
            image_connection_id: None,
            image_mode: "default".to_owned(),
            home_ai_name: "AI".to_owned(),
        },
        deployment_available: true,
        key_storage_ready: true,
        usage: Vec::new(),
    }
}

fn sample_push() -> PushSettings {
    PushSettings {
        available: true,
        public_key: Some("pubkey".to_owned()),
        preferences: Some(PushPreferences {
            enabled: true,
            work_enabled: true,
            mention_enabled: true,
            system_enabled: true,
            calendar_enabled: false,
            notice_enabled: false,
            quiet_start_minute: None,
            quiet_end_minute: None,
        }),
        device_count: 2,
    }
}

fn sample_exec() -> ExecutiveLibrary {
    ExecutiveLibrary {
        can_create: true,
        eligible: true,
        reports: vec![ReportSummary {
            id: "rep-1".to_owned(),
            title: "Quarterly finance".to_owned(),
            description: "Finance summary".to_owned(),
            theme: "Finance".to_owned(),
            version: 2,
            updated_at: 1700000000000,
            owner: true,
            shared: false,
            widgets: 3,
        }],
    }
}

fn sample_readiness() -> Readiness {
    Readiness {
        scope: "acme".to_owned(),
        company_sign_off: false,
        setup_sign_off: false,
        release_sign_off: false,
        release_acceptance: ReleaseStatus {
            state: "collecting".to_owned(),
            inputs: ReleaseInputs {
                scope_version: "v1".to_owned(),
                software_version: "0.1.0".to_owned(),
                configuration_revision: 1,
                setup_version: 1,
                setup_accepted: false,
                establishment_count: 1,
                currency_compatible: true,
            },
            release: None,
            gates: vec![Gate {
                id: "gate-1".to_owned(),
                label: "Security review".to_owned(),
                owner: "platform".to_owned(),
                permission: "readiness.review".to_owned(),
                state: "pending".to_owned(),
                reviewer_id: None,
                reason: None,
                reviewed_at: None,
            }],
            blockers: vec!["Missing evidence".to_owned()],
        },
        company_acceptance: CompanyAcceptance {
            company_id: "co-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            checks: vec![Check {
                id: "chk-1".to_owned(),
                label: "Setup complete".to_owned(),
                ready: true,
                owner: "admin".to_owned(),
                detail: "Setup finished".to_owned(),
            }],
            blockers: Vec::new(),
            can_submit: true,
            can_review: false,
            can_revoke: false,
            requested_by: None,
            reviewed_by: None,
            reason: None,
            review_reason: None,
            updated_at: None,
            events: Vec::new(),
        },
        evidence_ledger_sha256: "abc123".to_owned(),
        capabilities: vec![Capability {
            id: "cap-finance".to_owned(),
            label: "Finance close".to_owned(),
            owner: "finance".to_owned(),
            package: "finance".to_owned(),
            scenarios: vec!["s1".to_owned()],
            gaps: Vec::new(),
            implementation_status: "implemented".to_owned(),
            implementation_gap: String::new(),
            gates: vec![("gate-1".to_owned(), "pending".to_owned())],
            observations: Vec::new(),
        }],
        scenarios: vec![Scenario {
            id: "s1".to_owned(),
            capability_ids: vec!["cap-finance".to_owned()],
            observation_ids: Vec::new(),
        }],
    }
}

fn sample_features() -> Vec<Feature> {
    vec![Feature {
        id: "finance".to_owned(),
        name: "Finance".to_owned(),
        state: "pilot".to_owned(),
        delivery: "holding".to_owned(),
        rollout: "pilot".to_owned(),
        version: 1,
        setup_ready: true,
        setup_checked: false,
        production_accepted: false,
        business_accepted: false,
        permitted: true,
        environment: "holding".to_owned(),
        reason: None,
        changed_at: None,
    }]
}

fn sample_health() -> PlatformHealth {
    PlatformHealth {
        generated_at: 1700000000000,
        actor_role: "platform-admin".to_owned(),
        control_health: Vec::new(),
        holdings: Vec::new(),
        total_holdings: 0,
        total_pending: 0,
        total_dead_letters: 0,
        total_claimed: 0,
    }
}

fn sample_usage() -> UsageReport {
    let meter = Meter {
        ai_requests: 1234,
        ai_input_tokens: 10000,
        ai_output_tokens: 4000,
        storage_bytes: 2048,
        storage_file_count: 7,
        storage_average_daily_bytes: None,
    };
    let empty = Meter {
        ai_requests: 0,
        ai_input_tokens: 0,
        ai_output_tokens: 0,
        storage_bytes: 0,
        storage_file_count: 0,
        storage_average_daily_bytes: None,
    };
    UsageReport {
        month: "2026-12".to_owned(),
        scope: UsageScope::Holding,
        holdings: vec![HoldingUsage {
            holding_id: "acme".to_owned(),
            holding_slug: "acme".to_owned(),
            holding_name: "Acme Holding".to_owned(),
            companies: vec![CompanyUsage {
                company_id: "co-1".to_owned(),
                company_name: "Acme Co".to_owned(),
                branches: vec![BranchUsage {
                    branch_id: "bkk".to_owned(),
                    branch_name: "Bangkok".to_owned(),
                    totals: meter.clone(),
                }],
                unassigned: empty,
                totals: meter.clone(),
            }],
            totals: meter,
            sandbox_storage_preview: None,
            meter_coverage: None,
            seat_usage: None,
        }],
        items: Vec::new(),
        measured: true,
        coverage: None,
        accounts: Vec::new(),
        unavailable: Vec::new(),
    }
}

fn sample_directory() -> DirectoryData {
    DirectoryData {
        connections: vec![DirConnection {
            id: "conn-1".to_owned(),
            name: "Main AD".to_owned(),
            provider: "active_directory".to_owned(),
            version: 4,
            write_enabled: true,
            tested_version: Some(4),
            inventory_objects: Some(2),
            inventory_provider_version: Some("p1".to_owned()),
            inventory_observed_at: Some(5),
            mappings: 1,
        }],
        jobs: vec![DirJob {
            id: "job-1".to_owned(),
            connection_id: "conn-1".to_owned(),
            status: "completed".to_owned(),
            version: 2,
            created_at: 1000,
            last_error: None,
            review_id: None,
            approval_mode: None,
        }],
        cases: vec![DirCase {
            id: "case-1".to_owned(),
            name: "Ada".to_owned(),
            kind: "offboarding".to_owned(),
            effective_at: 2000,
            account_ids: vec!["acct-1".to_owned()],
        }],
        can_apply: true,
        can_manage: true,
        can_review: true,
    }
}

fn sample_resources() -> ResourcesData {
    ResourcesData {
        packages: vec![ResPackage {
            id: "app-1".to_owned(),
            person_id: "p-1".to_owned(),
            package_id: "pkg-standard".to_owned(),
            package_revision: 3,
            source_kind: "position".to_owned(),
            active: true,
            created_at: 1700000000000,
            valid_until: Some(1800000000000),
            ended_at: None,
        }],
        operations: vec![ResOperation {
            id: "op-1".to_owned(),
            status: "retry".to_owned(),
            version: 2,
            last_error: Some("PROVISIONING_RETRY_REQUIRED".to_owned()),
            steps: 2,
            reviews_pending: 1,
            created_at: 1700000001000,
        }],
    }
}

fn sample_settings() -> SettingsData {
    SettingsData {
        mappings: vec![SetMapping {
            id: "map-1".to_owned(),
            connection_id: "conn-1".to_owned(),
            group_id: "g-ops".to_owned(),
            role_id: "role-admin".to_owned(),
            scope_kind: "branch".to_owned(),
            scope_node_id: Some("br-1".to_owned()),
            valid_until: 1800000000000,
            version: 2,
            status: "active".to_owned(),
        }],
        groups: vec![SetGroup {
            connection_id: "conn-1".to_owned(),
            external_id: "g-ops".to_owned(),
            name: "Ops".to_owned(),
            preview: false,
        }],
        roles: vec![SetRole {
            id: "role-admin".to_owned(),
            name: "Admin".to_owned(),
            revision: Some(7),
        }],
        nodes: vec![SetNode {
            id: "br-1".to_owned(),
            name: "Main branch".to_owned(),
            kind: "branch".to_owned(),
            branch_id: Some("br-1".to_owned()),
        }],
        can_manage: true,
    }
}

#[derive(Clone)]
struct Fake {
    entries: Vec<Entry>,
    assignments: Vec<Assignment>,
    agents: AgentPage,
    snapshot: AccessSnapshot,
    queue: ApprovalQueue,
    ai: AiOverview,
    push: PushSettings,
    exec: ExecutiveLibrary,
    readiness: Readiness,
    directory: DirectoryData,
    resources: ResourcesData,
    settings: SettingsData,
    features: Vec<Feature>,
    health: PlatformHealth,
    usage: UsageReport,
    fail: Option<ItError>,
    revokes: Arc<AtomicUsize>,
    revoke_fail: Option<ItError>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            entries: vec![sample_entry(), sample_group()],
            assignments: vec![sample_assignment(), sample_revoked()],
            agents: sample_agents(),
            snapshot: sample_snapshot(),
            queue: sample_queue(),
            ai: sample_ai(),
            push: sample_push(),
            exec: sample_exec(),
            readiness: sample_readiness(),
            directory: sample_directory(),
            resources: sample_resources(),
            settings: sample_settings(),
            features: sample_features(),
            health: sample_health(),
            usage: sample_usage(),
            fail: None,
            revokes: Arc::new(AtomicUsize::new(0)),
            revoke_fail: None,
        }
    }

    fn empty() -> Self {
        Self {
            entries: Vec::new(),
            assignments: Vec::new(),
            agents: AgentPage {
                catalog: Vec::new(),
                versions: Vec::new(),
                pools: Vec::new(),
                assignments: Vec::new(),
                invocations: Vec::new(),
                sessions: Vec::new(),
            },
            snapshot: sample_snapshot(),
            queue: ApprovalQueue {
                evaluated_at: 1700000000000,
                approvals: Vec::new(),
            },
            ai: AiOverview {
                connections: Vec::new(),
                selection: AiSelectionView {
                    version: 1,
                    mode: "deployment".to_owned(),
                    text_connection_id: None,
                    image_connection_id: None,
                    image_mode: "default".to_owned(),
                    home_ai_name: "AI".to_owned(),
                },
                deployment_available: false,
                key_storage_ready: false,
                usage: Vec::new(),
            },
            push: sample_push(),
            exec: ExecutiveLibrary {
                can_create: false,
                eligible: false,
                reports: Vec::new(),
            },
            readiness: sample_readiness(),
            directory: DirectoryData {
                connections: Vec::new(),
                jobs: Vec::new(),
                cases: Vec::new(),
                can_apply: false,
                can_manage: false,
                can_review: false,
            },
            resources: ResourcesData {
                packages: Vec::new(),
                operations: Vec::new(),
            },
            settings: SettingsData {
                mappings: Vec::new(),
                groups: Vec::new(),
                roles: Vec::new(),
                nodes: Vec::new(),
                can_manage: false,
            },
            features: Vec::new(),
            health: sample_health(),
            usage: sample_usage(),
            fail: None,
            revokes: Arc::new(AtomicUsize::new(0)),
            revoke_fail: None,
        }
    }

    fn failing(error: ItError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

fn ok<T>(fail: &Option<ItError>, value: T) -> Result<T, ItError> {
    match fail {
        Some(error) => Err(error.clone()),
        None => Ok(value),
    }
}

impl ItPort for Fake {
    fn list_entries<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        let page = EntryPage {
            items: self.entries.clone(),
            total: self.entries.len() as i64,
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, page) })
    }

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        let found = self.entries.iter().find(|entry| entry.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            let entry = match ok(&fail, found)? {
                Some(entry) => entry,
                None => return Ok(None),
            };
            let mine = entry.id == "person:p-1";
            Ok(Some(EntryDetail {
                assignments: if mine {
                    vec![sample_assignment()]
                } else {
                    Vec::new()
                },
                linked: if mine {
                    vec![sample_group()]
                } else {
                    Vec::new()
                },
                entry,
            }))
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        let page = AssignmentPage {
            items: self.assignments.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, page) })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        let found = self
            .assignments
            .iter()
            .find(|item| item.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, found) })
    }

    fn revoke_assignment<'a>(
        &'a self,
        _assignment: &'a Assignment,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, ()> {
        self.revokes.fetch_add(1, Ordering::SeqCst);
        let fail = self.revoke_fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(()),
            }
        })
    }

    fn get_access_snapshot<'a>(&'a self) -> Fut<'a, AccessSnapshot> {
        let value = self.snapshot.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_agents<'a>(&'a self) -> Fut<'a, AgentPage> {
        let page = self.agents.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, page) })
    }

    fn get_agent_record<'a>(
        &'a self,
        kind: AgentKind,
        id: &'a str,
    ) -> Fut<'a, Option<AgentDetail>> {
        let page = self.agents.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            let found = match kind {
                AgentKind::Version => page
                    .versions
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Version),
                AgentKind::Pool => page
                    .pools
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Pool),
                AgentKind::Assignment => page
                    .assignments
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Assignment),
                AgentKind::Invocation => page
                    .invocations
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Invocation),
                AgentKind::Session => page
                    .sessions
                    .into_iter()
                    .find(|row| row.id == id)
                    .map(AgentDetail::Session),
            };
            ok(&fail, found)
        })
    }

    fn list_approvals<'a>(&'a self) -> Fut<'a, ApprovalQueue> {
        let value = self.queue.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn ai_overview<'a>(&'a self) -> Fut<'a, AiOverview> {
        let value = self.ai.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_notification_settings<'a>(&'a self) -> Fut<'a, PushSettings> {
        let value = self.push.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_executive_reports<'a>(&'a self) -> Fut<'a, ExecutiveLibrary> {
        let value = self.exec.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_readiness<'a>(&'a self) -> Fut<'a, Readiness> {
        let value = self.readiness.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_pilot_features<'a>(&'a self) -> Fut<'a, Vec<Feature>> {
        let value = self.features.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_platform_health<'a>(&'a self) -> Fut<'a, PlatformHealth> {
        let value = self.health.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_usage<'a>(&'a self, _month: &'a str) -> Fut<'a, UsageReport> {
        let value = self.usage.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData> {
        let value = self.directory.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_resources<'a>(&'a self) -> ResFut<'a, ResourcesData> {
        let value = self.resources.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn list_settings<'a>(&'a self) -> SetFut<'a, SettingsData> {
        let value = self.settings.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }

    fn get_platform_usage<'a>(
        &'a self,
        _month: &'a str,
        _holding_id: Option<&'a str>,
    ) -> Fut<'a, UsageReport> {
        let value = self.usage.clone();
        let fail = self.fail.clone();
        Box::pin(async move { ok(&fail, value) })
    }
}

#[derive(Clone)]
struct Latch<T> {
    state: Arc<Mutex<LatchState<T>>>,
}

struct LatchState<T> {
    value: Option<Result<T, ItError>>,
    waker: Option<std::task::Waker>,
}

#[derive(Clone)]
struct Held<T> {
    state: Arc<Mutex<LatchState<T>>>,
}

impl<T> Latch<T> {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(LatchState {
                value: None,
                waker: None,
            })),
        }
    }

    fn held(&self) -> Held<T> {
        Held {
            state: self.state.clone(),
        }
    }

    fn open(&self, value: Result<T, ItError>) {
        let waker = {
            let mut state = self.state.lock().unwrap();
            state.value = Some(value);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl<T: Clone> std::future::Future for Held<T> {
    type Output = Result<T, ItError>;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let mut state = self.state.lock().unwrap();
        match &state.value {
            Some(value) => std::task::Poll::Ready(value.clone()),
            None => {
                state.waker = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
    }
}

struct HeldFake {
    inner: Fake,
    gate: Latch<Option<Assignment>>,
}

impl ItPort for HeldFake {
    fn list_entries<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        self.inner.list_entries(cursor)
    }

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        self.inner.get_entry(id)
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        self.inner.list_assignments()
    }

    fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(self.gate.held())
    }

    fn revoke_assignment<'a>(
        &'a self,
        assignment: &'a Assignment,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        self.inner.revoke_assignment(assignment, reason, key)
    }
}

#[derive(Clone)]
struct SwapProps {
    port: Port,
    id: String,
    slot: Arc<Mutex<Option<Signal<Port>>>>,
}

impl PartialEq for SwapProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port && self.id == other.id
    }
}

fn swap_root(props: SwapProps) -> Element {
    let live = use_signal(|| props.port.clone());
    *props.slot.lock().unwrap() = Some(live);
    let current = live.read().clone();
    AssignmentRecord(current.0, "acme".to_owned(), props.id)
}

type Swap = Arc<Mutex<Option<Signal<Port>>>>;

fn start_swap(
    port: Port,
    id: &str,
) -> (VirtualDom, Tree, Rendered, Swap) {
    install();
    let slot: Swap = Arc::new(Mutex::new(None));
    let props = SwapProps {
        port,
        id: id.to_owned(),
        slot: slot.clone(),
    };
    let mut dom = VirtualDom::new_with_props(swap_root, props);
    let mut tree = Tree::new();
    let mut out = Rendered::default();
    let mutations = dom.rebuild_to_vec();
    collect(&mut out, &mutations);
    tree.apply(mutations);
    pump(&mut dom, &mut tree, &mut out);
    (dom, tree, out, slot)
}

fn swap_port(slot: &Swap, port: Port) {
    let mut live = slot.lock().unwrap().clone().expect("port signal");
    live.set(port);
}

#[test]
fn entry_list_renders_rows() {
    let rendered = render(entry_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Access entries");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "person · active");
    assert_has(&rendered, "Ops");
    assert_has(&rendered, "Showing 2 of 2 entries");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn entry_record_renders_detail() {
    let rendered = render(entry_record_root, props(Fake::sample(), "person:p-1"));
    assert_has(&rendered, "Access entry record");
    assert_has(&rendered, "ada@example.test");
    assert_has(&rendered, "granted");
    assert_has(&rendered, "role-admin");
    assert_has(&rendered, "Assignments");
    assert_has(&rendered, "Linked records");
}

#[test]
fn entry_record_missing_shows_not_found() {
    let rendered = render(entry_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Entry not found");
    assert_lacks(&rendered, "ada@example.test");
}

#[test]
fn entry_list_empty_shows_empty_state() {
    let rendered = render(entry_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No access entries yet");
    assert_has(&rendered, "Showing 0 of 0 entries");
}

#[test]
fn entry_list_unauthorized_shows_sign_in() {
    let rendered = render(
        entry_list_root,
        props(Fake::failing(ItError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Ada");
}

#[test]
fn entry_list_denied_shows_permission_message_without_sign_in() {
    let rendered = render(
        entry_list_root,
        props(
            Fake::failing(ItError::Denied(
                "This module is unavailable for the current role.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "This module is unavailable for the current role.");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
    assert_lacks(&rendered, "Ada");
}

#[test]
fn approval_list_denied_shows_permission_message_without_sign_in() {
    let rendered = render(
        approval_root,
        props(
            Fake::failing(ItError::Denied(
                "This module is unavailable for the current role.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "This module is unavailable for the current role.");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
}

#[test]
fn assignment_list_conflict_shows_reload_message_with_retry() {
    let rendered = render(
        assignment_list_root,
        props(
            Fake::failing(ItError::Conflict(
                "Your current identity or selected role changed. Reload before retrying."
                    .to_owned(),
            )),
            "",
        ),
    );
    assert_has(
        &rendered,
        "Your current identity or selected role changed. Reload before retrying.",
    );
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "role-admin");
}

#[test]
fn notifications_denied_shows_server_message_without_sign_in() {
    let rendered = render(
        notif_root,
        props(
            Fake::failing(ItError::Denied(
                "Your current authority changed. Reload before retrying.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(
        &rendered,
        "Your current authority changed. Reload before retrying.",
    );
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
}

#[test]
fn entry_record_unavailable_shows_error() {
    let rendered = render(
        entry_record_root,
        props(
            Fake::failing(ItError::Unavailable("entry service down".to_owned())),
            "person:p-1",
        ),
    );
    assert_has(&rendered, "entry service down");
    assert_lacks(&rendered, "ada@example.test");
}

#[test]
fn assignment_list_renders_rows() {
    let rendered = render(assignment_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Assignments");
    assert_has(&rendered, "role-admin");
    assert_has(&rendered, "u-1 · company");
    assert_has(&rendered, "role-viewer");
    assert_has(&rendered, "inactive");
}

#[test]
fn assignment_record_renders_detail_and_revoke() {
    let rendered = render(assignment_record_root, props(Fake::sample(), "as-1"));
    assert_has(&rendered, "Assignment record");
    assert_has(&rendered, "role-admin");
    assert_has(&rendered, "Revoke assignment");
    assert_has(&rendered, "Revoke reason");
}

#[test]
fn assignment_record_inactive_shows_no_action() {
    let rendered = render(assignment_record_root, props(Fake::sample(), "as-2"));
    assert_has(&rendered, "role-viewer");
    assert_has(&rendered, "already inactive");
    assert_lacks(&rendered, "Revoke assignment");
}

#[test]
fn assignment_record_missing_shows_not_found() {
    let rendered = render(
        assignment_record_root,
        props(Fake::sample(), "gone"),
    );
    assert_has(&rendered, "Assignment not found");
    assert_lacks(&rendered, "role-admin");
}

#[test]
fn assignment_list_empty_shows_empty_state() {
    let rendered = render(assignment_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No assignments yet");
}

#[test]
fn agent_list_renders_versions() {
    let rendered = render(agent_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Admin agents");
    assert_has(&rendered, "Guardrail");
    assert_has(&rendered, "Version 2");
    assert_has(&rendered, "agent versions (1)");
}

#[test]
fn agent_record_renders_version_detail() {
    let rendered = render(
        agent_record_root,
        agent_props(Fake::sample(), "agent_version", "av-1"),
    );
    assert_has(&rendered, "Version av-1");
    assert_has(&rendered, "Guardrail");
    assert_has(&rendered, "Prompt content is not shown.");
}

#[test]
fn agent_record_missing_version_shows_not_found_without_fallback_or_actions() {
    let rendered = render(
        agent_record_root,
        agent_props(Fake::sample(), "agent_version", "gone"),
    );
    assert_has(&rendered, "Agent record not found");
    assert_lacks(&rendered, "Guardrail");
    assert_lacks(&rendered, "Prompt content is not shown.");
    assert_lacks(&rendered, "Revoke");
}

#[test]
fn agent_record_invalid_kind_shows_choose() {
    let rendered = render(
        agent_record_root,
        agent_props(Fake::sample(), "bogus", "av-1"),
    );
    assert_has(&rendered, "Choose a valid agent record");
    assert_lacks(&rendered, "Guardrail");
}

#[test]
fn agent_list_empty_shows_empty_state() {
    let rendered = render(agent_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No agent versions yet");
}

#[test]
fn access_setup_renders_sections() {
    let rendered = render(access_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Access setup");
    assert_has(&rendered, "Role settings");
    assert_has(&rendered, "Access request");
    assert_has(&rendered, "Create person");
    assert_has(&rendered, "Invite person");
}

#[test]
fn access_setup_unauthorized_shows_sign_in() {
    let rendered = render(
        access_root,
        props(Fake::failing(ItError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_lacks(&rendered, "Role settings");
}

#[test]
fn approval_section_renders_rows() {
    let rendered = render(approval_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Approval issues");
    assert_has(&rendered, "Expense claim · ex-1");
    assert_has(&rendered, "Leave request · lv-1");
    assert_has(&rendered, "Open approvals");
}

#[test]
fn ai_admin_section_renders_connections() {
    let rendered = render(ai_root, props(Fake::sample(), ""));
    assert_has(&rendered, "AI connections");
    assert_has(&rendered, "Connections (1)");
    assert_has(&rendered, "Zen");
}

#[test]
fn notifications_section_renders_preferences() {
    let rendered = render(notif_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Notification preferences");
    assert_has(&rendered, "Work assigned to me");
    assert_has(&rendered, "Save preferences");
}

#[test]
fn executive_section_renders_library() {
    let rendered = render(exec_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Executive report library");
    assert_has(&rendered, "Quarterly finance");
    assert_has(&rendered, "Finance · 3 widget(s) · version 2");
    assert_has(&rendered, "Owned");
}

#[test]
fn readiness_section_renders_summary() {
    let rendered = render(ready_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Company acceptance");
    assert_has(&rendered, "Release acceptance");
    assert_has(&rendered, "Missing evidence");
    assert_has(&rendered, "Security review");
    assert_has(&rendered, "Finance close");
}

#[test]
fn usage_section_renders_totals() {
    let rendered = render(usage_root, props(Fake::sample(), ""));
    assert_has(&rendered, "AI requests");
    assert_has(&rendered, "1,234");
    assert_has(&rendered, "Acme Holding");
    assert_has(&rendered, "Company and branch breakdown");
}

#[test]
fn platform_usage_renders_customer_holdings() {
    let rendered = render(platform_usage_root, props(Fake::sample(), ""));
    assert_has(&rendered, "AI requests");
    assert_has(&rendered, "Acme Holding");
    assert_has(&rendered, "Customer holdings");
}

struct DirectoryOnly;

impl ItPort for DirectoryOnly {
    fn list_entries<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        Box::pin(async { Err(ItError::Unauthorized) })
    }

    fn get_entry<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        Box::pin(async { Ok(None) })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        Box::pin(async { Err(ItError::Unauthorized) })
    }

    fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async { Ok(None) })
    }

    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData> {
        Box::pin(async { Ok(sample_directory()) })
    }
}

#[test]
fn it_home_renders_tiles_and_sections() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Technology home");
    assert_has(&rendered, "Access entries");
    assert_has(&rendered, "Open approvals");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "role-admin");
    assert_has(&rendered, "Main AD");
}

#[test]
fn it_home_directory_only_is_not_reported_as_none_open() {
    let directory_props = RootProps {
        port: Port(Arc::new(DirectoryOnly)),
        slug: "acme".to_owned(),
        id: String::new(),
        kind: String::new(),
        month: "2026-12".to_owned(),
    };
    let rendered = render(home_root, directory_props);
    assert_has(&rendered, "Main AD");
    assert_lacks(&rendered, "No Technology sections are open to your access");
    assert_lacks(&rendered, "Access entries");
}

#[test]
fn it_home_denied_shows_no_sections_open() {
    let rendered = render(
        home_root,
        props(Fake::failing(ItError::Unauthorized), ""),
    );
    assert_has(&rendered, "No Technology sections are open to your access");
    assert_lacks(&rendered, "Access entries");
}

#[test]
fn it_suite_renders_tabs() {
    let rendered = render(suite_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Home");
    assert_has(&rendered, "People & access");
    assert_has(&rendered, "Assignments");
    assert_has(&rendered, "Agents");
    assert_has(&rendered, "Access setup");
    assert_has(&rendered, "Approvals");
    assert_has(&rendered, "AI providers");
    assert_has(&rendered, "Notifications");
    assert_has(&rendered, "Executive reports");
    assert_has(&rendered, "Readiness");
    assert_has(&rendered, "Usage");
    assert_has(&rendered, "Technology home");
}

struct Restricted {
    inner: Fake,
}

impl ItPort for Restricted {
    fn list_entries<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        self.inner.list_entries(cursor)
    }

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        self.inner.get_entry(id)
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        self.inner.list_assignments()
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        self.inner.get_assignment(id)
    }

    fn get_access_snapshot<'a>(&'a self) -> Fut<'a, AccessSnapshot> {
        let mut snapshot = self.inner.snapshot.clone();
        snapshot.can_apply = false;
        Box::pin(async move { Ok(snapshot) })
    }

    fn list_agents<'a>(&'a self) -> Fut<'a, AgentPage> {
        Box::pin(async {
            Err(ItError::Denied(
                "This module is unavailable for the current role.".to_owned(),
            ))
        })
    }

    fn list_approvals<'a>(&'a self) -> Fut<'a, ApprovalQueue> {
        self.inner.list_approvals()
    }

    fn ai_overview<'a>(&'a self) -> Fut<'a, AiOverview> {
        self.inner.ai_overview()
    }

    fn get_notification_settings<'a>(&'a self) -> Fut<'a, PushSettings> {
        self.inner.get_notification_settings()
    }

    fn list_executive_reports<'a>(&'a self) -> Fut<'a, ExecutiveLibrary> {
        self.inner.list_executive_reports()
    }

    fn get_readiness<'a>(&'a self) -> Fut<'a, Readiness> {
        self.inner.get_readiness()
    }

    fn get_usage<'a>(&'a self, month: &'a str) -> Fut<'a, UsageReport> {
        self.inner.get_usage(month)
    }

    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData> {
        self.inner.list_directory()
    }

    fn list_resources<'a>(&'a self) -> ResFut<'a, ResourcesData> {
        self.inner.list_resources()
    }

    fn list_settings<'a>(&'a self) -> SetFut<'a, SettingsData> {
        self.inner.list_settings()
    }
}

#[test]
fn it_suite_role_restricted_hides_denied_tabs_and_navigates_open_sections() {
    let restricted_props = RootProps {
        port: Port(Arc::new(Restricted {
            inner: Fake::sample(),
        })),
        slug: "acme".to_owned(),
        id: String::new(),
        kind: String::new(),
        month: "2026-12".to_owned(),
    };
    let (mut dom, mut tree, out) = start(suite_root, restricted_props);
    assert_has(&out, "Technology home");
    let shown = tree.text_of(0);
    for label in [
        "Home",
        "People & access",
        "Assignments",
        "Directory",
        "Resources",
        "Access settings",
        "Approvals",
        "AI providers",
        "Notifications",
        "Executive reports",
        "Readiness",
        "Usage",
    ] {
        assert!(shown.contains(label), "missing open tab {label:?}");
    }
    assert!(!shown.contains("Agents"), "denied Agents tab rendered");
    assert!(
        !shown.contains("Access setup"),
        "denied Access setup tab rendered"
    );
    press(&mut dom, &tree, "Approvals");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_has(&leg, "Approval oversight");
    let navigated = tree.text_of(0);
    assert!(navigated.contains("Approval oversight"));
    assert!(!navigated.contains("Admin agents"));
    assert!(!navigated.contains("Agents"));
    assert!(!navigated.contains("Access setup"));
}

#[test]
fn access_setup_denied_role_hides_protected_controls_and_snapshot_data() {
    let mut denied_fake = Fake::sample();
    denied_fake.snapshot.can_apply = false;
    let denied = render(access_root, props(denied_fake, ""));
    assert_has(&denied, "Access setup is not open to your access");
    assert_has(&denied, "iam.access.apply");
    assert_lacks(&denied, "Edit custom role");
    assert_lacks(&denied, "Invite person");
    assert_lacks(&denied, "Review role");
    assert_lacks(&denied, "iam.roles.manage");
    assert_lacks(&denied, "ada@example.test");
    assert_lacks(&denied, "Administrator");
    assert_lacks(&denied, "Read access");
    assert_lacks(&denied, "Bangkok");

    let granted = render(access_root, props(Fake::sample(), ""));
    assert_has(&granted, "Review role");
    assert_has(&granted, "iam.roles.manage");
    assert_has(&granted, "Read access");
}

#[test]
fn assignment_revoke_double_press_before_render_submits_once() {
    let fake = Fake::sample();
    let revokes = fake.revokes.clone();
    let (mut dom, mut tree, mut out) =
        start(assignment_record_root, props(fake, "as-1"));
    assert_has(&out, "Revoke assignment");
    fill(&mut dom, &mut tree, &mut out, "Left the company");
    press(&mut dom, &tree, "Revoke assignment");
    press(&mut dom, &tree, "Revoke assignment");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(revokes.load(Ordering::SeqCst), 1);
    assert_has(&leg, "Revoked. This assignment is now inactive.");
}

#[test]
fn assignment_revoke_unknown_outcome_blocks_second_submit() {
    let mut fake = Fake::sample();
    fake.revoke_fail = Some(ItError::Uncertain(
        "connection lost during revoke".to_owned(),
    ));
    let revokes = fake.revokes.clone();
    let (mut dom, mut tree, mut out) =
        start(assignment_record_root, props(fake, "as-1"));
    fill(&mut dom, &mut tree, &mut out, "Left the company");
    press(&mut dom, &tree, "Revoke assignment");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(revokes.load(Ordering::SeqCst), 1);
    assert_has(&leg, "Result unknown. Do not submit again yet.");
    assert_has(&leg, "Check current state");
    assert_lacks(&leg, "Revoked. This assignment is now inactive.");
    press(&mut dom, &tree, "Revoke assignment");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(revokes.load(Ordering::SeqCst), 1);
    assert_lacks(&leg, "Revoked. This assignment is now inactive.");
}

#[test]
fn assignment_revoke_denied_shows_rejected_copy_and_allows_retry() {
    let mut fake = Fake::sample();
    fake.revoke_fail = Some(ItError::Denied("revoke denied by policy".to_owned()));
    let revokes = fake.revokes.clone();
    let (mut dom, mut tree, mut out) =
        start(assignment_record_root, props(fake, "as-1"));
    fill(&mut dom, &mut tree, &mut out, "Left the company");
    press(&mut dom, &tree, "Revoke assignment");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(revokes.load(Ordering::SeqCst), 1);
    assert_has(&leg, "revoke denied by policy");
    assert_has(
        &leg,
        "This attempt was rejected and not saved. Your access does not permit this change.",
    );
    assert_lacks(&leg, "Revoked. This assignment is now inactive.");
    press(&mut dom, &tree, "Revoke assignment");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(revokes.load(Ordering::SeqCst), 2);
    assert_lacks(&leg, "Revoked. This assignment is now inactive.");
}

#[test]
fn assignment_revoke_conflict_blocks_second_submit_until_reload() {
    let mut fake = Fake::sample();
    fake.revoke_fail = Some(ItError::Conflict(
        "assignment version changed".to_owned(),
    ));
    let revokes = fake.revokes.clone();
    let (mut dom, mut tree, mut out) =
        start(assignment_record_root, props(fake, "as-1"));
    fill(&mut dom, &mut tree, &mut out, "Left the company");
    press(&mut dom, &tree, "Revoke assignment");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(revokes.load(Ordering::SeqCst), 1);
    assert_has(
        &leg,
        "This changed since it was loaded. Reload the current state, then review again.",
    );
    assert_has(&leg, "assignment version changed");
    assert_has(&leg, "Reload current state");
    assert_lacks(&leg, "Check current state");
    assert_lacks(&leg, "Revoked. This assignment is now inactive.");
    press(&mut dom, &tree, "Revoke assignment");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(revokes.load(Ordering::SeqCst), 1);
    assert_lacks(&leg, "Revoked. This assignment is now inactive.");
}

#[test]
fn assignment_record_swap_with_load_in_flight_never_presents_old_content_and_new_revoke_uses_new_scope() {
    let gate: Latch<Option<Assignment>> = Latch::new();
    let old = HeldFake {
        inner: Fake::sample(),
        gate: gate.clone(),
    };
    let old_revokes = old.inner.revokes.clone();
    let new_fake = Fake::sample();
    let new_revokes = new_fake.revokes.clone();
    let (mut dom, mut tree, out, slot) =
        start_swap(Port(Arc::new(old)), "as-1");
    assert_has(&out, "Loading…");
    let mut seen = out.texts.clone();
    swap_port(&slot, Port(Arc::new(new_fake)));
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_has(&leg, "role-admin");
    assert_lacks(&leg, "role-stale-old");
    seen.extend(leg.texts.iter().cloned());
    let mut stale = sample_assignment();
    stale.role = "role-stale-old".to_owned();
    gate.open(Ok(Some(stale)));
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_lacks(&leg, "role-stale-old");
    assert!(!seen.iter().any(|text| text.contains("role-stale-old")));
    assert!(!tree.text_of(0).contains("role-stale-old"));
    assert!(tree.text_of(0).contains("role-admin"));
    fill(&mut dom, &mut tree, &mut leg, "Left the company");
    press(&mut dom, &tree, "Revoke assignment");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(new_revokes.load(Ordering::SeqCst), 1);
    assert_eq!(old_revokes.load(Ordering::SeqCst), 0);
    assert_has(&leg, "Revoked. This assignment is now inactive.");
}

#[test]
fn assignment_record_swap_with_load_in_flight_never_presents_old_error() {
    let gate: Latch<Option<Assignment>> = Latch::new();
    let old = HeldFake {
        inner: Fake::sample(),
        gate: gate.clone(),
    };
    let (mut dom, mut tree, out, slot) =
        start_swap(Port(Arc::new(old)), "as-1");
    assert_has(&out, "Loading…");
    let mut seen = out.texts.clone();
    swap_port(&slot, Port(Arc::new(Fake::sample())));
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_has(&leg, "role-admin");
    seen.extend(leg.texts.iter().cloned());
    gate.open(Err(ItError::Denied("stale-old-denied".to_owned())));
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_lacks(&leg, "stale-old-denied");
    assert!(!seen.iter().any(|text| text.contains("stale-old-denied")));
    assert!(!tree.text_of(0).contains("stale-old-denied"));
    assert!(tree.text_of(0).contains("role-admin"));
}

#[test]
fn assignment_record_after_success_denied_swap_clears_detail_and_recovers_without_wrong_revoke() {
    let first = Fake::sample();
    let first_revokes = first.revokes.clone();
    let denied = Fake::failing(ItError::Denied(
        "assignment detail denied after swap".to_owned(),
    ));
    let denied_revokes = denied.revokes.clone();
    let recovered = Fake::sample();
    let recovered_revokes = recovered.revokes.clone();
    let denied_port = Port(Arc::new(denied));
    let recovered_port = Port(Arc::new(recovered));
    let (mut dom, mut tree, out, slot) = start_swap(Port(Arc::new(first)), "as-1");
    assert_has(&out, "role-admin");
    let shown = tree.text_of(0);
    assert!(shown.contains("role-admin"), "initial detail missing: {shown}");
    assert!(
        shown.contains("Revoke assignment"),
        "initial revoke action missing: {shown}"
    );
    swap_port(&slot, denied_port);
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_has(&leg, "assignment detail denied after swap");
    let denied_live = tree.text_of(0);
    assert!(
        denied_live.contains("assignment detail denied after swap"),
        "denied detail missing in live tree: {denied_live}"
    );
    assert!(
        !denied_live.contains("role-admin"),
        "previous record leaked after denied swap: {denied_live}"
    );
    assert!(
        !denied_live.contains("Revoke assignment"),
        "previous revoke action leaked after denied swap: {denied_live}"
    );
    assert!(
        !denied_live.contains("Revoke reason"),
        "previous revoke form leaked after denied swap: {denied_live}"
    );
    assert!(
        tree.live().into_iter().all(|idx| {
            tree.els[idx].tag != "button" || tree.text_of(idx).trim() != "Revoke assignment"
        }),
        "revoke button remains pressable after denied swap"
    );
    assert_eq!(first_revokes.load(Ordering::SeqCst), 0);
    assert_eq!(denied_revokes.load(Ordering::SeqCst), 0);
    swap_port(&slot, recovered_port);
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_has(&leg, "role-admin");
    let recovered_live = tree.text_of(0);
    assert!(
        recovered_live.contains("role-admin"),
        "recovered detail missing in live tree: {recovered_live}"
    );
    assert!(
        !recovered_live.contains("assignment detail denied after swap"),
        "denied message persisted after recovery: {recovered_live}"
    );
    fill(&mut dom, &mut tree, &mut leg, "Left the company");
    press(&mut dom, &tree, "Revoke assignment");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(recovered_revokes.load(Ordering::SeqCst), 1);
    assert_eq!(first_revokes.load(Ordering::SeqCst), 0);
    assert_eq!(denied_revokes.load(Ordering::SeqCst), 0);
    assert_has(&leg, "Revoked. This assignment is now inactive.");
}

fn fill_labeled(dom: &mut VirtualDom, tree: &mut Tree, out: &mut Rendered, label: &str, value: &str) {
    let node = tree
        .live()
        .into_iter()
        .find(|idx| tree.els[*idx].attrs.iter().any(|(_, found)| found == label))
        .expect("labeled element");
    let id = tree.id_of(node);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
    pump(dom, tree, out);
}

fn sample_gpo_overview(can_manage: bool) -> GpoOverview {
    GpoOverview {
        rules: vec![GpoRule {
            id: "rule-1".to_owned(),
            target_kind: "position".to_owned(),
            target_id: "pos-1".to_owned(),
            target_name: "Operations Manager".to_owned(),
            version: 3,
            revision: 2,
            connection_id: "conn-1".to_owned(),
            gpo_id: "gpo-1".to_owned(),
            user_filter_group_id: "grp-1".to_owned(),
            computer_target_ou_id: "ou-1".to_owned(),
            active: true,
            directory_status: "pending".to_owned(),
            legacy_position_id: "pos-1".to_owned(),
        }],
        tasks: vec![GpoTask {
            position_id: "pos-1".to_owned(),
            position_name: "Operations Manager".to_owned(),
            version: 5,
            policy_version: 3,
            status: "pending".to_owned(),
            mapping_count: 1,
            verified_count: 0,
        }],
        can_manage,
    }
}

struct PoliciesFake {
    overview: GpoOverview,
    previews: Arc<AtomicUsize>,
    publishes: Arc<AtomicUsize>,
}

impl PoliciesFake {
    fn writer() -> Self {
        Self {
            overview: sample_gpo_overview(true),
            previews: Arc::new(AtomicUsize::new(0)),
            publishes: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn reader() -> Self {
        Self {
            overview: sample_gpo_overview(false),
            previews: Arc::new(AtomicUsize::new(0)),
            publishes: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl ItPort for PoliciesFake {
    fn list_entries<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        Box::pin(async { Err(ItError::Unauthorized) })
    }

    fn get_entry<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        Box::pin(async { Ok(None) })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        Box::pin(async { Err(ItError::Unauthorized) })
    }

    fn get_assignment<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async { Ok(None) })
    }

    fn list_gpo_overview<'a>(&'a self) -> GpoFut<'a, GpoOverview> {
        let overview = self.overview.clone();
        Box::pin(async move { Ok(overview) })
    }

    fn preview_gpo_policy<'a>(&'a self, _input: &'a GpoPolicyInput) -> GpoFut<'a, GpoPreview> {
        self.previews.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {
            Ok(GpoPreview {
                token: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                    .to_owned(),
                expires_at: 1700000600000,
                target_name: "Operations Manager".to_owned(),
                positions: vec![GpoPosition {
                    id: "pos-1".to_owned(),
                    title: "Operations Manager".to_owned(),
                }],
                holders: vec![GpoHolder {
                    person_id: "p-1".to_owned(),
                    engagement_id: "e-1".to_owned(),
                    name: "Ada".to_owned(),
                    account_ids: vec!["acct-1".to_owned()],
                }],
                changes: GpoChanges {
                    add: vec!["acct-1".to_owned()],
                    remove: Vec::new(),
                    retained: Vec::new(),
                },
            })
        })
    }

    fn publish_gpo_policy<'a>(
        &'a self,
        _input: &'a GpoPolicyInput,
        _token: &'a str,
        _key: &'a str,
    ) -> GpoFut<'a, GpoReceipt> {
        self.publishes.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {
            Ok(GpoReceipt {
                position_id: "pos-1".to_owned(),
                version: 4,
                revision: 3,
                queued: 1,
                awaiting_account_linkage: 0,
                directory_status: "pending".to_owned(),
                endpoint_status: "unconfirmed".to_owned(),
            })
        })
    }
}

fn policies_props(fake: PoliciesFake) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        slug: "acme".to_owned(),
        id: String::new(),
        kind: String::new(),
        month: "2026-12".to_owned(),
    }
}

#[test]
fn policies_section_writer_sees_preview_then_publish() {
    let fake = PoliciesFake::writer();
    let previews = fake.previews.clone();
    let publishes = fake.publishes.clone();
    let (mut dom, mut tree, mut out) = start(policies_root, policies_props(fake));
    assert_has(&out, "Operations Manager");
    assert_has(&out, "Publish a position policy");
    assert_has(&out, "Preview change");
    fill_labeled(&mut dom, &mut tree, &mut out, "Connection ID", "conn-1");
    fill_labeled(&mut dom, &mut tree, &mut out, "Group Policy ID", "gpo-9");
    fill_labeled(
        &mut dom,
        &mut tree,
        &mut out,
        "User filter group ID",
        "grp-1",
    );
    fill_labeled(
        &mut dom,
        &mut tree,
        &mut out,
        "Computer target OU ID",
        "ou-1",
    );
    fill(&mut dom, &mut tree, &mut out, "Map the operations GPO");
    press(&mut dom, &tree, "Preview change");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_has(&leg, "Preview");
    assert_has(&leg, "Ada");
    assert_has(&leg, "Publish policy");
    press(&mut dom, &tree, "Publish policy");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(previews.load(Ordering::SeqCst), 1);
    assert_eq!(publishes.load(Ordering::SeqCst), 1);
    assert_has(&leg, "published at version 4");
    assert_has(&leg, "1 holder(s) queued");
    assert_has(&leg, "0 awaiting account linkage");
}

#[test]
fn policies_section_unconfirmed_version_blocks_preview() {
    let mut fake = PoliciesFake::writer();
    let mut duplicate = fake.overview.rules[0].clone();
    duplicate.id = "rule-2".to_owned();
    duplicate.version = 4;
    fake.overview.rules.push(duplicate);
    let previews = fake.previews.clone();
    let publishes = fake.publishes.clone();
    let (mut dom, mut tree, mut out) = start(policies_root, policies_props(fake));
    assert_has(&out, "policy version can't be confirmed");
    fill_labeled(&mut dom, &mut tree, &mut out, "Connection ID", "conn-1");
    fill_labeled(&mut dom, &mut tree, &mut out, "Group Policy ID", "gpo-9");
    fill_labeled(
        &mut dom,
        &mut tree,
        &mut out,
        "User filter group ID",
        "grp-1",
    );
    fill_labeled(
        &mut dom,
        &mut tree,
        &mut out,
        "Computer target OU ID",
        "ou-1",
    );
    fill(&mut dom, &mut tree, &mut out, "Map the operations GPO");
    press(&mut dom, &tree, "Preview change");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(previews.load(Ordering::SeqCst), 0);
    assert_eq!(publishes.load(Ordering::SeqCst), 0);
    assert_lacks(&leg, "Publish policy");
}

#[test]
fn policies_section_initial_zero_policy_version_allows_preview() {
    let mut fake = PoliciesFake::writer();
    fake.overview.rules.clear();
    fake.overview.tasks[0].policy_version = 0;
    let previews = fake.previews.clone();
    let publishes = fake.publishes.clone();
    let (mut dom, mut tree, mut out) = start(policies_root, policies_props(fake));
    assert_lacks(&out, "policy version can't be confirmed");
    fill_labeled(&mut dom, &mut tree, &mut out, "Connection ID", "conn-1");
    fill_labeled(&mut dom, &mut tree, &mut out, "Group Policy ID", "gpo-9");
    fill_labeled(
        &mut dom,
        &mut tree,
        &mut out,
        "User filter group ID",
        "grp-1",
    );
    fill_labeled(
        &mut dom,
        &mut tree,
        &mut out,
        "Computer target OU ID",
        "ou-1",
    );
    fill(&mut dom, &mut tree, &mut out, "Map the operations GPO");
    press(&mut dom, &tree, "Preview change");
    let mut leg = Rendered::default();
    pump(&mut dom, &mut tree, &mut leg);
    assert_eq!(previews.load(Ordering::SeqCst), 1);
    assert_eq!(publishes.load(Ordering::SeqCst), 0);
    assert_has(&leg, "Preview");
    assert_has(&leg, "Ada");
}

#[test]
fn policies_section_reader_without_can_manage_sees_rules_only() {
    let fake = PoliciesFake::reader();
    let previews = fake.previews.clone();
    let publishes = fake.publishes.clone();
    let rendered = render(policies_root, policies_props(fake));
    assert_has(&rendered, "Operations Manager");
    assert_has(&rendered, "Position tasks");
    assert_lacks(&rendered, "Publish a position policy");
    assert_lacks(&rendered, "Preview change");
    assert_lacks(&rendered, "Publish policy");
    assert_eq!(previews.load(Ordering::SeqCst), 0);
    assert_eq!(publishes.load(Ordering::SeqCst), 0);
}
