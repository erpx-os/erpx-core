use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::{Element, VirtualDom};
use erpx_client::{Context, Transport, TransportResponse};
use erpx_quality_product_ui::QualityRoute;

type Calls = Vec<(String, String, Vec<(String, String)>)>;

type Replies = VecDeque<Result<TransportResponse, String>>;

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Calls>>,
    body: String,
    detail: Arc<Mutex<Option<String>>>,
    details: Arc<Mutex<VecDeque<String>>>,
    posts: Arc<Mutex<Replies>>,
}

impl Rec {
    fn new(body: &str) -> Self {
        Self::scripted(body, Vec::new())
    }

    fn scripted(body: &str, posts: Vec<Result<TransportResponse, String>>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            body: body.to_owned(),
            detail: Arc::new(Mutex::new(None)),
            details: Arc::new(Mutex::new(VecDeque::new())),
            posts: Arc::new(Mutex::new(posts.into_iter().collect())),
        }
    }

    fn set_detail(&self, body: &str) {
        *self.detail.lock().expect("detail lock") = Some(body.to_owned());
    }

    fn queue_detail(&self, body: &str) {
        self.details
            .lock()
            .expect("details lock")
            .push_back(body.to_owned());
    }

    fn calls(&self) -> Calls {
        self.log.lock().expect("log lock").clone()
    }

    fn posts(&self) -> Calls {
        self.calls()
            .into_iter()
            .filter(|call| call.0.starts_with("POST"))
            .collect()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        let queued = if url.ends_with("/hold-1") {
            self.details.lock().expect("details lock").pop_front()
        } else {
            None
        };
        let detail = self.detail.lock().expect("detail lock").clone();
        let body = match (url.ends_with("/hold-1"), queued.or(detail)) {
            (true, Some(detail)) => detail,
            _ => self.body.clone(),
        };
        Ok(TransportResponse { status: 200, body })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        self.posts
            .lock()
            .expect("posts lock")
            .pop_front()
            .unwrap_or_else(|| Err("post is not used by reads".to_owned()))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
    }
}

struct Cell {
    rec: Rec,
    company: &'static str,
    user: &'static str,
}

#[derive(Clone)]
struct SwitchProps {
    current: Arc<Mutex<Cell>>,
}

fn switch_root(props: SwitchProps) -> Element {
    let (rec, company, user) = {
        let cell = props.current.lock().expect("switch props");
        (cell.rec.clone(), cell.company, cell.user)
    };
    let context = Context::new(company, "asg-1", 7, 3, Some("bkk".to_owned()), None)
        .expect("context");
    QualityRoute(
        rec,
        "https://acme.example.test".to_owned(),
        "acme".to_owned(),
        None,
        Vec::new(),
        Some(context),
        Some(user.to_owned()),
    )
}

fn collect_texts(out: &mut Vec<String>, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.push(value.clone());
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.push(value.clone()),
            _ => {}
        }
    }
}

fn settle(dom: &mut VirtualDom) -> Vec<String> {
    let mut texts = Vec::new();
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

fn has_text(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|text| text.contains(needle))
}

fn header<'a>(call: &'a (String, String, Vec<(String, String)>), name: &str) -> Option<&'a str> {
    call.2
        .iter()
        .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn workspace_body() -> &'static str {
    r#"{"data":{"holds":[],"stock":[],"lots":[],"products":[],"specifications":[],"specMetrics":[],"canHold":false,"canManageSpecs":false}}"#
}

