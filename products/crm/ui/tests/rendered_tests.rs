use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_crm_product_ui::port::{
    Activity, ActivityChange, ActivityChangeContext, ActivityContext, ActivityPage,
    ActivityReceipt, ActivityRecipient,
    CaptureBranch, CaptureCampaign, CaptureContext, CrmError, CrmPort, Fut, Identities,
    IdentityAccount, IdentityContact, IdentityGuestLink, Lead, LeadCreate, LeadCreateReceipt,
    LeadPage, MarketingReportView, MarketingTouch, Opportunity, QualifyCustomer, ReportAccess,
    ReportBreak, ReportDefinition, ReportFilters, ReportMetric, ReportOption, ReportOutcome,
    ReportValue, ReportView, WorkEntry, lead_create_key,
};
use erpx_crm_product_ui::screens::{
    ActivityChangePanel, ActivityList, ActivityRecord, CrmHome, IdentitiesPanel, LeadCapture,
    LeadList, LeadRecord, MarketingReportsPanel, OpportunitiesPanel, OpportunityPanel,
    ReportsPanel, WorkPanel,
};

#[derive(Clone)]
struct Port(Arc<dyn CrmPort>);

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

fn home_root(props: RootProps) -> Element {
    CrmHome(props.port.0, props.holding_slug)
}

fn lead_list_root(props: RootProps) -> Element {
    LeadList(props.port.0, props.holding_slug)
}

fn lead_record_root(props: RootProps) -> Element {
    LeadRecord(props.port.0, props.holding_slug, props.id)
}

fn activity_list_root(props: RootProps) -> Element {
    ActivityList(props.port.0, props.holding_slug, props.id)
}

fn activity_record_root(props: RootProps) -> Element {
    ActivityRecord(props.port.0, props.holding_slug, props.id)
}

fn opportunity_root(props: RootProps) -> Element {
    OpportunityPanel(props.port.0, props.holding_slug, props.id)
}

fn opportunities_root(props: RootProps) -> Element {
    OpportunitiesPanel(props.port.0, props.holding_slug)
}

fn activity_change_root(props: RootProps) -> Element {
    ActivityChangePanel(props.port.0, props.holding_slug, props.id)
}

fn capture_root(props: RootProps) -> Element {
    LeadCapture(props.port.0, props.holding_slug, Callback::new(|_| {}))
}

#[derive(Clone)]
struct CaptureSwapProps {
    port: Port,
    slot: Arc<Mutex<Option<Signal<Port>>>>,
}

impl PartialEq for CaptureSwapProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port
    }
}

fn capture_swap_root(props: CaptureSwapProps) -> Element {
    let live = use_signal(|| props.port.clone());
    *props.slot.lock().expect("capture port slot") = Some(live);
    let current = live.read().clone();
    LeadCapture(current.0, "acme".to_owned(), Callback::new(|_| {}))
}

fn home_swap_root(props: CaptureSwapProps) -> Element {
    let live = use_signal(|| props.port.clone());
    *props.slot.lock().expect("home port slot") = Some(live);
    let current = live.read().clone();
    CrmHome(current.0, "acme".to_owned())
}

fn marketing_swap_root(props: CaptureSwapProps) -> Element {
    let live = use_signal(|| props.port.clone());
    *props.slot.lock().expect("marketing port slot") = Some(live);
    let current = live.read().clone();
    MarketingReportsPanel(current.0, "acme".to_owned())
}

#[derive(Clone)]
struct SwapProps {
    port: Port,
    slot: Arc<Mutex<Option<Signal<String>>>>,
}

impl PartialEq for SwapProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port
    }
}

fn lead_swap_root(props: SwapProps) -> Element {
    let live = use_signal(|| "lead1".to_owned());
    *props.slot.lock().expect("lead swap slot") = Some(live);
    let current = live.read().clone();
    ActivityList(props.port.0, "acme".to_owned(), current)
}

fn act_swap_root(props: SwapProps) -> Element {
    let live = use_signal(|| "act1".to_owned());
    *props.slot.lock().expect("activity swap slot") = Some(live);
    let current = live.read().clone();
    ActivityRecord(props.port.0, "acme".to_owned(), current)
}

fn reports_root(props: RootProps) -> Element {
    ReportsPanel(props.port.0, props.holding_slug)
}

fn identities_root(props: RootProps) -> Element {
    IdentitiesPanel(props.port.0, props.holding_slug)
}

fn work_root(props: RootProps) -> Element {
    WorkPanel(props.port.0, props.holding_slug)
}

