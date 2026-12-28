use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_portal_product_ui::port::{
    BindingScope, EvidenceLink, EvidenceSet, Fulfillment, Fut, PendingRefund, PortalError,
    PortalPage, PortalPort, PortalRecord, PurchaseControls, QuickAccess, RecordAction,
    RecordReceipt, SharedFile,
    SupportAckReceipt, Thread, ThreadResponse,
    TicketAckReceipt, TicketItem, TicketProjection, TicketResponse, login_context,
};
use erpx_portal_product_ui::screens::{
    EnrollForm, EnrollNotice, PortalHome, PortalHomePreselected, PortalLogin, RecordDetail,
    TicketList, TicketRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn PortalPort>);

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
    verified: bool,
}

fn home_root(props: RootProps) -> Element {
    PortalHome(props.port.0, props.holding_slug)
}

fn preselected_home_root(props: RootProps) -> Element {
    PortalHomePreselected(props.port.0, props.holding_slug, Some(props.id.clone()))
}

fn ticket_list_root(props: RootProps) -> Element {
    TicketList(props.port.0, props.holding_slug)
}

fn ticket_record_root(props: RootProps) -> Element {
    TicketRecord(props.port.0, props.holding_slug, props.id)
}

fn enroll_root(props: RootProps) -> Element {
    EnrollForm(props.port.0, props.id, props.verified)
}

fn notice_root(props: RootProps) -> Element {
    EnrollNotice(props.verified)
}

#[derive(Clone, PartialEq, Props)]
struct LoginProps {
    next: Option<String>,
    signed_in: bool,
}

fn login_root(props: LoginProps) -> Element {
    let email = use_signal(String::new);
    let password = use_signal(String::new);
    let dir_username = use_signal(String::new);
    let dir_password = use_signal(String::new);
    let context = login_context(props.next.as_deref(), None, None, false);
    rsx! {
        PortalLogin {
            context,
            signed_in: props.signed_in,
            email,
            password,
            dir_username,
            dir_password,
            busy: false,
            failed: None,
            on_sign_in: Callback::new(|_: ()| {}),
            on_directory: Callback::new(|_: ()| {}),
        }
    }
}

#[derive(Clone)]
struct SwitchProps {
    first: Port,
    second: Port,
    gate: Arc<AtomicBool>,
}

impl PartialEq for SwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn ticket_switch_root(props: SwitchProps) -> Element {
    if props.gate.load(Ordering::Relaxed) {
        TicketList(props.second.0, "northstar".to_owned())
    } else {
        TicketList(props.first.0, "acme".to_owned())
    }
}

#[derive(Clone, PartialEq, Props)]
struct DetailProps {
    record: PortalRecord,
    scope: Option<BindingScope>,
    evidence: Vec<EvidenceSet>,
}