fn foreign_workspace_body() -> &'static str {
    r#"{"data":{"holds":[{"id":"hold-1","companyId":"co-foreign","branchId":"br-1","warehouseId":"wh-1","productId":"prod-1","lotId":"lot-1","reason":"Supplier damage reported","dueDate":"2026-12-20","status":"held","createdBy":"user-1","lastInspector":null,"lastResult":null,"releasedBy":null,"releaseReason":null,"releasedAt":null,"version":3,"createdAt":100,"updatedAt":100,"specId":"spec-1","specVersion":2,"quantityScope":"lot","heldQuantityMilli":12500,"sourceType":null,"sourceId":null,"cancelRequestedBy":null,"cancelReason":null,"cancelledBy":null,"cancelledAt":null,"dispositionKind":null,"dispositionReason":null,"dispositionRequestedBy":null,"dispositionCountId":null,"dispositionQuantityMilli":null,"disposedBy":null,"disposedAt":null,"inspectionCount":0,"productName":"Widget","productUnit":"pcs","trackingMode":"lot","warehouseName":"Main warehouse","lotCode":"LOT-9","serialNumber":null,"expiryDate":"2027-01-31","eligibleCount":2,"decision":{"canInspect":true,"canRelease":false,"canCancel":true,"canReviewCancellation":false,"canDisposition":false},"nextAction":"Record an independent inspection"}],"stock":[],"lots":[],"products":[],"specifications":[],"specMetrics":[],"canHold":false,"canManageSpecs":false}}"#
}

#[test]
fn quality_route_context_switch_rebuilds_port() {
    let rec = Rec::new(workspace_body());
    let cell = Arc::new(Mutex::new(Cell {
        rec: rec.clone(),
        company: "co-1",
        user: "u-1",
    }));
    let mut dom = VirtualDom::new_with_props(
        switch_root,
        SwitchProps {
            current: cell.clone(),
        },
    );
    let mut tree = Tree::new();
    let mut texts = Vec::new();
    let mutations = dom.rebuild_to_vec();
    collect_texts(&mut texts, &mutations);
    tree.apply(mutations);
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        has_text(&texts, "No quality holds are open in this workspace."),
        "positive workspace fixture was not accepted: {texts:?}"
    );
    let before = rec.calls();
    assert!(!before.is_empty(), "initial workspace fetch missing");
    for call in &before {
        assert_eq!(call.0, "GET");
        assert_eq!(header(call, "x-erpx-context-company"), Some("co-1"));
        assert_eq!(header(call, "x-erpx-context-user"), Some("u-1"));
    }
    let switched_at = before.len();
    {
        let mut switched = cell.lock().expect("switch props");
        switched.company = "co-2";
        switched.user = "u-2";
    }
    dom.mark_all_dirty();
    pump(&mut dom, &mut tree, &mut texts);
    let live = live_text(&tree);
    assert!(
        live.contains("No quality holds are open in this workspace."),
        "switched-context workspace fixture was not accepted: {live}"
    );
    let after = rec.calls();
    let fresh = &after[switched_at..];
    assert!(!fresh.is_empty(), "context switch did not refetch");
    for call in fresh {
        assert_eq!(call.0, "GET");
        assert_eq!(header(call, "x-erpx-context-company"), Some("co-2"));
        assert_eq!(header(call, "x-erpx-context-user"), Some("u-2"));
    }
}

#[test]
fn quality_route_foreign_company_workspace_is_denied_not_rendered() {
    let rec = Rec::new(foreign_workspace_body());
    let cell = Arc::new(Mutex::new(Cell {
        rec: rec.clone(),
        company: "co-1",
        user: "u-1",
    }));
    let mut dom = VirtualDom::new_with_props(
        switch_root,
        SwitchProps {
            current: cell.clone(),
        },
    );
    let mut texts = Vec::new();
    collect_texts(&mut texts, &dom.rebuild_to_vec());
    texts.extend(settle(&mut dom));
    let calls = rec.calls();
    assert!(!calls.is_empty(), "workspace fetch missing");
    for call in &calls {
        assert_eq!(call.0, "GET");
        assert_eq!(header(call, "x-erpx-context-company"), Some("co-1"));
        assert_eq!(header(call, "x-erpx-context-user"), Some("u-1"));
    }
    assert!(
        has_text(&texts, "invalid quality response"),
        "foreign-company workspace was not denied: {texts:?}"
    );
    assert!(
        !has_text(&texts, "No quality holds are open in this workspace."),
        "foreign-company workspace rendered as success: {texts:?}"
    );
}

#[derive(Clone)]
struct RetryProps {
    rec: Rec,
}

impl PartialEq for RetryProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.rec.log, &other.rec.log)
    }
}