fn marketing_root(props: RootProps) -> Element {
    MarketingReportsPanel(props.port.0, props.holding_slug)
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    visible: Vec<String>,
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

    fn has_visible(&self, needle: &str) -> bool {
        self.visible.iter().any(|text| text.contains(needle))
    }

    fn short_visible(&self) -> Vec<&str> {
        self.visible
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
                out.visible.push(value.clone());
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

fn assert_lacks_visible(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has_visible(needle),
        "unexpected visible {needle:?} in visible {:?} tags {:?}",
        rendered.short_visible(),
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

struct TreeEl {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<TreeEl>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![TreeEl {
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
        let copy = TreeEl {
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
                    self.els.push(TreeEl {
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
                    self.els.push(TreeEl {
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

    fn field_id(&self, html_id: &str) -> ElementId {
        fn walk(tree: &Tree, idx: usize, html_id: &str, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, html_id, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, html_id, &mut live);
        let node = live
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == html_id)
            })
            .expect("field element");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("field element id")
    }

    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn buttons(&self, label: &str) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, label: &str, out: &mut Vec<usize>) {
            if tree.els[idx].tag == "button" && tree.text_of(idx).contains(label) {
                out.push(idx);
            }
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, label, out);
            }
        }
        let mut out = Vec::new();
        walk(self, 0, label, &mut out);
        out
    }

    fn button_id(&self, label: &str) -> ElementId {
        let node = *self.buttons(label).first().expect("button element");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("button element id")
    }

    fn button_disabled(&self, label: &str) -> bool {
        let node = *self.buttons(label).first().expect("button element");
        self.els[node]
            .attrs
            .iter()
            .any(|(key, value)| key == "disabled" && value == "true")
    }
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
    port_slot: Option<Arc<Mutex<Option<Signal<Port>>>>>,
    swap_slot: Option<Arc<Mutex<Option<Signal<String>>>>>,
}

impl Live {
    fn start(fake: Fake) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(activity_change_root, props(fake, "act1")),
            tree: Tree::new(),
            port_slot: None,
            swap_slot: None,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_capture_swap(fake: Fake) -> Self {
        install_converter();
        let slot: Arc<Mutex<Option<Signal<Port>>>> = Arc::new(Mutex::new(None));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                capture_swap_root,
                CaptureSwapProps {
                    port: Port(Arc::new(fake)),
                    slot: slot.clone(),
                },
            ),
            tree: Tree::new(),
            port_slot: Some(slot),
            swap_slot: None,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_home_swap(fake: Fake) -> Self {
        install_converter();
        let slot: Arc<Mutex<Option<Signal<Port>>>> = Arc::new(Mutex::new(None));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                home_swap_root,
                CaptureSwapProps {
                    port: Port(Arc::new(fake)),
                    slot: slot.clone(),
                },
            ),
            tree: Tree::new(),
            port_slot: Some(slot),
            swap_slot: None,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_marketing_swap(fake: Fake) -> Self {
        install_converter();
        let slot: Arc<Mutex<Option<Signal<Port>>>> = Arc::new(Mutex::new(None));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                marketing_swap_root,
                CaptureSwapProps {
                    port: Port(Arc::new(fake)),
                    slot: slot.clone(),
                },
            ),
            tree: Tree::new(),
            port_slot: Some(slot),
            swap_slot: None,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_lead_swap(fake: Fake) -> Self {
        install_converter();
        let slot: Arc<Mutex<Option<Signal<String>>>> = Arc::new(Mutex::new(None));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                lead_swap_root,
                SwapProps {
                    port: Port(Arc::new(fake)),
                    slot: slot.clone(),
                },
            ),
            tree: Tree::new(),
            port_slot: None,
            swap_slot: Some(slot),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_act_swap(fake: Fake) -> Self {
        install_converter();
        let slot: Arc<Mutex<Option<Signal<String>>>> = Arc::new(Mutex::new(None));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                act_swap_root,
                SwapProps {
                    port: Port(Arc::new(fake)),
                    slot: slot.clone(),
                },
            ),
            tree: Tree::new(),
            port_slot: None,
            swap_slot: Some(slot),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_activity_record(fake: Fake, id: &str) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(activity_record_root, props(fake, id)),
            tree: Tree::new(),
            port_slot: None,
            swap_slot: None,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn swap_port_pending(&mut self, port: Port) {
        let mut signal = self
            .port_slot
            .as_ref()
            .expect("capture port slot")
            .lock()
            .expect("capture port signal")
            .expect("capture port signal present");
        signal.set(port);
    }

    fn swap_pending(&mut self, value: &str) {
        let mut signal = self
            .swap_slot
            .as_ref()
            .expect("swap slot")
            .lock()
            .expect("swap signal")
            .expect("swap signal present");
        signal.set(value.to_owned());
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

    fn dispatch(&mut self, name: &str, id: ElementId, data: Rc<dyn Any>) {
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, Event::new(data, true), id);
        self.settle();
    }

    fn click(&mut self, label: &str) {
        let id = self.tree.button_id(label);
        self.dispatch(
            "click",
            id,
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
        );
    }

    fn fill(&mut self, html_id: &str, value: &str) {
        let id = self.tree.field_id(html_id);
        self.dispatch(
            "input",
            id,
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                value: value.to_owned(),
            }))) as Rc<dyn Any>,
        );
    }

    fn choose(&mut self, html_id: &str, value: &str) {
        let id = self.tree.field_id(html_id);
        self.dispatch(
            "change",
            id,
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                value: value.to_owned(),
            }))) as Rc<dyn Any>,
        );
    }

    #[cfg(feature = "blitz")]
    fn click_id(&mut self, html_id: &str) {
        let id = self.tree.field_id(html_id);
        self.dispatch(
            "click",
            id,
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
        );
    }

    fn open_branch(&mut self) {
        #[cfg(feature = "blitz")]
        self.click_id("crm-lead-branch");
    }

    fn choose_branch(&mut self, value: &str, label: &str) {
        #[cfg(feature = "blitz")]
        {
            let _ = value;
            if self.tree.buttons(label).is_empty() {
                self.click_id("crm-lead-branch");
            }
            self.click(label);
        }
        #[cfg(not(feature = "blitz"))]
        {
            let _ = label;
            self.choose("crm-lead-branch", value);
        }
    }

    fn enter(&mut self, html_id: &str) {
        let id = self.tree.field_id(html_id);
        self.dispatch(
            "keydown",
            id,
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(KeyData {
                key: dioxus::html::Key::Named(dioxus::html::NamedKey::Enter),
                code: dioxus::html::Code::Enter,
            }))) as Rc<dyn Any>,
        );
    }

    fn key(&mut self, html_id: &str, key: dioxus::html::NamedKey, code: dioxus::html::Code) {
        let id = self.tree.field_id(html_id);
        self.dispatch(
            "keydown",
            id,
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(KeyData {
                key: dioxus::html::Key::Named(key),
                code,
            }))) as Rc<dyn Any>,
        );
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn live_count(&self, needle: &str) -> usize {
        self.tree.text_of(0).matches(needle).count()
    }
}

