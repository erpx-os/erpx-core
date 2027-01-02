use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_client::{Transport, TransportResponse};
use erpx_marketing_product_ui::feature_engagement::{EngagementPort, EngagementReportEntry};
use erpx_marketing_product_ui::{
    EngagementAccess, EngagementJourney, HttpMarketingEngagementPort,
};
use serde_json::{Value, json};

struct Fixture {
    version: Mutex<i64>,
    rows: Mutex<Vec<Value>>,
    posts: Mutex<Vec<(String, Vec<(String, String)>, String)>>,
    gets: Mutex<Vec<String>>,
    deny_post: bool,
}

impl Fixture {
    fn seeded(deny_post: bool) -> Arc<Self> {
        Arc::new(Self {
            version: Mutex::new(1),
            rows: Mutex::new(vec![json!({
                "id": "submission-1",
                "candidate_id": "candidate-1",
                "version": 1,
                "event_type": "form_submit",
                "channel": "web",
                "evidence": "evidence",
                "actor_id": "owner",
                "created_at": 100
            })]),
            posts: Mutex::new(Vec::new()),
            gets: Mutex::new(Vec::new()),
            deny_post,
        })
    }
}

impl Transport for Fixture {
    fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.gets.lock().expect("gets").push(url.to_owned());
        Ok(TransportResponse {
            status: 200,
            body: json!({
                "data": {
                    "candidateId": "candidate-1",
                    "candidateStatus": "pending",
                    "candidateVersion": *self.version.lock().expect("version"),
                    "items": self.rows.lock().expect("rows").clone(),
                    "nextCursorVersion": Value::Null,
                    "roi": {
                        "financePostedRevenueMinor": Value::Null,
                        "linkedCostMinor": 50_000,
                        "currency": "THB"
                    }
                }
            })
            .to_string(),
        })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.posts
            .lock()
            .expect("posts")
            .push((url.to_owned(), headers.to_vec(), body.to_owned()));
        if self.deny_post {
            return Ok(TransportResponse {
                status: 403,
                body: r#"{"error":{"code":"FORBIDDEN","message":"fixture denies this record attempt"}}"#
                    .to_owned(),
            });
        }
        let command: Value = serde_json::from_str(body).expect("command body");
        let expected = command["expectedVersion"].as_i64().expect("expected version");
        let mut version = self.version.lock().expect("version");
        if expected != *version {
            return Ok(TransportResponse {
                status: 409,
                body: r#"{"error":{"code":"MARKETING_CANDIDATE_CHANGED","message":"The lead candidate changed. Reload and retry."}}"#
                    .to_owned(),
            });
        }
        *version += 1;
        let key = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            .map(|(_, value)| value.clone())
            .expect("idempotency key");
        self.rows.lock().expect("rows").insert(
            0,
            json!({
                "id": format!("marketing-engagement-{key}"),
                "candidate_id": "candidate-1",
                "version": *version,
                "event_type": command["eventType"].clone(),
                "channel": command["channel"].clone(),
                "evidence": command["reason"].clone(),
                "actor_id": "owner",
                "created_at": 1_800_000_000_000_i64
            }),
        );
        Ok(TransportResponse {
            status: 200,
            body: json!({
                "data": {
                    "id": "candidate-1",
                    "status": "pending",
                    "version": *version,
                    "crmLeadId": Value::Null,
                    "code": Value::Null,
                    "name": Value::Null
                }
            })
            .to_string(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        unreachable!()
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: EngagementPort,
}

#[derive(Clone)]
struct SharedTransport(Arc<Fixture>);

impl Transport for SharedTransport {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        <Fixture as Transport>::get(&self.0, url, headers)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        <Fixture as Transport>::post(&self.0, url, headers, body)
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        <Fixture as Transport>::patch(&self.0, url, headers, body)
    }
}

fn root(props: RootProps) -> Element {
    rsx! {
        EngagementReportEntry {
            port: props.port,
            access: EngagementAccess {
                company_id: "co-1".to_owned(),
                can_read: true,
                can_write: true,
            },
            holding_slug: "acme".to_owned(),
            candidate_id: "candidate-1".to_owned(),
            candidate_version: 1,
            candidate_status: "pending".to_owned(),
            revoked: false,
            journey: EngagementJourney::MarketingPanel,
            campaign_cost_port: None,
            campaign_id: None,
        }
    }
}

fn mounted(fixture: Arc<Fixture>) -> (VirtualDom, Tree) {
    let http = HttpMarketingEngagementPort::new(
        "http://127.0.0.1:3197",
        "acme",
        vec![("x-fixture".to_owned(), "mkfixture0020".to_owned())],
        SharedTransport(fixture),
    );
    let port: Arc<dyn erpx_marketing_product_ui::MarketingEngagementPort> = Arc::new(http);
    let mut dom = VirtualDom::new_with_props(root, RootProps {
        port: EngagementPort(port),
    });
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    (dom, tree)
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
        let mut s = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            s.push_str(&self.text_of(kid));
        }
        s
    }