fn retry_root(props: RetryProps) -> Element {
    let context = Context::new("co-1", "asg-1", 7, 3, Some("bkk".to_owned()), None)
        .expect("context");
    QualityRoute(
        props.rec,
        "https://acme.example.test".to_owned(),
        "acme".to_owned(),
        Some("https://acme.example.test".to_owned()),
        Vec::new(),
        Some(context),
        Some("u-1".to_owned()),
    )
}

struct El {
    tag: String,
    text: String,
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
                        let at = self.els[parent]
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
                        let at = self.els[parent]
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
                        let at = self.els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { .. } => {}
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

    fn has_button(&self, label: &str) -> bool {
        self.live()
            .into_iter()
            .any(|idx| self.els[idx].tag == "button" && self.text_of(idx).trim() == label)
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

fn pump(dom: &mut VirtualDom, tree: &mut Tree, texts: &mut Vec<String>) {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_texts(texts, &mutations);
        tree.apply(mutations);
        if done {
            break;
        }
    }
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

fn fill(dom: &mut VirtualDom, tree: &mut Tree, texts: &mut Vec<String>, value: &str) {
    let id = tree.el_id("input");
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
    pump(dom, tree, texts);
}

const HOLD: &str = r#"{"id":"hold-1","companyId":"co-1","branchId":"br-1","warehouseId":"wh-1","productId":"prod-1","lotId":"lot-1","reason":"Supplier damage reported","dueDate":"2026-12-20","status":"held","createdBy":"user-1","lastInspector":null,"lastResult":null,"releasedBy":null,"releaseReason":null,"releasedAt":null,"version":3,"createdAt":100,"updatedAt":100,"specId":"spec-1","specVersion":2,"quantityScope":"lot","heldQuantityMilli":12500,"sourceType":null,"sourceId":null,"cancelRequestedBy":null,"cancelReason":null,"cancelledBy":null,"cancelledAt":null,"dispositionKind":null,"dispositionReason":null,"dispositionRequestedBy":null,"dispositionCountId":null,"dispositionQuantityMilli":null,"disposedBy":null,"disposedAt":null,"inspectionCount":0,"productName":"Widget","productUnit":"pcs","trackingMode":"lot","warehouseName":"Main warehouse","lotCode":"LOT-9","serialNumber":null,"expiryDate":"2027-01-31","eligibleCount":2,"decision":{"canInspect":__CAN_INSPECT__,"canRelease":false,"canCancel":true,"canReviewCancellation":false,"canDisposition":false},"nextAction":"Record an independent inspection"}"#;

fn hold_with(can_inspect: bool) -> String {
    HOLD.replace(
        "__CAN_INSPECT__",
        if can_inspect { "true" } else { "false" },
    )
}

fn retry_workspace_body() -> String {
    format!(
        r#"{{"data":{{"holds":[{}],"stock":[],"lots":[],"products":[],"specifications":[],"specMetrics":[],"canHold":false,"canManageSpecs":false}}}}"#,
        hold_with(true)
    )
}

fn retry_detail_body(can_inspect: bool) -> String {
    format!(
        r#"{{"data":{{"hold":{},"inspections":[],"measurements":[],"specMetrics":[],"cancellations":[],"dispositions":[],"alerts":[]}}}}"#,
        hold_with(can_inspect)
    )
}

fn alien_detail_body() -> String {
    format!(
        r#"{{"data":{{"hold":{},"inspections":[{{"id":"insp-9","holdId":"hold-2","reviewedVersion":2,"result":"fail","evidence":"Previous check failed","inspectedBy":"user-2","createdAt":90,"specId":"spec-1","specVersion":2}}],"measurements":[],"specMetrics":[],"cancellations":[],"dispositions":[],"alerts":[]}}}}"#,
        hold_with(true)
    )
}

fn detail_version(body: &str, version: u64) -> String {
    body.replace("\"version\":3", &format!("\"version\":{version}"))
}

fn live_text(tree: &Tree) -> String {
    tree.text_of(0)
}

fn inspecting(rec: &Rec) -> (VirtualDom, Tree, Vec<String>) {
    let mut dom = VirtualDom::new_with_props(
        retry_root,
        RetryProps {
            rec: rec.clone(),
        },
    );
    let mut tree = Tree::new();
    let mut texts = Vec::new();
    let mutations = dom.rebuild_to_vec();
    collect_texts(&mut texts, &mutations);
    tree.apply(mutations);
    pump(&mut dom, &mut tree, &mut texts);
    assert!(tree.has_button("Open hold"), "hold list missing: {texts:?}");
    press(&mut dom, &tree, "Open hold");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(tree.has_button("Pass"), "hold detail missing: {texts:?}");
    fill(
        &mut dom,
        &mut tree,
        &mut texts,
        "Intake temperature recorded",
    );
    press(&mut dom, &tree, "Pass");
    pump(&mut dom, &mut tree, &mut texts);
    (dom, tree, texts)
}

fn assert_readback(rec: &Rec) {
    let calls = rec.calls();
    let posted = calls
        .iter()
        .position(|call| call.0.starts_with("POST"))
        .expect("post missing");
    let readback = calls[posted + 1..]
        .iter()
        .find(|call| call.0 == "GET" && call.1.ends_with("/hold-1"))
        .expect("readback missing");
    assert_eq!(header(readback, "idempotency-key"), None);
}

#[test]
fn quality_inspect_failed_retry_replays_same_key_selection_survives_permission_loss() {
    install();
    let receipt = || TransportResponse {
        status: 200,
        body: r#"{"data":{"id":"hold-1","status":"awaiting_release","result":"pass","version":4}}"#
            .to_owned(),
    };
    let rec = Rec::scripted(
        &retry_workspace_body(),
        vec![
            Err("network down".to_owned()),
            Ok(receipt()),
            Ok(receipt()),
        ],
    );
    rec.set_detail(&retry_detail_body(true));
    let mut dom = VirtualDom::new_with_props(
        retry_root,
        RetryProps {
            rec: rec.clone(),
        },
    );
    let mut tree = Tree::new();
    let mut texts = Vec::new();
    let mutations = dom.rebuild_to_vec();
    collect_texts(&mut texts, &mutations);
    tree.apply(mutations);
    pump(&mut dom, &mut tree, &mut texts);
    assert!(tree.has_button("Open hold"), "hold list missing: {texts:?}");
    press(&mut dom, &tree, "Open hold");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(tree.has_button("Pass"), "hold detail missing: {texts:?}");
    fill(
        &mut dom,
        &mut tree,
        &mut texts,
        "Intake temperature recorded",
    );
    press(&mut dom, &tree, "Pass");
    pump(&mut dom, &mut tree, &mut texts);
    press(&mut dom, &tree, "Record inspection");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        has_text(&texts, "Quality service is unavailable."),
        "failed mutation did not surface retryable error: {texts:?}"
    );
    assert!(
        tree.has_button("Retry inspection"),
        "retry action missing after failed mutation: {texts:?}"
    );
    assert!(
        tree.has_button("All holds"),
        "selection lost after failed mutation: {texts:?}"
    );
    assert_eq!(rec.posts().len(), 1, "first submit count");
    press(&mut dom, &tree, "Retry inspection");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        has_text(&texts, "Inspection recorded"),
        "retry did not record inspection: {texts:?}"
    );
    assert_eq!(rec.posts().len(), 2, "retry submit count");
    press(&mut dom, &tree, "Record inspection");
    pump(&mut dom, &mut tree, &mut texts);
    let posts = rec.posts();
    assert_eq!(posts.len(), 3, "unchanged resubmit count: {posts:?}");
    let key = header(&posts[0], "idempotency-key");
    assert!(key.is_some_and(|key| !key.is_empty()), "missing key: {posts:?}");
    for post in &posts {
        assert_eq!(header(post, "idempotency-key"), key, "duplicate key minted: {posts:?}");
        assert_eq!(post.0, posts[0].0, "duplicate payload differs: {posts:?}");
        assert_eq!(post.1, posts[0].1, "duplicate target differs: {posts:?}");
    }
    rec.set_detail(&retry_detail_body(false));
    press(&mut dom, &tree, "Reload hold");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        !tree.has_button("Record inspection"),
        "inspect panel survived permission loss: {texts:?}"
    );
    assert!(
        tree.has_button("All holds") && !tree.has_button("Open hold"),
        "selection lost across permission loss: {texts:?}"
    );
    rec.set_detail(&retry_detail_body(true));
    press(&mut dom, &tree, "All holds");
    pump(&mut dom, &mut tree, &mut texts);
    press(&mut dom, &tree, "Open hold");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        tree.has_button("Record inspection"),
        "inspect panel did not return after permission restore: {texts:?}"
    );
}