fn detail_root(props: DetailProps) -> Element {
    let note = use_signal(String::new);
    let cancel_reason = use_signal(String::new);
    let withdraw_reason = use_signal(String::new);
    rsx! {
        RecordDetail {
            slug: "acme".to_owned(),
            record: props.record,
            scope: props.scope,
            threads: Vec::new(),
            threads_loading: false,
            threads_error: None,
            support_attempt: None,
            support_failed: None,
            support_failed_for: None,
            support_notice: None,
            on_support_ack: Callback::new(|_: String| {}),
            evidence: props.evidence,
            evidence_loading: false,
            evidence_error: None,
            evidence_refreshing: false,
            withdraw_reason,
            withdraw_attempt: None,
            withdraw_failed: None,
            withdraw_notice: None,
            note,
            cancel_reason,
            attempt: None,
            failed: None,
            notice: None,
            on_ack: Callback::new(|_: ()| {}),
            on_support: Callback::new(|_: ()| {}),
            on_cancel: Callback::new(|_: ()| {}),
            on_retry: Callback::new(|_: ()| {}),
            on_retry_threads: Callback::new(|_: ()| {}),
            on_retry_evidence: Callback::new(|_: ()| {}),
            on_withdraw: Callback::new(|_: String| {}),
            upload_available: true,
            upload_file: None,
            upload_attempt: None,
            upload_failed: None,
            upload_notice: None,
            on_upload_pick: Callback::new(|_: dioxus::html::FileData| {}),
            on_upload: Callback::new(|_: ()| {}),
            on_retry_upload: Callback::new(|_: ()| {}),
        }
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
}

impl Tree {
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
}

impl Tree {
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

fn click(dom: &mut VirtualDom, tree: &Tree, label: &str) {
    install();
    let id = tree.button_id(label);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
}

fn submit(dom: &mut VirtualDom, tree: &Tree) {
    install();
    let id = tree.el_id("form");
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: String::new(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "submit", event, id);
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        verified: false,
    }
}

fn sample_records() -> Vec<PortalRecord> {
    vec![
        PortalRecord {
            binding_id: "binding-1".to_owned(),
            binding_version: 3,
            order_id: "order-1".to_owned(),
            number: "SO-1".to_owned(),
            kind: "sales".to_owned(),
            state: "confirmed".to_owned(),
            due_date: "2026-02-01".to_owned(),
            currency: "THB".to_owned(),
            updated_at: 10,
            fulfillments: vec![Fulfillment {
                number: "DN-1".to_owned(),
                created_at: 9,
                recorded: true,
            }],
            actions: vec![RecordAction {
                action: "request_support".to_owned(),
                created_at: 8,
            }],
            pending_refunds: Vec::new(),
            shared_files: vec![SharedFile {
                link_id: "link-1".to_owned(),
                label: "Invoice".to_owned(),
                preview_available: true,
            }],
            purchase: Some(PurchaseControls {
                settle_existing: true,
                history: true,
                revision: "rev-1".to_owned(),
                identity_revision: "id-1".to_owned(),
            }),
            support_threads: None,
        },
        PortalRecord {
            binding_id: "binding-2".to_owned(),
            binding_version: 1,
            order_id: "order-2".to_owned(),
            number: "SO-2".to_owned(),
            kind: "quote".to_owned(),
            state: "converted".to_owned(),
            due_date: "2026-03-01".to_owned(),
            currency: "USD".to_owned(),
            updated_at: 11,
            fulfillments: Vec::new(),
            actions: Vec::new(),
            pending_refunds: Vec::new(),
            shared_files: Vec::new(),
            purchase: None,
            support_threads: None,
        },
    ]
}

fn sample_tickets() -> Vec<TicketItem> {
    vec![
        TicketItem {
            id: "tb1".to_owned(),
            ticket_id: "t1".to_owned(),
            subject: "Help".to_owned(),
            summary: "Need help".to_owned(),
            customer_name: "Ann".to_owned(),
            version: 2,
            expires_at: 999,
            response: Some(TicketResponse {
                id: "resp-1".to_owned(),
                version: 1,
                message: "on it".to_owned(),
                published_at: 110,
            }),
            acknowledged_at: None,
            shared_files: vec![SharedFile {
                link_id: "link-1".to_owned(),
                label: "Photo".to_owned(),
                preview_available: true,
            }],
        },
        TicketItem {
            id: "tb2".to_owned(),
            ticket_id: "t2".to_owned(),
            subject: "Delivery question".to_owned(),
            summary: "When will it arrive".to_owned(),
            customer_name: "Ben".to_owned(),
            version: 1,
            expires_at: 888,
            response: None,
            acknowledged_at: None,
            shared_files: Vec::new(),
        },
    ]
}

fn sample_threads() -> Vec<Thread> {
    vec![
        Thread {
            request_id: "req-1".to_owned(),
            requested_at: 100,
            note: "help".to_owned(),
            response: Some(ThreadResponse {
                id: "resp-1".to_owned(),
                version: 1,
                message: "on it".to_owned(),
                published_at: 110,
            }),
            acknowledged_at: None,
            closed_at: None,
        },
        Thread {
            request_id: "req-2".to_owned(),
            requested_at: 90,
            note: "again".to_owned(),
            response: None,
            acknowledged_at: Some(95),
            closed_at: None,
        },
    ]
}

#[derive(Clone)]
struct Gate {
    state: Arc<Mutex<GateState>>,
}

struct GateState {
    value: Option<Result<TicketProjection, PortalError>>,
    waker: Option<Waker>,
}

struct GateFut {
    state: Arc<Mutex<GateState>>,
}

impl Gate {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(GateState {
                value: None,
                waker: None,
            })),
        }
    }

    fn release(&self, value: Result<TicketProjection, PortalError>) {
        let waker = {
            let mut state = self.state.lock().expect("gate");
            state.value = Some(value);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn wait(&self) -> GateFut {
        GateFut {
            state: self.state.clone(),
        }
    }
}

impl Future for GateFut {
    type Output = Result<TicketProjection, PortalError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.state.lock().expect("gate");
        match &state.value {
            Some(value) => Poll::Ready(value.clone()),
            None => {
                state.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[derive(Clone)]
struct ScopeGate {
    state: Arc<Mutex<ScopeGateState>>,
}

struct ScopeGateState {
    value: Option<Result<Option<BindingScope>, PortalError>>,
    waker: Option<Waker>,
}

struct ScopeGateFut {
    state: Arc<Mutex<ScopeGateState>>,
}

impl ScopeGate {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(ScopeGateState {
                value: None,
                waker: None,
            })),
        }
    }

    fn release(&self, value: Result<Option<BindingScope>, PortalError>) {
        let waker = {
            let mut state = self.state.lock().expect("scope gate");
            state.value = Some(value);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn wait(&self) -> ScopeGateFut {
        ScopeGateFut {
            state: self.state.clone(),
        }
    }
}

impl Future for ScopeGateFut {
    type Output = Result<Option<BindingScope>, PortalError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.state.lock().expect("scope gate");
        match &state.value {
            Some(value) => Poll::Ready(value.clone()),
            None => {
                state.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[derive(Clone)]
struct Fake {
    page: PortalPage,
    scope: Option<BindingScope>,
    threads: Option<Vec<Thread>>,
    quick: QuickAccess,
    tickets: TicketProjection,
    stale: Option<TicketItem>,
    fail: Option<PortalError>,
    acks: Arc<AtomicUsize>,
    support_acks: Arc<AtomicUsize>,
    record_actions: Arc<AtomicUsize>,
    ack_keys: Arc<Mutex<Vec<String>>>,
    ack_pending: bool,
    ack_fail_first: bool,
    ack_conflict_first: bool,
    tickets_gate: Option<Gate>,
    scope_gate: Option<ScopeGate>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            page: PortalPage {
                items: sample_records(),
            },
            scope: Some(BindingScope {
                id: "binding-1".to_owned(),
                company_id: "co1".to_owned(),
                branch_id: Some("bkk".to_owned()),
                department_id: None,
                version: 3,
            }),
            threads: Some(sample_threads()),
            quick: QuickAccess {
                pinned_ids: Some(vec!["order:binding-1".to_owned()]),
                version: 2,
            },
            tickets: TicketProjection {
                schema_available: true,
                context_key: "ctx1".to_owned(),
                items: sample_tickets(),
            },
            stale: None,
            fail: None,
            acks: Arc::new(AtomicUsize::new(0)),
            support_acks: Arc::new(AtomicUsize::new(0)),
            record_actions: Arc::new(AtomicUsize::new(0)),
            ack_keys: Arc::new(Mutex::new(Vec::new())),
            ack_pending: false,
            ack_fail_first: false,
            ack_conflict_first: false,
            tickets_gate: None,
            scope_gate: None,
        }
    }

    fn empty() -> Self {
        Self {
            page: PortalPage { items: Vec::new() },
            scope: None,
            threads: Some(Vec::new()),
            quick: QuickAccess {
                pinned_ids: None,
                version: 0,
            },
            tickets: TicketProjection {
                schema_available: true,
                context_key: "ctx1".to_owned(),
                items: Vec::new(),
            },
            stale: None,
            fail: None,
            acks: Arc::new(AtomicUsize::new(0)),
            support_acks: Arc::new(AtomicUsize::new(0)),
            record_actions: Arc::new(AtomicUsize::new(0)),
            ack_keys: Arc::new(Mutex::new(Vec::new())),
            ack_pending: false,
            ack_fail_first: false,
            ack_conflict_first: false,
            tickets_gate: None,
            scope_gate: None,
        }
    }

    fn failing(error: PortalError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn without_ticket_schema() -> Self {
        let mut fake = Self::empty();
        fake.tickets.schema_available = false;
        fake
    }

    fn stale_ticket() -> Self {
        let mut fake = Self::sample();
        let old = fake.tickets.items[0].clone();
        fake.tickets.items.retain(|item| item.id != "tb1");
        fake.stale = Some(old);
        fake
    }
}

impl PortalPort for Fake {
    fn list_records<'a>(&'a self) -> Fut<'a, PortalPage> {
        let page = self.page.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_record_scope<'a>(&'a self, binding_id: &'a str) -> Fut<'a, Option<BindingScope>> {
        if let Some(gate) = &self.scope_gate {
            let gate = gate.clone();
            return Box::pin(async move { gate.wait().await });
        }
        let found = self
            .scope
            .as_ref()
            .filter(|scope| scope.id == binding_id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_support_threads<'a>(&'a self, binding_id: &'a str) -> Fut<'a, Option<Vec<Thread>>> {
        let found = self
            .scope
            .as_ref()
            .filter(|scope| scope.id == binding_id)
            .map(|_| self.threads.clone().unwrap_or_default());
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_quick_access<'a>(&'a self) -> Fut<'a, QuickAccess> {
        let quick = self.quick.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(quick),
            }
        })
    }

    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketProjection> {
        if let Some(gate) = &self.tickets_gate {
            let gate = gate.clone();
            return Box::pin(async move { gate.wait().await });
        }
        let tickets = self.tickets.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(tickets),
            }
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketItem>> {
        let found = self
            .tickets
            .items
            .iter()
            .find(|item| item.id == id)
            .cloned()
            .or_else(|| self.stale.clone().filter(|item| item.id == id));
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn acknowledge_ticket<'a>(
        &'a self,
        _binding_id: &'a str,
        _expected_version: i64,
        _response_id: &'a str,
        _response_version: i64,
        _note: &'a str,
        key: &'a str,
    ) -> Fut<'a, TicketAckReceipt> {
        let call = self.acks.fetch_add(1, Ordering::SeqCst);
        self.ack_keys
            .lock()
            .expect("ack keys")
            .push(key.to_owned());
        let pending = self.ack_pending || (self.ack_fail_first && call > 0);
        let fail = if self.ack_conflict_first && call == 0 {
            Some(PortalError::Conflict("stale response".to_owned()))
        } else if self.ack_fail_first && call == 0 {
            Some(PortalError::Unavailable("ack unknown".to_owned()))
        } else {
            None
        };
        Box::pin(async move {
            if pending {
                std::future::pending::<()>().await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(TicketAckReceipt {
                    id: "ack-1".to_owned(),
                    binding_id: "tb1".to_owned(),
                    response_id: "resp-1".to_owned(),
                    response_version: 1,
                    status: "recorded".to_owned(),
                    created_at: 1,
                }),
            }
        })
    }

    fn list_evidence_sets<'a>(
        &'a self,
        _binding_id: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, Vec<EvidenceSet>> {
        let sets = sample_evidence();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(sets),
            }
        })
    }

    fn acknowledge_support<'a>(
        &'a self,
        _binding_id: &'a str,
        _expected_version: i64,
        _request_id: &'a str,
        _response_id: &'a str,
        _response_version: i64,
        _note: &'a str,
        _key: &'a str,
    ) -> Fut<'a, SupportAckReceipt> {
        self.support_acks.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "support acknowledgement unavailable in test".to_owned(),
            ))
        })
    }

    fn submit_record_action<'a>(
        &'a self,
        _binding_id: &'a str,
        _expected_version: i64,
        _action: &'a str,
        _note: &'a str,
        _attachment_set_ids: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, RecordReceipt> {
        self.record_actions.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            Err(PortalError::Unavailable(
                "record actions unavailable in test".to_owned(),
            ))
        })
    }
}