#[derive(Clone)]
struct Fake {
    leads: Vec<Lead>,
    activities: Vec<Activity>,
    fail: Option<CrmError>,
    opp: Option<Opportunity>,
    capture: Option<CaptureContext>,
    act_context: Option<ActivityContext>,
    act_change: Option<ActivityChangeContext>,
    report: Option<ReportView>,
    identities: Option<Identities>,
    work: Vec<WorkEntry>,
    marketing: Option<MarketingReportView>,
    marketing_gate: Arc<ChangeGate>,
    change_log: Arc<Mutex<Vec<ActivityChange>>>,
    change_gate: Arc<ChangeGate>,
    list_gate: Arc<ChangeGate>,
    change_fail: Option<CrmError>,
    company: Option<String>,
    user: Option<String>,
    scopes: Vec<String>,
    capture_gate: Arc<ChangeGate>,
    create_log: Arc<Mutex<Vec<LeadCreate>>>,
    act_gates: HashMap<String, Arc<ChangeGate>>,
    act_fail: HashMap<String, CrmError>,
    acts_by_lead: HashMap<String, Vec<Activity>>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            leads: vec![
                Lead {
                    id: "lead1".to_owned(),
                    title: "Acme expansion".to_owned(),
                    contact_name: "Niran".to_owned(),
                    state: "discovery".to_owned(),
                    owner_name: "Somsri".to_owned(),
                    customer_name: "Acme Co".to_owned(),
                    expected_minor: Some(250_000),
                    currency: "THB".to_owned(),
                    due_date: "2026-12-18".to_owned(),
                    close_date: "2027-01-15".to_owned(),
                },
                Lead {
                    id: "lead2".to_owned(),
                    title: "Northstar booth".to_owned(),
                    contact_name: "Mali".to_owned(),
                    state: "open".to_owned(),
                    owner_name: "Somsri".to_owned(),
                    customer_name: String::new(),
                    expected_minor: None,
                    currency: String::new(),
                    due_date: "2026-12-22".to_owned(),
                    close_date: String::new(),
                },
            ],
            activities: vec![Activity {
                id: "act1".to_owned(),
                lead_title: "Acme expansion".to_owned(),
                subject: "Call Niran".to_owned(),
                kind: "call".to_owned(),
                owner_name: "Somsri".to_owned(),
                due_date: "2026-12-20".to_owned(),
                state: "open".to_owned(),
                outcome: String::new(),
            }],
            fail: None,
            opp: Some(sample_opp()),
            capture: Some(CaptureContext {
                can_create: Some(true),
                branches: vec![CaptureBranch {
                    id: "bkk".to_owned(),
                    name: "Bangkok".to_owned(),
                }],
                campaigns: vec![CaptureCampaign {
                    id: "camp1".to_owned(),
                    code: "EAST-EXPO".to_owned(),
                    name: "Spring expo".to_owned(),
                }],
            }),
            act_context: Some(ActivityContext {
                lead_id: "lead1".to_owned(),
                lead_version: Some(3),
                status: "qualified".to_owned(),
                stage: "discovery".to_owned(),
                can_create: true,
                recipients: vec![ActivityRecipient {
                    id: "u1".to_owned(),
                    name: "Somsri".to_owned(),
                }],
            }),
            act_change: Some(ActivityChangeContext {
                activity_id: "act1".to_owned(),
                version: Some(2),
                status: "open".to_owned(),
                can_complete: Some(true),
                can_change: Some(true),
                can_manage: Some(false),
            }),
            report: Some(sample_report()),
            identities: Some(sample_identities()),
            work: vec![WorkEntry {
                id: "lead1".to_owned(),
                kind: "lead".to_owned(),
                title: "Acme expansion".to_owned(),
                detail: "Discovery".to_owned(),
                href: "/crm/lead1".to_owned(),
                status: "open".to_owned(),
                updated_at: 100,
                queue: "todo".to_owned(),
                can_act: Some(true),
                action_kind: Some("review".to_owned()),
                responsible_queue: "sales".to_owned(),
                next_action: "Review lead".to_owned(),
                due_at: 200,
                blocker: None,
                relationships: Vec::new(),
            }],
            marketing: Some(sample_marketing()),
            marketing_gate: Arc::new(ChangeGate::new(true)),
            change_log: Arc::new(Mutex::new(Vec::new())),
            change_gate: Arc::new(ChangeGate::new(true)),
            list_gate: Arc::new(ChangeGate::new(true)),
            change_fail: None,
            company: None,
            user: None,
            scopes: Vec::new(),
            capture_gate: Arc::new(ChangeGate::new(true)),
            create_log: Arc::new(Mutex::new(Vec::new())),
            act_gates: HashMap::new(),
            act_fail: HashMap::new(),
            acts_by_lead: HashMap::new(),
        }
    }

    fn failing(error: CrmError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

struct ChangeGate {
    open: Mutex<bool>,
    waker: Mutex<Option<std::task::Waker>>,
}

impl ChangeGate {
    fn new(open: bool) -> Self {
        Self {
            open: Mutex::new(open),
            waker: Mutex::new(None),
        }
    }

    fn release(&self) {
        *self.open.lock().expect("change gate") = true;
        if let Some(waker) = self.waker.lock().expect("change gate").take() {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            let open = self.open.lock().expect("change gate");
            if *open {
                std::task::Poll::Ready(())
            } else {
                *self.waker.lock().expect("change gate") = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        })
        .await;
    }
}

fn sample_identities() -> Identities {
    Identities {
        accounts: vec![IdentityAccount {
            id: "account-1".to_owned(),
            kind: "business".to_owned(),
            name: "Acme Pty Ltd".to_owned(),
            finance_party_id: None,
            review_evidence: None,
            version: Some(2),
            finance_customer_name: None,
        }],
        contacts: vec![IdentityContact {
            id: "contact-1".to_owned(),
            account_id: "account-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            detail: Some("ada@example.com".to_owned()),
            version: Some(1),
        }],
        customers: vec![QualifyCustomer {
            id: "customer-1".to_owned(),
            name: "Acme Customer".to_owned(),
        }],
        guest_links: vec![IdentityGuestLink {
            id: "guest-link-1".to_owned(),
            contact_id: "contact-1".to_owned(),
            guest_id: "guest-1".to_owned(),
            property_id: "property-1".to_owned(),
            sharing_state: "granted".to_owned(),
            sharing_evidence: Some("Guest consented".to_owned()),
            version: Some(3),
            property_name: Some("Hotel One".to_owned()),
        }],
        can_review: Some(true),
        can_create: Some(true),
        can_guest_review: Some(true),
    }
}

fn sample_marketing() -> MarketingReportView {
    MarketingReportView {
        from: "2026-01-01".to_owned(),
        to: "2026-01-31".to_owned(),
        branch_id: None,
        property_id: None,
        campaign_id: None,
        owner_id: None,
        metrics: Vec::new(),
        definitions: Vec::new(),
        first_touch: vec![MarketingTouch {
            campaign_id: Some("camp1".to_owned()),
            source: "expo".to_owned(),
            leads: 4,
            wins: 1,
            cost_minor: None,
            recognized_minor: 50_000,
            roi: None,
            roi_reason: Some("Cost unavailable".to_owned()),
            candidate_ids: Vec::new(),
            lead_ids: vec!["lead1".to_owned()],
        }],
        last_touch: vec![MarketingTouch {
            campaign_id: Some("camp2".to_owned()),
            source: "partner-referral".to_owned(),
            leads: 7,
            wins: 2,
            cost_minor: None,
            recognized_minor: 120_000,
            roi: None,
            roi_reason: Some("Cost unavailable".to_owned()),
            candidate_ids: Vec::new(),
            lead_ids: vec!["lead2".to_owned()],
        }],
        unattributed: Some(2),
        unattributed_candidate_ids: Vec::new(),
    }
}

fn sample_report() -> ReportView {
    ReportView {
        from: "2026-01-01".to_owned(),
        to: "2026-01-31".to_owned(),
        branch_id: Some("br1".to_owned()),
        property_id: None,
        campaign_id: None,
        owner_id: Some("u1".to_owned()),
        access: ReportAccess {
            crm: true,
            marketing: false,
            hotel: false,
            sales_revenue: true,
            hotel_revenue: false,
            costs: false,
            revision: "rev-1".to_owned(),
        },
        metrics: vec![
            ReportMetric {
                id: "received".to_owned(),
                label: "Leads received".to_owned(),
                value: ReportValue::Int(3),
                unit: "count".to_owned(),
                formula: "Distinct leads created in the selected dates".to_owned(),
                source: "crm_leads".to_owned(),
                drilldown: vec!["l1".to_owned(), "l2".to_owned(), "l3".to_owned()],
            },
            ReportMetric {
                id: "booked".to_owned(),
                label: "Confirmed booked value".to_owned(),
                value: ReportValue::Int(125000),
                unit: "minor THB".to_owned(),
                formula: "Sum confirmed THB values".to_owned(),
                source: "commerce_orders".to_owned(),
                drilldown: vec!["l1".to_owned()],
            },
        ],
        definitions: vec![ReportDefinition {
            id: "transitions".to_owned(),
            unit: "count".to_owned(),
            formula: "One opportunity event per stage change".to_owned(),
            source: "crm_case_events".to_owned(),
        }],
        transitions: vec![ReportBreak {
            name: "qualify".to_owned(),
            count: 2,
            lead_ids: vec!["l1".to_owned(), "l2".to_owned()],
        }],
        loss_reasons: vec![ReportBreak {
            name: "price".to_owned(),
            count: 1,
            lead_ids: vec!["l3".to_owned()],
        }],
        outcomes: vec![ReportOutcome {
            lead_id: "l1".to_owned(),
            source: "sales".to_owned(),
            source_id: "o1".to_owned(),
            state: "confirmed".to_owned(),
            available: true,
        }],
        branches: vec![ReportOption {
            id: "br1".to_owned(),
            name: "Bangkok".to_owned(),
        }],
        properties: Vec::new(),
        campaigns: Vec::new(),
        owners: vec![ReportOption {
            id: "u1".to_owned(),
            name: "Ada".to_owned(),
        }],
    }
}

fn sample_opp() -> Opportunity {
    Opportunity {
        lead_id: "lead1".to_owned(),
        opportunity_id: Some("opp1".to_owned()),
        status: "qualified".to_owned(),
        stage: "discovery".to_owned(),
        lead_version: Some(3),
        opportunity_version: Some(2),
        quote_id: Some("quote1".to_owned()),
        quote_version: Some(1),
        sales_id: None,
        sales_version: None,
        reservation_id: None,
        property_id: None,
        expected_minor: Some(250_000),
        currency: "THB".to_owned(),
        close_date: "2027-01-15".to_owned(),
        linked_sales: Vec::new(),
        quotes: Vec::new(),
        can_act: Some(true),
        can_manage: Some(false),
        account_customer_id: Some("c1".to_owned()),
        customers: vec![QualifyCustomer {
            id: "c1".to_owned(),
            name: "Acme Co".to_owned(),
        }],
        company_currency: "THB".to_owned(),
        owner_id: Some("u1".to_owned()),
        recipients: vec![
            ActivityRecipient {
                id: "u1".to_owned(),
                name: "Somsri".to_owned(),
            },
            ActivityRecipient {
                id: "u2".to_owned(),
                name: "Niran".to_owned(),
            },
        ],
    }
}

impl CrmPort for Fake {
    fn list_leads<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, LeadPage> {
        let page = LeadPage {
            items: self.leads.clone(),
            next_cursor: None,
        };
        let fail = self.fail.clone();
        let gate = self.list_gate.clone();
        Box::pin(async move {
            gate.wait().await;
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_leads_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        stage: Option<&'a str>,
    ) -> Fut<'a, LeadPage> {
        let needle = search.trim().to_lowercase();
        let mut items = self.leads.clone();
        if !needle.is_empty() {
            items.retain(|lead| {
                lead.title.to_lowercase().contains(&needle)
                    || lead.contact_name.to_lowercase().contains(&needle)
                    || lead.customer_name.to_lowercase().contains(&needle)
            });
        }
        if let Some(stage) = stage.filter(|value| !value.is_empty()) {
            if stage == "qualified" {
                items.retain(|lead| {
                    matches!(lead.state.as_str(), "discovery" | "proposal" | "negotiation" | "won" | "lost")
                });
            } else if stage == "open" {
                items.retain(|lead| lead.state == "open");
            } else if stage == "disqualified" {
                items.retain(|lead| lead.state == "disqualified");
            } else {
                items.retain(|lead| lead.state == stage);
            }
        }
        let start = cursor
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0)
            .min(items.len());
        let end = (start + 30).min(items.len());
        let page = LeadPage {
            next_cursor: if end < items.len() {
                Some(end.to_string())
            } else {
                None
            },
            items: items[start..end].to_vec(),
        };
        let fail = self.fail.clone();
        let gate = self.list_gate.clone();
        Box::pin(async move {
            gate.wait().await;
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_lead<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Lead>> {
        let found = self.leads.iter().find(|lead| lead.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_activities<'a>(&'a self, lead_id: &'a str) -> Fut<'a, ActivityPage> {
        let items = self
            .acts_by_lead
            .get(lead_id)
            .cloned()
            .unwrap_or_else(|| self.activities.clone());
        let page = ActivityPage { items };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_activity<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Activity>> {
        let found = self
            .activities
            .iter()
            .find(|activity| activity.id == id)
            .cloned();
        let fail = self.act_fail.get(id).cloned();
        let gate = self.act_gates.get(id).cloned();
        let wide = self.fail.clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.wait().await;
            }
            if let Some(error) = fail {
                return Err(error);
            }
            match wide {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_opportunity<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Opportunity>> {
        let found = self.opp.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_report<'a>(&'a self, _filters: &'a ReportFilters) -> Fut<'a, ReportView> {
        let found = self.report.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(view) => Ok(view),
                None => Err(CrmError::Unavailable(
                    "CRM reports are unavailable in this port".to_owned(),
                )),
            }
        })
    }

    fn get_capture_context<'a>(&'a self) -> Fut<'a, CaptureContext> {
        let found = self.capture.clone();
        let fail = self.fail.clone();
        let gate = self.capture_gate.clone();
        Box::pin(async move {
            gate.wait().await;
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(context) => Ok(context),
                None => Err(CrmError::Unavailable(
                    "Lead capture is unavailable in this port".to_owned(),
                )),
            }
        })
    }

    fn get_activity_context<'a>(&'a self, _lead_id: &'a str) -> Fut<'a, Option<ActivityContext>> {
        let found = self.act_context.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_activity_change_context<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<ActivityChangeContext>> {
        let found = self.act_change.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn change_activity<'a>(
        &'a self,
        activity_id: &'a str,
        change: &'a ActivityChange,
    ) -> Fut<'a, ActivityReceipt> {
        self.change_log
            .lock()
            .expect("change log")
            .push(change.clone());
        let gate = self.change_gate.clone();
        let fail = self.change_fail.clone();
        let id = activity_id.to_owned();
        let status = if change.action == "cancel" {
            "cancelled"
        } else {
            "completed"
        }
        .to_owned();
        let version = change.expected_version + 1;
        Box::pin(async move {
            gate.wait().await;
            match fail {
                Some(error) => Err(error),
                None => Ok(ActivityReceipt {
                    id,
                    version,
                    status,
                }),
            }
        })
    }

    fn get_identities<'a>(&'a self) -> Fut<'a, Identities> {
        let found = self.identities.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(found) => Ok(found),
                None => Err(CrmError::Unavailable(
                    "CRM identities are unavailable in this port".to_owned(),
                )),
            }
        })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, Vec<WorkEntry>> {
        let found = self.work.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_marketing_report<'a>(
        &'a self,
        _filters: &'a ReportFilters,
    ) -> Fut<'a, MarketingReportView> {
        let found = self.marketing.clone();
        let fail = self.fail.clone();
        let gate = self.marketing_gate.clone();
        Box::pin(async move {
            gate.wait().await;
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(view) => Ok(view),
                None => Err(CrmError::Unavailable(
                    "CRM marketing reports are unavailable in this port".to_owned(),
                )),
            }
        })
    }

    fn create_lead<'a>(&'a self, create: &'a LeadCreate) -> Fut<'a, LeadCreateReceipt> {
        let created = create.clone();
        self.create_log
            .lock()
            .expect("create log")
            .push(created.clone());
        Box::pin(async move {
            Ok(LeadCreateReceipt {
                id: format!("lead-{}", lead_create_key(&created)),
                version: 1,
            })
        })
    }

    fn company_id(&self) -> Option<String> {
        self.company.clone()
    }

    fn user_id(&self) -> Option<String> {
        self.user.clone()
    }

    fn scope_ids(&self) -> Vec<String> {
        self.scopes.clone()
    }
}