#[test]
fn quality_detail_foreign_inspection_is_denied_until_valid_reload() {
    install();
    let rec = Rec::new(&retry_workspace_body());
    rec.set_detail(&alien_detail_body());
    let mut dom = VirtualDom::new_with_props(
        retry_root,
        RetryProps {
            rec: rec.clone(),
        },
    );
    let mut tree = Tree::new();
    let mut texts = Vec::new();
    let mutations = dom.rebuild_to_vec();
    collect_texts(&mut texts, &mutations);
    tree.apply(mutations);
    pump(&mut dom, &mut tree, &mut texts);
    assert!(tree.has_button("Open hold"), "hold list missing: {texts:?}");
    press(&mut dom, &tree, "Open hold");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        live_text(&tree).contains("invalid quality response"),
        "foreign inspection was not denied: {texts:?}"
    );
    assert!(
        !tree.has_button("Pass") && !tree.has_button("Record inspection"),
        "foreign detail rendered the inspect panel: {texts:?}"
    );
    assert!(
        tree.has_button("All holds"),
        "escape missing after denied detail: {texts:?}"
    );
    rec.set_detail(&retry_detail_body(true));
    press(&mut dom, &tree, "Retry");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        tree.has_button("Pass"),
        "valid detail did not render after reload: {texts:?}"
    );
}