#[test]
fn portal_home_renders_rows_quick_access_and_ticket_link() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Customer portal · acme");
    assert_has(&rendered, "Customer documents");
    assert_has(&rendered, "Only documents explicitly approved for your verified account are shown.");
    assert_has(&rendered, "/customer-portal/acme/tickets");
    assert_has(&rendered, "Support tickets");
    assert_has(&rendered, "SO-1");
    assert_has(&rendered, "sales · confirmed · due 2026-02-01");
    assert_has(&rendered, "THB");
    assert_has(&rendered, "SO-2");
    assert_has(&rendered, "quote · converted · due 2026-03-01");
    assert_has(&rendered, "USD");
    assert_has(&rendered, "Quick access");
    assert_has(&rendered, "Save quick access");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn portal_home_empty_shows_empty_state() {
    let rendered = render(home_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No approved documents yet");
    assert_has(&rendered, "Documents approved for your verified account will appear here.");
    assert_lacks(&rendered, "SO-1");
}

#[test]
fn portal_home_unauthorized_shows_sign_in() {
    let rendered = render(
        home_root,
        props(Fake::failing(PortalError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "SO-1");
}

#[test]
fn portal_home_unavailable_shows_error() {
    let rendered = render(
        home_root,
        props(
            Fake::failing(PortalError::Unavailable("portal down".to_owned())),
            "",
        ),
    );
    assert_has(&rendered, "portal down");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "SO-1");
}

#[test]
fn ticket_list_renders_cards_response_and_files() {
    let rendered = render(ticket_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Customer portal · acme");
    assert_has(&rendered, "Support tickets");
    assert_has(&rendered, "Staff notes and original private files are not shared.");
    assert_has(&rendered, "/customer-portal/acme");
    assert_has(&rendered, "Customer documents");
    assert_has(&rendered, "Help");
    assert_has(&rendered, "Ann");
    assert_has(&rendered, "Need help");
    assert_has(&rendered, "Access expires");
    assert_has(&rendered, "Approved file previews");
    assert_has(&rendered, "Photo");
    assert_has(&rendered, "sanitized preview");
    assert_has(
        &rendered,
        "/api/customer-portal/acme/tickets/tb1/files/link-1/content",
    );
    assert_has(&rendered, "Company response · revision");
    assert_has(&rendered, "on it");
    assert_has(&rendered, "Published");
    assert_has(&rendered, "Optional acknowledgement note");
    assert_has(&rendered, "Acknowledge this response");
    assert_has(&rendered, "Delivery question");
    assert_has(&rendered, "When will it arrive");
    assert_has(&rendered, "The company has not published a response yet.");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert!(rendered.tags.iter().any(|tag| tag == "a"));
}

#[test]
fn ticket_list_empty_shows_empty_state() {
    let rendered = render(ticket_list_root, props(Fake::empty(), ""));
    assert_has(
        &rendered,
        "No support tickets have been approved for this verified account.",
    );
    assert_lacks(&rendered, "Need help");
}

#[test]
fn ticket_list_without_schema_shows_setup_notice() {
    let rendered = render(
        ticket_list_root,
        props(Fake::without_ticket_schema(), ""),
    );
    assert_has(&rendered, "Support ticket access is not ready.");
    assert_has(&rendered, "Contact your administrator to finish setup.");
    assert_lacks(&rendered, "Need help");
}

#[test]
fn ticket_list_unauthorized_shows_sign_in() {
    let rendered = render(
        ticket_list_root,
        props(Fake::failing(PortalError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Need help");
}

fn live_attr_values(tree: &Tree, tag: &str, attr: &str) -> Vec<String> {
    tree.live()
        .into_iter()
        .filter(|idx| tree.els[*idx].tag == tag)
        .filter_map(|idx| {
            tree.els[idx]
                .attrs
                .iter()
                .find(|(name, _)| name.as_str() == attr)
                .map(|(_, value)| value.clone())
        })
        .collect()
}

fn live_link_href(tree: &Tree, label: &str) -> Option<String> {
    tree.live().into_iter().find_map(|idx| {
        let el = &tree.els[idx];
        (el.tag == "a" && tree.text_of(idx).trim() == label)
            .then(|| {
                el.attrs
                    .iter()
                    .find(|(name, _)| name.as_str() == "href")
                    .map(|(_, value)| value.clone())
            })
            .flatten()
    })
}

#[test]
fn ticket_list_unauthorized_final_dom_shows_sign_in_recovery_link() {
    let (_, tree, _) = start(
        ticket_list_root,
        props(Fake::failing(PortalError::Unauthorized), ""),
    );
    assert!(live_has(&tree, "Sign-in required"));
    assert!(live_has(&tree, "session has expired"));
    assert!(live_has(&tree, "Try again"));
    assert!(!live_has(&tree, "Loading your tickets…"));
    assert!(!live_has(&tree, "Need help"));
    assert!(!live_has(&tree, "Delivery question"));
    assert_eq!(
        live_link_href(&tree, "Sign in to continue").as_deref(),
        Some("/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets")
    );
}

#[test]
fn ticket_list_unauthorized_invalid_slug_final_dom_fails_closed() {
    let mut root = props(Fake::failing(PortalError::Unauthorized), "");
    root.holding_slug = "a/b".to_owned();
    let (_, tree, _) = start(ticket_list_root, root);
    assert!(live_has(&tree, "Sign-in required"));
    assert!(live_has(&tree, "Try again"));
    assert!(!live_has(&tree, "Loading your tickets…"));
    assert!(!live_has(&tree, "Sign in to continue"));
    assert!(!live_has(&tree, "Need help"));
    assert_eq!(live_link_href(&tree, "Sign in to continue"), None);
    assert!(
        !live_attr_values(&tree, "a", "href")
            .iter()
            .any(|href| href.contains("/public/launch"))
    );
}

#[test]
fn ticket_list_unavailable_final_dom_shows_error_and_retry() {
    let (_, tree, _) = start(
        ticket_list_root,
        props(
            Fake::failing(PortalError::Unavailable("tickets down".to_owned())),
            "",
        ),
    );
    assert!(live_has(&tree, "tickets down"));
    assert!(live_has(&tree, "Try again"));
    assert!(!live_has(&tree, "Loading your tickets…"));
    assert!(!live_has(&tree, "Sign-in required"));
    assert!(!live_has(&tree, "Sign in to continue"));
    assert!(!live_has(&tree, "Need help"));
    assert!(
        !live_attr_values(&tree, "a", "href")
            .iter()
            .any(|href| href.contains("/public/launch"))
    );
}

#[test]
fn ticket_list_cards_final_dom_carry_legacy_anchor_ids() {
    let (_, tree, _) = start(ticket_list_root, props(Fake::sample(), ""));
    assert!(live_has(&tree, "Need help"));
    assert!(!live_has(&tree, "Loading your tickets…"));
    let ids = live_attr_values(&tree, "article", "id");
    assert!(ids.iter().any(|id| id == "support-ticket-tb1"));
    assert!(ids.iter().any(|id| id == "support-ticket-tb2"));
}

#[test]
fn ticket_record_renders_detail_response_and_acknowledgement() {
    let rendered = render(ticket_record_root, props(Fake::sample(), "tb1"));
    assert_has(&rendered, "Customer portal · acme");
    assert_has(&rendered, "Support ticket");
    assert_has(&rendered, "/customer-portal/acme/tickets");
    assert_has(&rendered, "Help");
    assert_has(&rendered, "Need help");
    assert_has(&rendered, "Company response · revision");
    assert_has(&rendered, "Acknowledge this response");
    assert_has(&rendered, "/api/customer-portal/acme/tickets/tb1/files/link-1/content");
    assert_lacks(&rendered, "Delivery question");
}

#[test]
fn ticket_record_missing_shows_not_found() {
    let rendered = render(ticket_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Ticket not found");
    assert_has(
        &rendered,
        "This ticket is not approved for your verified account, or it may belong to another holding.",
    );
    assert_lacks(&rendered, "Need help");
}

#[test]
fn ticket_record_unauthorized_shows_sign_in() {
    let rendered = render(
        ticket_record_root,
        props(Fake::failing(PortalError::Unauthorized), "tb1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Need help");
}

#[test]
fn enroll_form_renders_signup_and_signin_cards() {
    let rendered = render(enroll_root, props(Fake::sample(), "tok-1"));
    assert_has(&rendered, "Customer portal");
    assert_has(&rendered, "Accept Customer Portal invitation");
    assert_has(&rendered, "Create the invited account");
    assert_has(&rendered, "Your name");
    assert_has(&rendered, "Choose a password");
    assert_has(&rendered, "Create invited account");
    assert_has(&rendered, "Already have an account?");
    assert_has(&rendered, "Sign in to ERPX Account");
    assert_has(&rendered, "/login");
    assert_has(&rendered, "Accept while signed in");
    assert!(rendered.tags.iter().any(|tag| tag == "input"));
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn enroll_form_without_token_shows_invitation_required() {
    let rendered = render(enroll_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Invitation link required");
    assert_has(&rendered, "Open the complete private invitation link from your email.");
    assert_lacks(&rendered, "Create the invited account");
}

#[test]
fn enroll_form_verified_shows_verified_note() {
    let mut root = props(Fake::sample(), "tok-1");
    root.verified = true;
    let rendered = render(enroll_root, root);
    assert_has(
        &rendered,
        "Your email verification step is complete. Sign in with the invited account, then accept the invitation.",
    );
    assert_has(&rendered, "Create the invited account");
    assert_lacks(&rendered, "Invitation link required");
}

#[test]
fn enroll_notice_unverified_shows_verification_step() {
    let rendered = render(notice_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Accept Customer Portal invitation");
    assert_has(&rendered, "Verify your email, then continue to accept the invitation.");
    assert_lacks(&rendered, "Your email is verified.");
}

#[test]
fn enroll_notice_verified_shows_verified_step() {
    let mut root = props(Fake::sample(), "");
    root.verified = true;
    let rendered = render(notice_root, root);
    assert_has(&rendered, "Accept Customer Portal invitation");
    assert_has(&rendered, "Your email is verified. Continue to accept the invitation.");
    assert_lacks(&rendered, "Verify your email, then continue");
}

fn sample_scope() -> BindingScope {
    BindingScope {
        id: "binding-1".to_owned(),
        company_id: "co1".to_owned(),
        branch_id: Some("bkk".to_owned()),
        department_id: None,
        version: 3,
    }
}

fn open_record() -> PortalRecord {
    let mut record = sample_records()[0].clone();
    record.actions.clear();
    record
}

fn sample_evidence() -> Vec<EvidenceSet> {
    vec![EvidenceSet {
        id: "set-1".to_owned(),
        component_ref: Some("request_support".to_owned()),
        state: "draft".to_owned(),
        required_count: 1,
        expected_target_version: 3,
        links: vec![EvidenceLink {
            id: "evidence-1".to_owned(),
            filename: "evidence-1.jpg".to_owned(),
            media_type: "image/jpeg".to_owned(),
            bytes: Some(10),
            source_state: Some("available".to_owned()),
            link_state: "draft".to_owned(),
            preview_available: false,
            created_at: 1,
            expires_at: 999,
            bound_at: None,
        }],
    }]
}

fn detail_props(record: PortalRecord, scope: Option<BindingScope>) -> DetailProps {
    DetailProps {
        record,
        scope,
        evidence: sample_evidence(),
    }
}

#[test]
fn record_detail_suppresses_actions_for_denied_or_closed_records() {
    let authorized = render(detail_root, detail_props(open_record(), Some(sample_scope())));
    assert_has(&authorized, "Company co1 · version 3");
    assert_has(&authorized, "Add evidence files");
    assert_has(&authorized, "Photo or document (up to 10 MB)");
    assert_has(&authorized, "Add evidence file");
    assert_has(&authorized, "evidence-1.jpg");
    assert_has(&authorized, "Withdraw file");
    assert_has(&authorized, "Reason for withdrawing a file");
    assert!(authorized.tags.iter().any(|tag| tag == "input"));

    let denied = render(detail_root, detail_props(open_record(), None));
    assert_has(&denied, "This document is not available to your account.");
    assert_lacks(&denied, "Add evidence files");
    assert_lacks(&denied, "Add evidence file");
    assert_lacks(&denied, "Photo or document (up to 10 MB)");
    assert_lacks(&denied, "Withdraw file");
    assert_lacks(&denied, "Reason for withdrawing a file");
    assert!(!denied.tags.iter().any(|tag| tag == "input"));

    let mut closed = open_record();
    closed
        .purchase
        .as_mut()
        .expect("sample purchase")
        .settle_existing = false;
    let stale = render(detail_root, detail_props(closed, Some(sample_scope())));
    assert_has(&stale, "Company co1 · version 3");
    assert_has(
        &stale,
        "This document is retained for history. New actions are unavailable.",
    );
    assert_lacks(&stale, "Add evidence files");
    assert_lacks(&stale, "Add evidence file");
    assert_lacks(&stale, "Photo or document (up to 10 MB)");
    assert_lacks(&stale, "Withdraw file");
    assert_lacks(&stale, "Reason for withdrawing a file");
    assert!(!stale.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn record_detail_shows_pending_refunds_and_cancellation_for_confirmed_records() {
    let mut record = open_record();
    record.pending_refunds = vec![PendingRefund {
        number: "RET-1".to_owned(),
        amount_minor: 10000,
        outstanding_minor: 4000,
        currency: "THB".to_owned(),
        status: "pending".to_owned(),
        created_at: 1709251200000,
    }];
    let rendered = render(detail_root, detail_props(record, Some(sample_scope())));
    assert_has(&rendered, "Pending refunds");
    assert_has(&rendered, "RET-1");
    assert_has(&rendered, "THB 40.00 outstanding of THB 100.00");
    assert_has(&rendered, "pending");
    assert_has(&rendered, "2024-03-01");
    assert_has(&rendered, "Cancellation reason");
    assert_has(&rendered, "Request cancellation");
    assert!(rendered.tags.iter().any(|tag| tag == "textarea"));

    let mut recorded = open_record();
    recorded.actions.push(RecordAction {
        action: "request_cancellation".to_owned(),
        created_at: 8,
    });
    let recorded = render(
        detail_root,
        detail_props(recorded, Some(sample_scope())),
    );
    assert_has(
        &recorded,
        "Cancellation requested. The company will review your request.",
    );
    assert_lacks(&recorded, "Cancellation reason");
    assert_lacks(&recorded, "Request cancellation");

    let mut fulfilled = open_record();
    fulfilled.state = "fulfilled".to_owned();
    let fulfilled = render(
        detail_root,
        detail_props(fulfilled, Some(sample_scope())),
    );
    assert_lacks(&fulfilled, "Cancellation reason");
    assert_lacks(&fulfilled, "Request cancellation");

    let denied = render(detail_root, detail_props(open_record(), None));
    assert_lacks(&denied, "Cancellation reason");
    assert_lacks(&denied, "Request cancellation");
}

#[test]
fn record_detail_suppresses_actions_when_requested_or_history_closed() {
    let requested = render(
        detail_root,
        detail_props(sample_records()[0].clone(), Some(sample_scope())),
    );
    assert_has(&requested, "SO-1");
    assert_has(&requested, "Company co1 · version 3");
    assert_has(&requested, "DN-1");
    assert_has(&requested, "Invoice");
    assert_has(&requested, "evidence-1.jpg");
    assert_has(&requested, "Support requested.");
    assert_has(&requested, "Acknowledge delivery");
    assert_lacks(&requested, "Send support request");
    assert_lacks(&requested, "Add evidence files");
    assert_lacks(&requested, "Add evidence file");
    assert_lacks(&requested, "Withdraw file");
    assert_lacks(&requested, "Reason for withdrawing a file");
    assert!(!requested.tags.iter().any(|tag| tag == "input"));

    let mut closed = open_record();
    closed
        .purchase
        .as_mut()
        .expect("sample purchase")
        .history = false;
    let stale = render(detail_root, detail_props(closed, Some(sample_scope())));
    assert_has(&stale, "Company co1 · version 3");
    assert_has(&stale, "DN-1");
    assert_has(&stale, "evidence-1.jpg");
    assert_has(
        &stale,
        "This document is retained for history. New actions are unavailable.",
    );
    assert_lacks(&stale, "Add evidence files");
    assert_lacks(&stale, "Add evidence file");
    assert_lacks(&stale, "Withdraw file");
    assert_lacks(&stale, "Reason for withdrawing a file");
    assert!(!stale.tags.iter().any(|tag| tag == "input"));
}

#[test]
fn portal_home_stale_scope_version_hides_details_and_blocks_queries() {
    let mut matched_fake = Fake::sample();
    matched_fake.page.items[0].actions.clear();
    let matched_support = matched_fake.support_acks.clone();
    let matched_actions = matched_fake.record_actions.clone();
    let (mut dom, mut tree, mut out) = start(home_root, props(matched_fake, ""));
    click(&mut dom, &tree, "Open SO-1");
    pump(&mut dom, &mut tree, &mut out);
    assert_has(&out, "Company co1 · version 3");
    assert_has(&out, "evidence-1.jpg");
    assert_has(&out, "on it");
    assert!(live_has(&tree, "Acknowledge this response"));
    assert_eq!(matched_support.load(Ordering::SeqCst), 0);
    assert_eq!(matched_actions.load(Ordering::SeqCst), 0);

    let mut stale_fake = Fake::sample();
    stale_fake.page.items[0].actions.clear();
    stale_fake.scope.as_mut().expect("sample scope").version = 2;
    let stale_support = stale_fake.support_acks.clone();
    let stale_actions = stale_fake.record_actions.clone();
    let (mut dom, mut tree, mut out) = start(home_root, props(stale_fake, ""));
    click(&mut dom, &tree, "Open SO-1");
    pump(&mut dom, &mut tree, &mut out);
    assert_has(&out, "This document is not available to your account.");
    assert_lacks(&out, "Company co1 · version 2");
    assert_lacks(&out, "evidence-1.jpg");
    assert_lacks(&out, "on it");
    assert_lacks(&out, "Acknowledge this response");
    assert!(!live_has(&tree, "Acknowledge this response"));
    if live_has(&tree, "Acknowledge this response") {
        click(&mut dom, &tree, "Acknowledge this response");
        pump(&mut dom, &mut tree, &mut out);
    }
    assert_eq!(stale_support.load(Ordering::SeqCst), 0);
    assert_eq!(stale_actions.load(Ordering::SeqCst), 0);
}

#[test]
fn ticket_navigation_scoped_reply_then_stale_context_clears_detail() {
    let list = render(ticket_list_root, props(Fake::sample(), ""));
    assert_has(&list, "Open ticket");
    assert_has(&list, "Help");

    let record = render(ticket_record_root, props(Fake::sample(), "tb1"));
    assert_has(&record, "Help");
    assert_has(&record, "Need help");
    assert_has(&record, "on it");
    assert_has(&record, "Acknowledge this response");
    assert_has(
        &record,
        "/api/customer-portal/acme/tickets/tb1/files/link-1/content",
    );

    let stale = render(ticket_record_root, props(Fake::stale_ticket(), "tb1"));
    assert_has(&stale, "Ticket not found");
    assert_has(
        &stale,
        "This ticket is not approved for your verified account, or it may belong to another holding.",
    );
    assert_lacks(&stale, "Need help");
    assert_lacks(&stale, "Company response");
    assert_lacks(&stale, "Acknowledge this response");
    assert_lacks(&stale, "Photo");
    assert_lacks(&stale, "/tickets/tb1/files/link-1/content");
}

#[test]
fn ticket_ack_pending_ignores_repeated_click_and_form_submit() {
    let mut fake = Fake::sample();
    fake.ack_pending = true;
    let acks = fake.acks.clone();
    let keys = fake.ack_keys.clone();
    let (mut dom, mut tree, mut out) = start(ticket_list_root, props(fake, ""));
    click(&mut dom, &tree, "Acknowledge this response");
    click(&mut dom, &tree, "Acknowledge this response");
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(acks.load(Ordering::SeqCst), 1);
    assert_has(&out, "Sending acknowledgement…");
    click(&mut dom, &tree, "Acknowledge this response");
    pump(&mut dom, &mut tree, &mut out);
    submit(&mut dom, &tree);
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(acks.load(Ordering::SeqCst), 1);
    assert_eq!(keys.lock().expect("ack keys").len(), 1);
}

#[test]
fn ticket_ack_unknown_outcome_retries_once_with_same_key() {
    let mut fake = Fake::sample();
    fake.ack_fail_first = true;
    let acks = fake.acks.clone();
    let keys = fake.ack_keys.clone();
    let (mut dom, mut tree, mut out) = start(ticket_list_root, props(fake, ""));
    click(&mut dom, &tree, "Acknowledge this response");
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(acks.load(Ordering::SeqCst), 1);
    assert_has(&out, "Retry acknowledgement");
    assert_has(&out, "no confirmed result");
    submit(&mut dom, &tree);
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(acks.load(Ordering::SeqCst), 1);
    click(&mut dom, &tree, "Retry acknowledgement");
    click(&mut dom, &tree, "Retry acknowledgement");
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(acks.load(Ordering::SeqCst), 2);
    let sent = keys.lock().expect("ack keys").clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1]);
    click(&mut dom, &tree, "Acknowledge this response");
    pump(&mut dom, &mut tree, &mut out);
    submit(&mut dom, &tree);
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(acks.load(Ordering::SeqCst), 2);
    assert_eq!(keys.lock().expect("ack keys").len(), 2);
}

#[test]
fn ticket_ack_conflict_denial_clears_held_attempt_and_fresh_arm_reuses_key() {
    let mut fake = Fake::sample();
    fake.ack_conflict_first = true;
    let acks = fake.acks.clone();
    let keys = fake.ack_keys.clone();
    let (mut dom, mut tree, mut out) = start(ticket_list_root, props(fake, ""));
    click(&mut dom, &tree, "Acknowledge this response");
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(acks.load(Ordering::SeqCst), 1);
    assert!(live_has(&tree, "stale response"));
    assert!(!live_has(&tree, "Retry acknowledgement"));
    assert!(!live_has(&tree, "exactly as submitted"));
    submit(&mut dom, &tree);
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(acks.load(Ordering::SeqCst), 1);
    click(&mut dom, &tree, "Acknowledge this response");
    click(&mut dom, &tree, "Acknowledge this response");
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(acks.load(Ordering::SeqCst), 2);
    let sent = keys.lock().expect("ack keys").clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1]);
    assert!(!live_has(&tree, "stale response"));
    assert!(live_has(&tree, "Your acknowledgement was recorded."));
}

fn live_has(tree: &Tree, needle: &str) -> bool {
    tree.text_of(0).contains(needle)
}

fn old_item() -> TicketItem {
    let mut item = sample_tickets().into_iter().next().expect("sample ticket");
    item.id = "tb-old".to_owned();
    item.subject = "Old session ticket".to_owned();
    item.summary = "Old session summary".to_owned();
    if let Some(response) = &mut item.response {
        response.id = "resp-old".to_owned();
        response.message = "old session response".to_owned();
    }
    item
}

fn old_projection() -> TicketProjection {
    TicketProjection {
        schema_available: true,
        context_key: "ctx-old".to_owned(),
        items: vec![old_item()],
    }
}

fn switch_scenario(old_outcome: Result<TicketProjection, PortalError>) {
    let mut old = Fake::sample();
    old.tickets = old_projection();
    let gate = Gate::new();
    old.tickets_gate = Some(gate.clone());
    let old_acks = old.acks.clone();
    let old_keys = old.ack_keys.clone();
    let mut new = Fake::sample();
    let mut item = sample_tickets().into_iter().next().expect("sample ticket");
    item.subject = "New session ticket".to_owned();
    item.summary = "New session summary".to_owned();
    if let Some(response) = &mut item.response {
        response.message = "new session response".to_owned();
    }
    new.tickets = TicketProjection {
        schema_available: true,
        context_key: "ctx-new".to_owned(),
        items: vec![item],
    };
    let new_acks = new.acks.clone();
    let new_keys = new.ack_keys.clone();
    let flip = Arc::new(AtomicBool::new(false));
    let (mut dom, mut tree, mut out) = start(
        ticket_switch_root,
        SwitchProps {
            first: Port(Arc::new(old)),
            second: Port(Arc::new(new)),
            gate: flip.clone(),
        },
    );
    assert!(live_has(&tree, "Loading your tickets…"));
    assert!(live_has(&tree, "Customer portal · acme"));
    assert!(!live_has(&tree, "New session ticket"));
    assert!(!live_has(&tree, "Old session ticket"));
    flip.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    pump(&mut dom, &mut tree, &mut out);
    gate.release(old_outcome);
    pump(&mut dom, &mut tree, &mut out);
    assert!(live_has(&tree, "Customer portal · northstar"));
    assert!(live_has(&tree, "New session ticket"));
    assert!(live_has(&tree, "new session response"));
    assert!(!live_has(&tree, "Old session ticket"));
    assert!(!live_has(&tree, "old session response"));
    assert!(!live_has(&tree, "old session unavailable"));
    assert_has(&out, "New session ticket");
    assert_lacks(&out, "Old session ticket");
    assert_lacks(&out, "Old session summary");
    assert_lacks(&out, "old session response");
    assert_lacks(&out, "old session unavailable");
    assert_eq!(old_acks.load(Ordering::SeqCst), 0);
    click(&mut dom, &tree, "Acknowledge this response");
    pump(&mut dom, &mut tree, &mut out);
    assert_eq!(new_acks.load(Ordering::SeqCst), 1);
    assert_eq!(old_acks.load(Ordering::SeqCst), 0);
    assert_eq!(new_keys.lock().expect("ack keys").len(), 1);
    assert_eq!(old_keys.lock().expect("ack keys").len(), 0);
    assert!(live_has(&tree, "New session ticket"));
    assert!(!live_has(&tree, "Old session ticket"));
    assert!(!live_has(&tree, "old session unavailable"));
}

#[test]
fn ticket_list_actor_switch_drops_inflight_old_session_and_keeps_new_scope() {
    switch_scenario(Ok(old_projection()));
    switch_scenario(Err(PortalError::Unavailable(
        "old session unavailable".to_owned(),
    )));
}

#[test]
fn portal_home_scope_loading_then_failure_shows_error_without_record_detail() {
    let mut fake = Fake::sample();
    fake.page.items[0].actions.clear();
    fake.threads = Some(vec![Thread {
        request_id: "req-9".to_owned(),
        requested_at: 5,
        note: "secret-thread-note".to_owned(),
        response: Some(ThreadResponse {
            id: "resp-9".to_owned(),
            version: 1,
            message: "confidential reply".to_owned(),
            published_at: 110,
        }),
        acknowledged_at: None,
        closed_at: None,
    }]);
    let gate = ScopeGate::new();
    fake.scope_gate = Some(gate.clone());
    let (mut dom, mut tree, mut out) = start(preselected_home_root, props(fake, "binding-1"));
    assert!(live_has(&tree, "Opening document…"));
    assert!(live_has(&tree, "SO-1"));
    assert!(!live_has(&tree, "Deliveries"));
    assert!(!live_has(&tree, "DN-1"));
    assert!(!live_has(&tree, "secret-thread-note"));
    assert!(!live_has(&tree, "confidential reply"));
    assert!(!live_has(&tree, "evidence-1.jpg"));
    assert!(!live_has(&tree, "Acknowledge this response"));
    gate.release(Err(PortalError::NotFound));
    pump(&mut dom, &mut tree, &mut out);
    assert!(live_has(&tree, "That record was not found."));
    assert!(live_has(&tree, "SO-1"));
    assert!(!live_has(&tree, "Opening document…"));
    assert!(!live_has(&tree, "Deliveries"));
    assert!(!live_has(&tree, "DN-1"));
    assert!(!live_has(&tree, "secret-thread-note"));
    assert!(!live_has(&tree, "confidential reply"));
    assert!(!live_has(&tree, "evidence-1.jpg"));
    assert!(!live_has(&tree, "Acknowledge this response"));
}

#[test]
fn portal_home_preselected_missing_document_shows_unavailable_without_detail_or_actions() {
    let (_, tree, out) = start(
        preselected_home_root,
        props(Fake::sample(), "binding-gone"),
    );
    assert!(live_has(&tree, "This document is not available to your account."));
    assert!(live_has(&tree, "SO-1"));
    assert!(!live_has(&tree, "Opening document…"));
    assert!(!live_has(&tree, "DN-1"));
    assert!(!live_has(&tree, "Invoice"));
    assert!(!live_has(&tree, "Company co1 · version 3"));
    assert!(!live_has(&tree, "evidence-1.jpg"));
    assert!(!live_has(&tree, "on it"));
    assert!(!live_has(&tree, "Acknowledge delivery"));
    assert!(!live_has(&tree, "Send support request"));
    assert!(!live_has(&tree, "Add evidence file"));
    assert!(!live_has(&tree, "Acknowledge this response"));
    assert_lacks(&out, "DN-1");
    assert_lacks(&out, "Invoice");
    assert_lacks(&out, "Company co1 · version 3");
    assert_lacks(&out, "evidence-1.jpg");
    assert_lacks(&out, "Acknowledge delivery");
    assert_lacks(&out, "Send support request");
}

#[test]
fn portal_login_anonymous_safe_next_and_malformed_return_never_go_onward() {
    let anonymous_safe = render(
        login_root,
        LoginProps {
            next: Some("/holdings/acme/customer-portal/acme".to_owned()),
            signed_in: false,
        },
    );
    assert_has(&anonymous_safe, "Work email");
    assert_has(&anonymous_safe, "/forgot-password");
    assert_lacks(&anonymous_safe, "/holdings/acme/customer-portal/acme");
    assert_lacks(&anonymous_safe, "You are signed in.");
    assert_lacks(&anonymous_safe, "Continue");

    let anonymous_malformed = render(
        login_root,
        LoginProps {
            next: Some("//evil.test/holdings/acme".to_owned()),
            signed_in: false,
        },
    );
    assert_has(&anonymous_malformed, "Work email");
    assert_lacks(&anonymous_malformed, "evil.test");
    assert_lacks(&anonymous_malformed, "You are signed in.");
    assert_lacks(&anonymous_malformed, "Continue");

    let (_, tree, _) = start(
        login_root,
        LoginProps {
            next: Some("//evil.test/holdings/acme".to_owned()),
            signed_in: true,
        },
    );
    let href = tree
        .live()
        .into_iter()
        .find_map(|idx| {
            let el = &tree.els[idx];
            (el.tag == "a" && tree.text_of(idx).trim() == "Continue")
                .then(|| {
                    el.attrs
                        .iter()
                        .find(|(name, _)| name.as_str() == "href")
                        .map(|(_, value)| value.clone())
                })
                .flatten()
        })
        .expect("signed-in login onward link");
    assert_eq!(href, "/");
    assert!(!live_has(&tree, "evil.test"));
    assert!(!live_has(&tree, "Work email"));
}