#[test]
fn lead_list_renders_rows() {
    let rendered = render(lead_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Acme expansion");
    assert_has(&rendered, "Northstar booth");
    assert_has(&rendered, "Niran · discovery");
    assert_has(&rendered, "2,500.00 THB");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn lead_list_renders_search_and_stage_filter() {
    let rendered = render(lead_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Search leads");
    assert_has(&rendered, "All stages");
    assert_has(&rendered, "Discovery");
    assert_has(&rendered, "Qualified");
    assert_lacks(&rendered, "Load more leads");
}

#[test]
fn lead_record_renders_detail() {
    let rendered = render(lead_record_root, props(Fake::sample(), "lead1"));
    assert_has(&rendered, "Acme expansion");
    assert_has(&rendered, "Niran");
    assert_has(&rendered, "Somsri");
    assert_has(&rendered, "Acme Co");
    assert_has(&rendered, "2,500.00 THB");
    assert_has(&rendered, "2027-01-15");
}

#[test]
fn activity_list_renders_rows() {
    let rendered = render(activity_list_root, props(Fake::sample(), "lead1"));
    assert_has(&rendered, "Call Niran");
    assert_has(&rendered, "call · open");
    assert_has(&rendered, "2026-12-20");
    assert_has(&rendered, "Somsri");
}

#[test]
fn activity_record_renders_detail() {
    let rendered = render(activity_record_root, props(Fake::sample(), "act1"));
    assert_has(&rendered, "Call Niran");
    assert_has(&rendered, "call");
    assert_has(&rendered, "Acme expansion");
    assert_has(&rendered, "2026-12-20");
}

#[test]
fn crm_home_renders_lead_tiles() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "CRM · acme");
    assert_has(&rendered, "2");
    assert_has(&rendered, "First page");
}

#[test]
fn opportunity_panel_renders_stage_and_actions() {
    let rendered = render(opportunity_root, props(Fake::sample(), "lead1"));
    assert_has(&rendered, "Discovery");
    assert_has(&rendered, "qualified");
    assert_has(&rendered, "2,500.00 THB");
    assert_has(&rendered, "Ready — Opportunity exists");
    assert_has(&rendered, "Link quote — move to proposal");
}

#[test]
fn opportunity_panel_reassign_is_manager_gated() {
    let blocked = render(opportunity_root, props(Fake::sample(), "lead1"));
    assert_has(&blocked, "Only a sales manager can change ownership");
    assert_lacks(&blocked, "Record reassignment");

    let mut manager = Fake::sample();
    if let Some(opp) = manager.opp.as_mut() {
        opp.can_manage = Some(true);
    }
    let allowed = render(opportunity_root, props(manager, "lead1"));
    assert_has(&allowed, "Change responsibility");
    assert_has(&allowed, "Eligible salesperson");
    assert_has(&allowed, "Record reassignment");
    assert_lacks(&allowed, "Only a sales manager can change ownership");
}

#[test]
fn opportunities_panel_groups_by_stage_with_forecast() {
    let rendered = render(opportunities_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Opportunities");
    assert_has(&rendered, "Discovery");
    assert_has(&rendered, "Proposal");
    assert_has(&rendered, "Negotiation");
    assert_has(&rendered, "Won");
    assert_has(&rendered, "Lost");
    assert_has(&rendered, "Acme expansion");
    assert_has(&rendered, "Forecast 2,500.00 THB");
    assert_has(&rendered, "No opportunities in this stage yet.");
    assert_lacks(&rendered, "Northstar booth");
}

#[test]
fn opportunities_panel_follows_pagination_beyond_first_page() {
    let mut fake = Fake::sample();
    fake.leads = (1..=35)
        .map(|index| Lead {
            id: format!("paged{index}"),
            title: format!("Paged opportunity {index:02}"),
            contact_name: "Niran".to_owned(),
            state: "discovery".to_owned(),
            owner_name: "Somsri".to_owned(),
            customer_name: "Acme Co".to_owned(),
            expected_minor: Some(10_000),
            currency: "THB".to_owned(),
            due_date: "2026-12-18".to_owned(),
            close_date: "2027-01-15".to_owned(),
        })
        .collect();
    let rendered = render(opportunities_root, props(fake, ""));
    assert_has(&rendered, "Paged opportunity 01");
    assert_has(&rendered, "Paged opportunity 35");
    assert_has(&rendered, "35 opportunities");
    assert_has(&rendered, "Forecast 3,500.00 THB");
}

#[test]
fn opportunities_panel_forecast_keeps_i64_boundary_sum_lossless() {
    let mut fake = Fake::sample();
    fake.leads = ["bound-1", "bound-2"]
        .iter()
        .map(|id| Lead {
            id: (*id).to_owned(),
            title: format!("Boundary opportunity {id}"),
            contact_name: "Niran".to_owned(),
            state: "discovery".to_owned(),
            owner_name: "Somsri".to_owned(),
            customer_name: "Acme Co".to_owned(),
            expected_minor: Some(i64::MAX),
            currency: "THB".to_owned(),
            due_date: "2026-12-18".to_owned(),
            close_date: "2027-01-15".to_owned(),
        })
        .collect();
    let rendered = render(opportunities_root, props(fake, ""));
    assert_has(&rendered, "92,233,720,368,547,758.07 THB");
    assert_has(&rendered, "Forecast 184,467,440,737,095,516.14 THB");
}

#[test]
fn opportunities_panel_denied_shows_error_without_rows() {
    let mut fake = Fake::sample();
    fake.fail = Some(CrmError::Denied("CRM access denied".to_owned()));
    let rendered = render(opportunities_root, props(fake, ""));
    assert_has(&rendered, "CRM access denied");
    assert_lacks(&rendered, "Acme expansion");
}

#[test]
fn activity_change_panel_renders_actions() {
    let rendered = render(activity_change_root, props(Fake::sample(), "act1"));
    assert_has(&rendered, "Complete activity");
    assert_has(&rendered, "Cancel activity");
}

#[test]
fn lead_list_capture_is_behind_drawer_trigger_until_opened() {
    let rendered = render(lead_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Capture lead");
    assert_lacks(&rendered, "Bangkok");
}

#[test]
fn lead_capture_renders_branch_and_campaign_options() {
    #[cfg(feature = "blitz")]
    {
        let mut live = Live::start_capture_swap(Fake::sample());
        assert!(!live.showing("Bangkok"));
        live.open_branch();
        assert!(live.showing("Bangkok"));
        assert!(live.showing("EAST-EXPO · Spring expo"));
    }
    #[cfg(not(feature = "blitz"))]
    {
        let rendered = render(capture_root, props(Fake::sample(), ""));
        assert_has(&rendered, "Bangkok");
        assert_has(&rendered, "EAST-EXPO · Spring expo");
    }
}

#[test]
fn lead_capture_branch_picker_keyboard_selects_after_open() {
    #[cfg(feature = "blitz")]
    {
        let fake = capture_fake(
            "kb",
            "bkk",
            "Bangkok",
            Arc::new(ChangeGate::new(true)),
        );
        let calls = fake.create_log.clone();
        let mut live = Live::start_capture_swap(fake);
        live.open_branch();
        assert!(live.showing("Bangkok"));
        live.key(
            "crm-lead-branch",
            dioxus::html::NamedKey::ArrowDown,
            dioxus::html::Code::ArrowDown,
        );
        live.enter("crm-lead-branch");
        assert!(live.showing("Bangkok"));
        live.fill("crm-lead-title", "Expo inquiry");
        live.fill("crm-lead-contact", "Niran");
        live.fill("crm-lead-detail", "Interested in expansion");
        live.fill("crm-lead-source", "Trade expo");
        live.fill("crm-lead-brief", "Needs two rooms");
        live.fill("crm-lead-due", "2027-01-15");
        live.click("Capture lead");
        let created = calls.lock().expect("create log").clone();
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].branch_id, "bkk");
        assert!(live.showing("Lead captured"));
    }
}

#[test]
fn lead_capture_denied_role_hides_form_and_sensitive_options() {
    let mut denied_fake = Fake::sample();
    if let Some(ctx) = denied_fake.capture.as_mut() {
        ctx.can_create = Some(false);
    }
    let denied = render(capture_root, props(denied_fake, ""));
    assert_has(&denied, "Capturing leads is not available for your role");
    assert_lacks(&denied, "Inquiry title");
    assert_lacks(&denied, "Bangkok");
    assert_lacks(&denied, "Spring expo");

    let mut unknown_fake = Fake::sample();
    if let Some(ctx) = unknown_fake.capture.as_mut() {
        ctx.can_create = None;
    }
    let unknown = render(capture_root, props(unknown_fake, ""));
    assert_has(&unknown, "Capture availability is unknown");
    assert_lacks(&unknown, "Inquiry title");
    assert_lacks(&unknown, "Bangkok");

    let allowed = render(capture_root, props(Fake::sample(), ""));
    assert_has(&allowed, "Inquiry title");
    assert_lacks(&allowed, "Capturing leads is not available for your role");
}

#[test]
fn lead_list_denied_shows_denied_message() {
    let fake = Fake::failing(CrmError::Denied(
        "CRM access is denied for your role".to_owned(),
    ));
    let rendered = render(lead_list_root, props(fake, ""));
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Acme expansion");
}

#[test]
fn lead_record_denied_shows_denied_message() {
    let fake = Fake::failing(CrmError::Denied(
        "CRM access is denied for your role".to_owned(),
    ));
    let rendered = render(lead_record_root, props(fake, "lead1"));
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Acme Co");
}

#[test]
fn lead_list_unauthorized_shows_sign_in_message() {
    let rendered = render(
        lead_list_root,
        props(Fake::failing(CrmError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Acme expansion");
}

#[test]
fn reports_panel_renders_metrics_transitions_and_outcomes() {
    let rendered = render(reports_root, props(Fake::sample(), ""));
    assert_has(&rendered, "CRM reports");
    assert_has(&rendered, "Leads received");
    assert_has(&rendered, "3 records");
    assert_has(&rendered, "Confirmed booked value");
    assert_has(&rendered, "1,250.00 THB");
    assert_has(&rendered, "Transitions");
    assert_has(&rendered, "qualify");
    assert_has(&rendered, "Loss reasons");
    assert_has(&rendered, "price");
    assert_has(&rendered, "Outcomes");
    assert_has(&rendered, "Available");
    assert_has(&rendered, "Available sources: CRM · Sales revenue");
}

#[test]
fn reports_panel_denied_access_is_blocked_without_metrics() {
    let mut fake = Fake::sample();
    if let Some(view) = fake.report.as_mut() {
        view.access.crm = false;
    }
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "Report unavailable");
    assert_has(
        &rendered,
        "The original current report authority and purchased history are required.",
    );
    assert_lacks(&rendered, "Leads received");
}

#[test]
fn reports_panel_forbidden_shows_error_without_metrics() {
    let fake = Fake::failing(CrmError::Denied(
        "CRM access is denied for your role".to_owned(),
    ));
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Leads received");
}

#[test]
fn reports_panel_empty_metrics_shows_empty_state() {
    let mut fake = Fake::sample();
    if let Some(view) = fake.report.as_mut() {
        view.metrics.clear();
    }
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "No report metrics for these filters.");
    assert_lacks(&rendered, "Leads received");
}

#[test]
fn lead_record_missing_shows_not_found() {
    let rendered = render(lead_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Lead not found");
    assert_lacks(&rendered, "Acme Co");
}

#[test]
fn activity_record_missing_shows_not_found_without_fallback_or_actions() {
    let rendered = render(activity_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Activity not found");
    assert_lacks(&rendered, "Call Niran");
    assert_lacks(&rendered, "Acme expansion");
    assert_lacks(&rendered, "Complete activity");
    assert_lacks(&rendered, "Cancel activity");
}

#[test]
fn identities_panel_renders_prospects_and_contacts() {
    let rendered = render(identities_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prospects and identities");
    assert_has(&rendered, "Acme Pty Ltd");
    assert_has(&rendered, "Ada Lovelace");
    assert_lacks_visible(&rendered, "account-1");
    assert_lacks_visible(&rendered, "contact-1");
}

#[test]
fn identities_panel_denied_shows_denied_without_records() {
    let rendered = render(
        identities_root,
        props(
            Fake::failing(CrmError::Denied(
                "CRM access is denied for your role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Acme Pty Ltd");
}

#[test]
fn identities_panel_unauthorized_shows_sign_in_message() {
    let rendered = render(
        identities_root,
        props(Fake::failing(CrmError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Acme Pty Ltd");
}

#[test]
fn work_panel_renders_queue_row() {
    let rendered = render(work_root, props(Fake::sample(), ""));
    assert_has(&rendered, "CRM work");
    assert_has(&rendered, "Acme expansion");
}

#[test]
fn work_panel_denied_shows_denied_without_rows() {
    let rendered = render(
        work_root,
        props(
            Fake::failing(CrmError::Denied(
                "CRM access is denied for your role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Acme expansion");
}

#[test]
fn marketing_panel_renders_attribution() {
    let rendered = render(marketing_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Marketing attribution report");
    assert_has(&rendered, "First touch");
    assert_has(&rendered, "expo");
    assert_has(&rendered, "4 leads · 1 won");
    assert_has(&rendered, "Last touch");
    assert_has(&rendered, "partner-referral");
    assert_has(&rendered, "7 leads · 2 won");
    assert_has(&rendered, "Cost unavailable");
    assert_lacks(&rendered, "ROI");
    assert_lacks(&rendered, "No last-touch attribution for these filters.");
}

#[test]
fn marketing_panel_denied_shows_denied_without_touch() {
    let rendered = render(
        marketing_root,
        props(
            Fake::failing(CrmError::Denied(
                "CRM access is denied for your role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "expo");
    assert_lacks(&rendered, "partner-referral");
    assert_lacks(&rendered, "4 leads · 1 won");
    assert_lacks(&rendered, "7 leads · 2 won");
    assert_lacks(&rendered, "Cost unavailable");
}

#[test]
fn marketing_panel_stale_authorized_scope_discarded_after_switch_to_denied() {
    let gate = Arc::new(ChangeGate::new(false));
    let mut old = Fake::sample();
    old.user = Some("old-user".to_owned());
    old.scopes = vec!["old-scope".to_owned()];
    old.marketing_gate = gate.clone();
    let mut live = Live::start_marketing_swap(old);
    assert!(live.showing("Loading"));
    assert!(!live.showing("expo"));
    let mut denied = Fake::sample();
    denied.user = Some("new-user".to_owned());
    denied.scopes = vec!["new-scope".to_owned()];
    denied.fail = Some(CrmError::Denied(
        "CRM access is denied for your role".to_owned(),
    ));
    let denied_port: Arc<dyn CrmPort> = Arc::new(denied);
    live.swap_port_pending(Port(denied_port));
    gate.release();
    live.settle();
    assert!(live.showing("CRM access is denied for your role"));
    assert!(!live.showing("expo"));
    assert!(!live.showing("partner-referral"));
    assert!(!live.showing("4 leads · 1 won"));
    assert!(!live.showing("7 leads · 2 won"));
}

#[test]
fn activity_change_pending_submit_reuses_intent_and_ignores_enter() {
    let mut fake = Fake::sample();
    fake.change_gate = Arc::new(ChangeGate::new(false));
    let calls = fake.change_log.clone();
    let gate = fake.change_gate.clone();
    let mut live = Live::start(fake);
    assert!(live.showing("Complete activity"));
    live.click("Complete activity");
    live.fill("crm-act-change-reason", "Called the customer");
    live.click("Record change");
    assert_eq!(calls.lock().expect("change log").len(), 1);
    assert!(live.showing("Recording…"));
    assert!(live.tree.button_disabled("Recording…"));
    live.enter("crm-act-change-reason");
    assert_eq!(calls.lock().expect("change log").len(), 1);
    live.click("Recording…");
    let recorded = calls.lock().expect("change log").clone();
    assert_eq!(recorded.len(), 2);
    assert!(!recorded[0].intent.is_empty());
    assert!(recorded.iter().all(|call| call.intent == recorded[0].intent));
    assert!(recorded.iter().all(|call| call.action == "complete"));
    gate.release();
    live.settle();
    assert!(live.showing("Change recorded"));
    assert!(live.showing("New status: completed (activity version 3)."));
}

#[test]
fn activity_change_unknown_outcome_reuses_intent_and_blocks_changed_selection() {
    let mut fake = Fake::sample();
    fake.change_fail = Some(CrmError::Unavailable(
        "The activity change outcome is unknown. Connection lost during recording.".to_owned(),
    ));
    let calls = fake.change_log.clone();
    let mut live = Live::start(fake);
    live.click("Complete activity");
    live.fill("crm-act-change-reason", "Called the customer");
    live.click("Record change");
    assert_eq!(calls.lock().expect("change log").len(), 1);
    assert!(live.showing("outcome is unknown"));
    assert!(live.tree.button_disabled("Record change"));
    live.enter("crm-act-change-reason");
    assert_eq!(calls.lock().expect("change log").len(), 1);
    live.click("Record change");
    let recorded = calls.lock().expect("change log").clone();
    assert_eq!(recorded.len(), 2);
    assert!(!recorded[0].intent.is_empty());
    assert!(recorded.iter().all(|call| call.intent == recorded[0].intent));
    assert!(recorded.iter().all(|call| call.action == "complete"));
    live.click("Cancel activity");
    live.click("Record change");
    assert_eq!(calls.lock().expect("change log").len(), 2);
    assert!(live.showing(
        "This change is already being recorded. Retry the recorded change or reload the activity."
    ));
}

fn capture_fake(user: &str, branch_id: &str, branch_name: &str, gate: Arc<ChangeGate>) -> Fake {
    let mut fake = Fake::sample();
    fake.company = Some(format!("company-{user}"));
    fake.user = Some(user.to_owned());
    fake.scopes = vec![format!("scope-{user}")];
    fake.capture_gate = gate;
    fake.capture = Some(CaptureContext {
        can_create: Some(true),
        branches: vec![CaptureBranch {
            id: branch_id.to_owned(),
            name: branch_name.to_owned(),
        }],
        campaigns: Vec::new(),
    });
    fake
}

#[test]
fn lead_capture_actor_switch_discards_in_flight_old_context_and_submits_in_new_scope() {
    let old_gate = Arc::new(ChangeGate::new(false));
    let old = capture_fake("old", "old-branch", "Oldtown", old_gate.clone());
    let old_calls = old.create_log.clone();
    let mut live = Live::start_capture_swap(old);
    assert!(live.showing("Loading…"));
    assert!(!live.showing("Oldtown"));
    let new_fake = capture_fake(
        "new",
        "new-branch",
        "Newtown",
        Arc::new(ChangeGate::new(true)),
    );
    let new_calls = new_fake.create_log.clone();
    let new_port: Arc<dyn CrmPort> = Arc::new(new_fake);
    live.swap_port_pending(Port(new_port));
    old_gate.release();
    live.settle();
    assert!(!live.showing("Oldtown"));
    live.open_branch();
    assert!(live.showing("Newtown"));
    assert!(!live.showing("Oldtown"));
    live.choose_branch("new-branch", "Newtown");
    live.fill("crm-lead-title", "Expo inquiry");
    live.fill("crm-lead-contact", "Niran");
    live.fill("crm-lead-detail", "Interested in expansion");
    live.fill("crm-lead-source", "Trade expo");
    live.fill("crm-lead-brief", "Needs two rooms");
    live.fill("crm-lead-due", "2027-01-15");
    live.click("Capture lead");
    let created = new_calls.lock().expect("create log").clone();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].branch_id, "new-branch");
    assert!(old_calls.lock().expect("create log").is_empty());
    assert!(live.showing("Lead captured"));
}

#[test]
fn lead_capture_actor_switch_discards_in_flight_old_error() {
    let old_gate = Arc::new(ChangeGate::new(false));
    let mut old = capture_fake("old", "old-branch", "Oldtown", old_gate.clone());
    old.fail = Some(CrmError::Denied("Old session denied".to_owned()));
    let mut live = Live::start_capture_swap(old);
    assert!(live.showing("Loading…"));
    let new_port: Arc<dyn CrmPort> = Arc::new(capture_fake(
        "new",
        "new-branch",
        "Newtown",
        Arc::new(ChangeGate::new(true)),
    ));
    live.swap_port_pending(Port(new_port));
    old_gate.release();
    live.settle();
    assert!(!live.showing("Old session denied"));
    live.open_branch();
    assert!(!live.showing("Oldtown"));
    assert!(live.showing("Newtown"));
}

fn lead_switch_fake(gate: Arc<ChangeGate>, denied: bool) -> Fake {
    let mut fake = Fake::sample();
    let old = Activity {
        id: "act1".to_owned(),
        lead_title: "Acme expansion".to_owned(),
        subject: "Old lead call subject".to_owned(),
        kind: "call".to_owned(),
        owner_name: "Somsri".to_owned(),
        due_date: "2026-12-20".to_owned(),
        state: "open".to_owned(),
        outcome: String::new(),
    };
    let new = Activity {
        id: "act2".to_owned(),
        lead_title: "Northstar booth".to_owned(),
        subject: "New lead visit subject".to_owned(),
        kind: "meeting".to_owned(),
        owner_name: "Somsri".to_owned(),
        due_date: "2026-12-22".to_owned(),
        state: "open".to_owned(),
        outcome: String::new(),
    };
    fake.activities = vec![old.clone(), new.clone()];
    fake.acts_by_lead = HashMap::from([
        ("lead1".to_owned(), vec![old]),
        ("lead2".to_owned(), vec![new]),
    ]);
    fake.act_gates.insert("act1".to_owned(), gate);
    if denied {
        fake.act_fail.insert(
            "act1".to_owned(),
            CrmError::Denied("Old lead access denied".to_owned()),
        );
    }
    fake
}

fn lead_switch_live(denied: bool) -> (Live, Arc<ChangeGate>) {
    let gate = Arc::new(ChangeGate::new(false));
    let mut live = Live::start_lead_swap(lead_switch_fake(gate.clone(), denied));
    live.click("Old lead call subject");
    live.swap_pending("lead2");
    live.settle();
    assert!(!live.showing("Old lead call subject"));
    assert!(!live.showing("Acme expansion"));
    live.click("New lead visit subject");
    assert!(live.showing("New lead visit subject"));
    assert!(live.showing("Northstar booth"));
    (live, gate)
}

#[test]
fn stale_activity_across_leads_mismatch() {
    let (mut live, gate) = lead_switch_live(false);
    gate.release();
    live.settle();
    assert!(!live.showing("Old lead call subject"));
    assert!(!live.showing("Acme expansion"));
    assert!(live.showing("New lead visit subject"));
    assert!(live.showing("Northstar booth"));
}

#[test]
fn stale_activity_across_leads_denied() {
    let (mut live, gate) = lead_switch_live(true);
    gate.release();
    live.settle();
    assert!(!live.showing("Old lead access denied"));
    assert!(!live.showing("Old lead call subject"));
    assert!(!live.showing("Acme expansion"));
    assert!(live.showing("New lead visit subject"));
    assert!(live.showing("Northstar booth"));
}

#[test]
fn stale_activity_direct_across_leads_mismatch() {
    let gate = Arc::new(ChangeGate::new(false));
    let mut live = Live::start_act_swap(lead_switch_fake(gate.clone(), false));
    assert!(live.showing("Loading…"));
    assert!(!live.showing("Old lead call subject"));
    live.swap_pending("act2");
    live.settle();
    assert!(live.showing("New lead visit subject"));
    assert!(live.showing("Northstar booth"));
    gate.release();
    live.settle();
    assert!(!live.showing("Old lead call subject"));
    assert!(!live.showing("Acme expansion"));
    assert!(live.showing("New lead visit subject"));
    assert!(live.showing("Northstar booth"));
}

#[test]
fn stale_activity_picked_survives_lead_switch() {
    let gate = Arc::new(ChangeGate::new(false));
    let mut live = Live::start_lead_swap(lead_switch_fake(gate.clone(), false));
    live.click("Old lead call subject");
    live.swap_pending("lead2");
    live.settle();
    assert!(!live.showing("Old lead call subject"));
    assert!(!live.showing("Acme expansion"));
    assert!(!live.showing("Northstar booth"));
    gate.release();
    live.settle();
    assert!(!live.showing("Old lead call subject"));
    assert!(!live.showing("Acme expansion"));
    assert!(!live.showing("Northstar booth"));
    assert!(live.showing("New lead visit subject"));
    live.click("New lead visit subject");
    assert!(live.showing("Northstar booth"));
}

fn home_fake(user: &str, gate: Arc<ChangeGate>, denied: bool) -> Fake {
    let mut fake = Fake::sample();
    fake.company = Some(format!("company-{user}"));
    fake.user = Some(user.to_owned());
    fake.scopes = vec![format!("scope-{user}")];
    fake.list_gate = gate;
    if denied {
        fake.fail = Some(CrmError::Denied("Old overview denied".to_owned()));
    }
    fake
}

#[test]
fn crm_home_overview_loading_then_denied_then_current_tiles() {
    let gate = Arc::new(ChangeGate::new(false));
    let mut live = Live::start_home_swap(home_fake("old", gate.clone(), true));
    assert!(live.showing("Loading"));
    assert!(live.showing("Qualified"));
    assert!(!live.showing("Old overview denied"));
    assert!(!live.showing("First page"));
    gate.release();
    live.settle();
    assert!(live.showing("Old overview denied"));
    assert!(!live.showing("Qualified"));
    assert!(!live.showing("First page"));
    assert!(!live.showing("Try again"));
    assert!(!live.showing("Loading"));
    let new_port: Arc<dyn CrmPort> = Arc::new(home_fake(
        "new",
        Arc::new(ChangeGate::new(true)),
        false,
    ));
    live.swap_port_pending(Port(new_port));
    live.settle();
    assert!(live.showing("First page"));
    assert!(live.showing("Qualified"));
    assert!(!live.showing("Old overview denied"));
    assert!(!live.showing("Loading"));
}

#[test]
fn activity_record_by_id_renders_single_detail_without_duplicates() {
    let mut fake = Fake::sample();
    let duplicate = fake.activities[0].clone();
    fake.activities.push(duplicate);
    let live = Live::start_activity_record(fake, "act1");
    assert_eq!(live.live_count("Call Niran"), 1, "subject detail occurrences");
    assert_eq!(live.live_count("Acme expansion"), 1, "lead detail occurrences");
    assert_eq!(live.live_count("2026-12-20"), 1, "due detail occurrences");
    assert_eq!(live.live_count("Complete activity"), 1, "change action occurrences");
    assert_eq!(live.live_count("Activity not found"), 0, "not found occurrences");
    assert!(!live.showing("Loading…"));
}

#[test]
fn crm_home_overview_unavailable_shows_retry_without_tiles() {
    let fake = Fake::failing(CrmError::Unavailable(
        "CRM overview is unavailable".to_owned(),
    ));
    let mut live = Live::start_home_swap(fake);
    assert!(live.showing("CRM overview is unavailable"));
    assert!(live.showing("Try again"));
    assert!(!live.showing("Qualified"));
    assert!(!live.showing("First page"));
    assert!(!live.showing("Loading"));
    live.click("Try again");
    assert!(live.showing("CRM overview is unavailable"));
    assert!(live.showing("Try again"));
    assert!(!live.showing("Qualified"));
    assert!(!live.showing("Loading"));
}

#[test]
fn activity_record_success_then_denied_detail_clears_previous_and_recovers() {
    let mut fake = Fake::sample();
    fake.activities.push(Activity {
        id: "act2".to_owned(),
        lead_title: "Northstar booth".to_owned(),
        subject: "Denied visit subject".to_owned(),
        kind: "meeting".to_owned(),
        owner_name: "Somsri".to_owned(),
        due_date: "2026-12-22".to_owned(),
        state: "open".to_owned(),
        outcome: String::new(),
    });
    fake.act_fail.insert(
        "act2".to_owned(),
        CrmError::Denied("Second activity access denied".to_owned()),
    );
    let mut live = Live::start_act_swap(fake);
    assert!(live.showing("Call Niran"));
    assert!(live.showing("Acme expansion"));
    assert!(live.showing("2026-12-20"));
    assert!(live.showing("Complete activity"));
    live.swap_pending("act2");
    live.settle();
    assert!(live.showing("Second activity access denied"));
    assert!(!live.showing("Call Niran"));
    assert!(!live.showing("Acme expansion"));
    assert!(!live.showing("2026-12-20"));
    assert!(!live.showing("Denied visit subject"));
    assert!(!live.showing("Northstar booth"));
    assert!(!live.showing("Complete activity"));
    assert!(!live.showing("Cancel activity"));
    assert!(!live.showing("Try again"));
    assert!(!live.showing("Loading…"));
    live.swap_pending("act1");
    live.settle();
    assert!(live.showing("Call Niran"));
    assert!(live.showing("Acme expansion"));
    assert!(live.showing("Complete activity"));
    assert!(!live.showing("Second activity access denied"));
    assert!(!live.showing("Denied visit subject"));
}