#[test]
fn quality_inspect_stale_conflict_offers_reload_not_retry() {
    install();
    let rec = Rec::scripted(
        &retry_workspace_body(),
        vec![Ok(TransportResponse {
            status: 409,
            body: r#"{"error":{"code":"QUALITY_VERSION_CONFLICT","message":"Hold changed. Reload before recording."}}"#
                .to_owned(),
        })],
    );
    rec.set_detail(&retry_detail_body(true));
    let (mut dom, mut tree, mut texts) = inspecting(&rec);
    press(&mut dom, &tree, "Record inspection");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        live_text(&tree).contains("Hold changed. Reload before recording."),
        "stale conflict was not surfaced: {texts:?}"
    );
    assert!(
        !tree.has_button("Retry inspection"),
        "stale conflict offered blind retry: {texts:?}"
    );
    assert!(
        tree.has_button("Reload hold"),
        "reload missing after stale conflict: {texts:?}"
    );
    assert_eq!(rec.posts().len(), 1, "conflict submit count");
    rec.set_detail(&detail_version(&retry_detail_body(true), 4));
    press(&mut dom, &tree, "Reload hold");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        live_text(&tree).contains("Version 4"),
        "reloaded detail is not current: {texts:?}"
    );
    assert!(
        tree.has_button("Record inspection") && !tree.has_button("Retry inspection"),
        "inspect panel did not recover after reload: {texts:?}"
    );
    assert_eq!(rec.posts().len(), 1, "reload rewrote the inspection");
}

#[test]
fn quality_inspect_bad_ack_readback_other_actor_is_unknown_not_recorded() {
    install();
    let rec = Rec::scripted(
        &retry_workspace_body(),
        vec![Ok(TransportResponse {
            status: 200,
            body: r#"{"data":{"id":"hold-1","status":"awaiting_release","result":"pass","version":99}}"#
                .to_owned(),
        })],
    );
    rec.queue_detail(&retry_detail_body(true));
    rec.queue_detail(&detail_version(&retry_detail_body(true), 5));
    rec.set_detail(&retry_detail_body(true));
    let (mut dom, mut tree, mut texts) = inspecting(&rec);
    press(&mut dom, &tree, "Record inspection");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        live_text(&tree).contains("may have been recorded"),
        "unknown ack was not surfaced: {texts:?}"
    );
    assert!(
        tree.has_button("Retry inspection"),
        "unknown ack lost the replay path: {texts:?}"
    );
    assert!(
        !live_text(&tree).contains("Inspection recorded:"),
        "unknown ack rendered as recorded: {texts:?}"
    );
    assert_eq!(rec.posts().len(), 1, "unknown ack submit count");
    assert_readback(&rec);
}