    fn live_nodes(&self) -> Vec<usize> {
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

    fn button_id(&self, needle: &str) -> ElementId {
        let node = self
            .live_nodes()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle))
            .expect("button");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("button id")
    }

    fn field_id_by_class(&self, tag: &str, occurrence: usize) -> ElementId {
        let node = self
            .live_nodes()
            .into_iter()
            .filter(|idx| {
                self.els[*idx].tag == tag
                    && self.els[*idx]
                        .attrs
                        .iter()
                        .any(|(key, value)| key == "class" && value == "marketing-input")
            })
            .nth(occurrence)
            .expect("marketing-input field");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("field id")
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

struct Text {
    value: String,
}

impl dioxus::html::HasFileData for Text {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for Text {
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
        let data = e.downcast::<Text>().expect("input events carry text");
        dioxus::html::FormData::new(Text {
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

fn pump(dom: &mut VirtualDom, tree: &mut Tree) {
    for _ in 0..96 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        tree.apply(mutations);
        if done {
            break;
        }
    }
}

fn input_field(dom: &mut VirtualDom, tree: &Tree, tag: &str, occurrence: usize, value: &str) {
    install();
    let id = tree.field_id_by_class(tag, occurrence);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Text {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
}

fn click_button(dom: &mut VirtualDom, tree: &Tree, needle: &str) {
    install();
    let id = tree.button_id(needle);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
}

fn fill_and_submit(dom: &mut VirtualDom, tree: &mut Tree, evidence: &str) {
    input_field(dom, tree, "input", 0, "fixture_call");
    pump(dom, tree);
    input_field(dom, tree, "input", 1, "phone");
    pump(dom, tree);
    input_field(dom, tree, "textarea", 0, evidence);
    pump(dom, tree);
    click_button(dom, tree, "Record engagement");
    pump(dom, tree);
}

#[test]
fn mounted_panel_saves_reloads_and_shows_new_row() {
    let fixture = Fixture::seeded(false);
    let (mut dom, mut tree) = mounted(fixture.clone());
    let shown = tree.text_of(0);
    assert!(shown.contains("Engagement activity"), "{shown}");
    assert!(shown.contains("form_submit"), "{shown}");
    assert!(shown.contains("Candidate status pending"), "{shown}");
    assert!(
        shown.contains("Finance-posted revenue: not reported yet (absent, not zero)"),
        "{shown}"
    );
    assert!(
        shown.contains("Explicitly linked cost: 50000 minor units THB"),
        "{shown}"
    );
    assert!(shown.contains("ROI: not calculable yet"), "{shown}");
    fill_and_submit(
        &mut dom,
        &mut tree,
        "Fixture spoke with the lead candidate",
    );
    let shown = tree.text_of(0);
    assert!(
        shown.contains("Fixture spoke with the lead candidate"),
        "{shown}"
    );
    assert!(shown.contains("fixture_call"), "{shown}");
    assert!(shown.contains("revision 2"), "{shown}");
    assert_eq!(*fixture.version.lock().expect("version"), 2);
    let posts = fixture.posts.lock().expect("posts");
    assert_eq!(posts.len(), 1, "{posts:?}");
    let (url, headers, body) = &posts[0];
    assert_eq!(
        url,
        "http://127.0.0.1:3197/api/v1/holdings/acme/marketing/leads/candidate-1/engagements"
    );
    assert!(
        headers
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("idempotency-key")
                && !value.is_empty()),
        "{headers:?}"
    );
    assert_eq!(
        serde_json::from_str::<Value>(body).expect("sent body"),
        json!({
            "expectedVersion": 1,
            "eventType": "fixture_call",
            "channel": "phone",
            "reason": "Fixture spoke with the lead candidate"
        })
    );
    drop(posts);
    let gets = fixture.gets.lock().expect("gets");
    assert!(
        gets.iter()
            .filter(|url| url.contains("engagement-timeline"))
            .count()
            >= 2,
        "{gets:?}"
    );
}

#[test]
fn mounted_panel_denied_save_keeps_entries_and_writes_nothing() {
    let fixture = Fixture::seeded(true);
    let (mut dom, mut tree) = mounted(fixture.clone());
    assert!(tree.text_of(0).contains("form_submit"), "{}", tree.text_of(0));
    fill_and_submit(
        &mut dom,
        &mut tree,
        "Fixture denied evidence attempt",
    );
    let shown = tree.text_of(0);
    assert!(
        shown.contains("denied: fixture denies this record attempt"),
        "{shown}"
    );
    assert!(!shown.contains("revision 2"), "{shown}");
    assert_eq!(*fixture.version.lock().expect("version"), 1);
    assert_eq!(fixture.rows.lock().expect("rows").len(), 1);
    assert_eq!(fixture.posts.lock().expect("posts").len(), 1);
}