#[test]
fn quality_inspect_bad_ack_not_landed_readback_stays_retryable() {
    install();
    let bad = || TransportResponse {
        status: 200,
        body: r#"{"data":{"id":"hold-1","status":"awaiting_release","result":"pass","version":99}}"#
            .to_owned(),
    };
    let good = || TransportResponse {
        status: 200,
        body: r#"{"data":{"id":"hold-1","status":"awaiting_release","result":"pass","version":4}}"#
            .to_owned(),
    };
    let rec = Rec::scripted(&retry_workspace_body(), vec![Ok(bad()), Ok(good())]);
    rec.set_detail(&retry_detail_body(true));
    let (mut dom, mut tree, mut texts) = inspecting(&rec);
    press(&mut dom, &tree, "Record inspection");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        live_text(&tree).contains("Quality service is unavailable."),
        "not-landed ack was not surfaced as unavailable: {texts:?}"
    );
    assert!(
        tree.has_button("Retry inspection"),
        "not-landed ack lost the retry path: {texts:?}"
    );
    assert_eq!(rec.posts().len(), 1, "not-landed ack submit count");
    assert_readback(&rec);
    press(&mut dom, &tree, "Retry inspection");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        live_text(&tree).contains("Inspection recorded:"),
        "retry after not-landed ack did not record: {texts:?}"
    );
    let posts = rec.posts();
    assert_eq!(posts.len(), 2, "retry submit count: {posts:?}");
    assert_eq!(
        header(&posts[1], "idempotency-key"),
        header(&posts[0], "idempotency-key"),
        "retry minted a duplicate key: {posts:?}"
    );
}

#[test]
fn quality_cancel_request_posts_once_and_records() {
    install();
    let rec = Rec::scripted(
        &retry_workspace_body(),
        vec![Ok(TransportResponse {
            status: 200,
            body: r#"{"data":{"id":"hold-1","holdId":"hold-1","cancellationId":"quality-cancel-key-1","status":"cancel_pending","version":4}}"#
                .to_owned(),
        })],
    );
    rec.set_detail(&retry_detail_body(false));
    let mut dom = VirtualDom::new_with_props(
        retry_root,
        RetryProps {
            rec: rec.clone(),
        },
    );
    let mut tree = Tree::new();
    let mut texts = Vec::new();
    let mutations = dom.rebuild_to_vec();
    collect_texts(&mut texts, &mutations);
    tree.apply(mutations);
    pump(&mut dom, &mut tree, &mut texts);
    assert!(tree.has_button("Open hold"), "hold list missing: {texts:?}");
    press(&mut dom, &tree, "Open hold");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        tree.has_button("Request cancellation"),
        "cancel panel missing: {texts:?}"
    );
    fill(&mut dom, &mut tree, &mut texts, "Hold created in error");
    press(&mut dom, &tree, "Request cancellation");
    pump(&mut dom, &mut tree, &mut texts);
    assert!(
        live_text(&tree).contains("Cancellation recorded"),
        "cancellation was not recorded: {texts:?}"
    );
    let posts = rec.posts();
    assert_eq!(posts.len(), 1, "cancel submit count: {posts:?}");
    assert!(
        posts[0].1.ends_with("/hold-1/cancel"),
        "cancel target differs: {posts:?}"
    );
    assert!(
        posts[0].0.contains(r#""action":"request""#),
        "cancel action differs: {posts:?}"
    );
    assert!(
        posts[0].0.contains(r#""expectedVersion":3"#),
        "cancel version differs: {posts:?}"
    );
    let key = header(&posts[0], "idempotency-key");
    assert!(key.is_some_and(|key| !key.is_empty()), "missing key: {posts:?}");
}
