use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::html::geometry::{ClientPoint, ElementPoint, PagePoint, ScreenPoint};
use dioxus::html::input_data::{MouseButton, MouseButtonSet};
use dioxus::html::{
    AnimationData, BeforeInputData, CancelData, ClipboardData, CompositionData, DragData, FileData,
    FocusData, FormData, FormValue, HasFileData, HasFormData, HasMouseData, HtmlEventConverter,
    ImageData, InteractionElementOffset, InteractionLocation, KeyboardData, MediaData,
    Modifiers, ModifiersInteraction, MountedData, MouseData, PlatformEventData, PointerData,
    PointerInteraction, ResizeData, ScrollData, SelectionData, ToggleData, TouchData,
    TransitionData, VisibleData, WheelData, set_event_converter,
};
use dioxus::prelude::*;
use erpx_client::{Transport, TransportResponse};
use erpx_forms_product_ui::port::{Config, FormPort, HttpFormPort};
use erpx_forms_product_ui::screens::{
    FormsEntry, PublicForm, PublicFormRoute, PublicFormRouteProps,
};
use serde_json::{Value, json};

#[derive(Clone)]
struct Port(Arc<dyn FormPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct EntryProps {
    host_key: Option<String>,
}

fn entry_root(props: EntryProps) -> Element {
    FormsEntry(props.host_key)
}

#[derive(Clone, PartialEq, Props)]
struct FormProps {
    port: Port,
    config: Config,
}

fn form_root(props: FormProps) -> Element {
    PublicForm(props.port.0, props.config)
}

struct RecInner {
    calls: Mutex<Vec<Call>>,
    replies: Mutex<VecDeque<Result<(u16, String), String>>>,
}

#[derive(Clone)]
struct Call {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

#[derive(Clone)]
struct Rec {
    inner: Arc<RecInner>,
}

#[derive(Clone)]
struct Trans(Rec);

impl PartialEq for Trans {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0.inner, &other.0.inner)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RouteProps {
    rec: Trans,
    host_key: Option<String>,
    slug: String,
    form_id: String,
}

fn route_root(props: RouteProps) -> Element {
    PublicFormRoute(
        props.rec.0,
        PublicFormRouteProps {
            host_key: props.host_key,
            base_url: "https://acme.example.test".to_owned(),
            holding_slug: props.slug,
            form_id: props.form_id,
            origin: Some("https://acme.example.test".to_owned()),
            utm_source: None,
            campaign_id: None,
        },
    )
}

#[derive(Clone)]
struct SwitchProps {
    port: Port,
    config: Config,
    slot: Rc<Mutex<Option<Signal<Config>>>>,
}

impl PartialEq for SwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port && self.config == other.config
    }
}

fn switch_root(props: SwitchProps) -> Element {
    let config = use_signal(|| props.config.clone());
    *props.slot.lock().unwrap() = Some(config);
    PublicForm(props.port.0.clone(), config.read().clone())
}

#[derive(Clone)]
struct PortSwapProps {
    port: Port,
    config: Config,
    slot: Rc<Mutex<Option<Signal<Port>>>>,
}

impl PartialEq for PortSwapProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port && self.config == other.config
    }
}

fn port_swap_root(props: PortSwapProps) -> Element {
    let live = use_signal(|| props.port.clone());
    *props.slot.lock().unwrap() = Some(live);
    let current = live.read().clone();
    PublicForm(current.0, props.config.clone())
}

impl Rec {
    fn new(replies: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            inner: Arc::new(RecInner {
                calls: Mutex::new(Vec::new()),
                replies: Mutex::new(replies.into_iter().collect()),
            }),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.inner.calls.lock().unwrap().clone()
    }

    fn next(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.inner.calls.lock().unwrap().push(Call {
            method: method.to_owned(),
            url: url.to_owned(),
            headers: headers.to_owned(),
            body: body.to_owned(),
        });
        self.inner
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .map(|reply| reply.map(|(status, body)| TransportResponse { status, body }))
            .unwrap_or_else(|| Err("no scripted reply".to_owned()))
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.next("GET", url, headers, "")
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("POST", url, headers, body)
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.next("PATCH", url, headers, body)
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

fn assert_tag(rendered: &Rendered, tag: &str) {
    assert!(
        rendered.tags.iter().any(|found| found == tag),
        "missing tag {tag:?} in {:?}",
        rendered.tags
    );
}

fn assert_no_tag(rendered: &Rendered, tag: &str) {
    assert!(
        !rendered.tags.iter().any(|found| found == tag),
        "unexpected tag {tag:?} in {:?}",
        rendered.tags
    );
}

fn config() -> Config {
    Config::new("https://acme.example.test", "acme", "form-1")
        .with_origin("https://acme.example.test")
}

fn ready_body() -> String {
    json!({"data":{"id":"form-1","name":"Contact","version":2,"preview":{"headline":"Preview hi","summary":"Preview sum"},"presentation":{"ready":true,"blockers":[],"content":{"id":"content-1","version":3,"headline":"Approved hi","summary":"Approved sum"},"media":{"id":"pub-1","altText":"Acme mark","revision":1}},"consentRequired":true}}).to_string()
}

fn other_ready_body() -> String {
    json!({"data":{"id":"form-2","name":"Pickup","version":5,"preview":{"headline":"Pickup preview","summary":"Pickup preview sum"},"presentation":{"ready":true,"blockers":[],"content":{"id":"content-2","version":1,"headline":"Pickup hi","summary":"Pickup sum"},"media":null},"consentRequired":true}}).to_string()
}

fn body(headline: Option<&str>, summary: Option<&str>, approved: bool, with_media: bool) -> String {
    let content = if approved {
        json!({"id":"content-1","version":3,"headline":headline,"summary":summary})
    } else {
        Value::Null
    };
    let media = if with_media {
        json!({"id":"pub-1","altText":"Acme mark","revision":1})
    } else {
        Value::Null
    };
    json!({"data":{"id":"form-1","name":"Contact","version":2,"preview":{"headline":headline,"summary":summary},"presentation":{"ready":true,"blockers":[],"content":content,"media":media},"consentRequired":true}}).to_string()
}

fn err_body(code: &str, message: &str) -> String {
    json!({"error":{"code":code,"message":message}}).to_string()
}

fn form_props(rec: Rec) -> FormProps {
    FormProps {
        port: Port(Arc::new(HttpFormPort::new(rec))),
        config: config(),
    }
}

fn scoped_port(rec: Rec, user: &str) -> Port {
    Port(Arc::new(HttpFormPort::new(rec).with_context_user(user)))
}

fn route_props(rec: Rec, host_key: &str, slug: &str, form_id: &str) -> RouteProps {
    RouteProps {
        rec: Trans(rec),
        host_key: Some(host_key.to_owned()),
        slug: slug.to_owned(),
        form_id: form_id.to_owned(),
    }
}

#[test]
fn entry_guidance_renders_for_the_forms_host() {
    let rendered = render(
        entry_root,
        EntryProps {
            host_key: Some("forms".to_owned()),
        },
    );
    assert_has(&rendered, "Forms");
    assert_has(
        &rendered,
        "Use the published form link supplied by the company.",
    );
    assert_lacks(&rendered, "Not found");
    assert_lacks(&rendered, "This page is not available.");
    assert_no_tag(&rendered, "form");
}

#[test]
fn entry_not_found_renders_for_an_other_host() {
    let rendered = render(
        entry_root,
        EntryProps {
            host_key: Some("portal".to_owned()),
        },
    );
    assert_has(&rendered, "Not found");
    assert_has(&rendered, "This page is not available.");
    assert_lacks(
        &rendered,
        "Use the published form link supplied by the company.",
    );
    assert_no_tag(&rendered, "form");
}

#[test]
fn entry_not_found_renders_without_a_host() {
    let rendered = render(entry_root, EntryProps { host_key: None });
    assert_has(&rendered, "Not found");
    assert_has(&rendered, "This page is not available.");
    assert_lacks(
        &rendered,
        "Use the published form link supplied by the company.",
    );
    assert_no_tag(&rendered, "form");
}

#[test]
fn public_form_shows_loading_before_the_ready_form() {
    let rec = Rec::new(vec![Ok((200, ready_body()))]);
    let rendered = render(form_root, form_props(rec));
    assert_has(&rendered, "Loading form…");
    assert_has(&rendered, "Contact");
    assert_has(&rendered, "Send request");
}

#[test]
fn public_form_renders_approved_content_media_and_fields() {
    let rec = Rec::new(vec![Ok((200, ready_body()))]);
    let rendered = render(form_root, form_props(rec));
    assert_has(&rendered, "Contact");
    assert_has(&rendered, "Approved hi");
    assert_has(&rendered, "Approved sum");
    assert_has(&rendered, "Approved form content");
    assert_has(&rendered, "Acme mark");
    assert_has(
        &rendered,
        "https://acme.example.test/api/public/holdings/acme/media-publications/pub-1/content",
    );
    assert_has(&rendered, "Name");
    assert_has(&rendered, "How can we contact you?");
    assert_has(&rendered, "How can we help?");
    assert_has(&rendered, "I agree to be contacted about this request.");
    assert_has(&rendered, "Send request");
    assert_lacks(&rendered, "Preview hi");
    assert_lacks(&rendered, "Preview sum");
    assert_tag(&rendered, "form");
    assert_tag(&rendered, "input");
    assert_tag(&rendered, "textarea");
    assert_tag(&rendered, "button");
    assert_tag(&rendered, "img");
}

#[test]
fn public_form_preview_fallback_without_media_hides_the_approved_landmark() {
    let rec = Rec::new(vec![Ok((
        200,
        body(Some("Preview hi"), Some("Preview sum"), false, false),
    ))]);
    let rendered = render(form_root, form_props(rec));
    assert_has(&rendered, "Contact");
    assert_has(&rendered, "Preview hi");
    assert_has(&rendered, "Preview sum");
    assert_has(&rendered, "Send request");
    assert_lacks(&rendered, "Approved form content");
    assert_lacks(&rendered, "media-publications");
    assert_no_tag(&rendered, "img");
}

#[test]
fn public_form_preview_with_media_shows_media_without_approved_text() {
    let rec = Rec::new(vec![Ok((
        200,
        body(Some("Preview hi"), Some("Preview sum"), false, true),
    ))]);
    let rendered = render(form_root, form_props(rec));
    assert_has(&rendered, "Preview hi");
    assert_has(&rendered, "Preview sum");
    assert_has(&rendered, "Approved form content");
    assert_has(&rendered, "Acme mark");
    assert_has(&rendered, "media-publications/pub-1/content");
    assert_lacks(&rendered, "Approved hi");
    assert_tag(&rendered, "img");
}

#[test]
fn public_form_without_a_headline_uses_the_contact_intro() {
    let rec = Rec::new(vec![Ok((200, body(None, None, false, false)))]);
    let rendered = render(form_root, form_props(rec));
    assert_has(&rendered, "Contact");
    assert_has(&rendered, "Contact our team.");
    assert_has(&rendered, "Send request");
    assert_lacks(&rendered, "Approved form content");
    assert_no_tag(&rendered, "img");
}

#[test]
fn public_form_retryable_error_shows_try_again_without_fields() {
    let rec = Rec::new(vec![
        Ok((503, err_body("UNAVAILABLE", "Down."))),
        Ok((200, ready_body())),
    ]);
    let mut live = Live::start(rec.clone());
    assert!(live.showing("Down."), "{}", live.tree.text_of(0));
    assert!(live.showing("Try again"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Loading form…"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(
        live.tree
            .live()
            .iter()
            .all(|idx| live.tree.els[*idx].tag != "form"),
        "{}",
        live.tree.text_of(0)
    );
    live.click_button("Try again");
    assert!(live.showing("Contact"), "{}", live.tree.text_of(0));
    assert!(live.showing("Approved hi"), "{}", live.tree.text_of(0));
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Down."), "{}", live.tree.text_of(0));
    assert!(!live.showing("Try again"), "{}", live.tree.text_of(0));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
    assert_eq!(calls[1].method, "GET");
    assert_eq!(calls[1].url, FORM_URL);
}

#[test]
fn public_form_transport_error_shows_unavailable_and_try_again() {
    let rec = Rec::new(vec![Err("connection refused".into())]);
    let live = Live::start(rec.clone());
    assert!(
        live.showing("Form service is unavailable."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Try again"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Loading form…"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(
        live.tree
            .live()
            .iter()
            .all(|idx| live.tree.els[*idx].tag != "form"),
        "{}",
        live.tree.text_of(0)
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
}

#[test]
fn public_form_denied_error_hides_try_again() {
    let rec = Rec::new(vec![Ok((
        403,
        err_body("ORIGIN_FORBIDDEN", "Use the form website."),
    ))]);
    let rendered = render(form_root, form_props(rec));
    assert_has(&rendered, "Use the form website.");
    assert_lacks(&rendered, "Try again");
    assert_lacks(&rendered, "Send request");
    assert_no_tag(&rendered, "form");
}

#[test]
fn public_form_not_found_error_hides_try_again() {
    let rec = Rec::new(vec![Ok((404, err_body("NOT_FOUND", "Not found.")))]);
    let live = Live::start(rec.clone());
    assert!(live.showing("Not found."), "{}", live.tree.text_of(0));
    assert!(!live.showing("Loading form…"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Try again"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Contact"), "{}", live.tree.text_of(0));
    for tag in ["form", "input", "textarea", "button", "img"] {
        assert!(
            live.tree
                .live()
                .iter()
                .all(|idx| live.tree.els[*idx].tag != tag),
            "{tag}"
        );
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
}

#[test]
fn public_form_route_renders_the_form_on_the_forms_host() {
    let rec = Rec::new(vec![Ok((200, ready_body()))]);
    let rendered = render(
        route_root,
        route_props(rec.clone(), "forms", "acme", "form-1"),
    );
    assert_has(&rendered, "Contact");
    assert_has(&rendered, "Approved hi");
    assert_has(&rendered, "Send request");
    assert_lacks(&rendered, "This page is not available.");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(
        calls[0].url,
        "https://acme.example.test/api/public/marketing/acme/form-1"
    );
}

#[test]
fn public_form_route_not_found_on_an_other_host_makes_no_call() {
    let rec = Rec::new(vec![Ok((200, ready_body()))]);
    let rendered = render(
        route_root,
        route_props(rec.clone(), "portal", "acme", "form-1"),
    );
    assert_has(&rendered, "Not found");
    assert_has(&rendered, "This page is not available.");
    assert_lacks(&rendered, "Send request");
    assert_no_tag(&rendered, "form");
    assert!(rec.calls().is_empty());
}

#[test]
fn public_form_route_not_found_for_an_invalid_slug_makes_no_call() {
    let rec = Rec::new(vec![Ok((200, ready_body()))]);
    let rendered = render(
        route_root,
        route_props(rec.clone(), "forms", "Acme", "form-1"),
    );
    assert_has(&rendered, "Not found");
    assert_has(&rendered, "This page is not available.");
    assert_lacks(&rendered, "Send request");
    assert_no_tag(&rendered, "form");
    assert!(rec.calls().is_empty());
}

#[test]
fn public_form_route_not_found_for_an_invalid_form_id_makes_no_call() {
    let rec = Rec::new(vec![Ok((200, ready_body()))]);
    let rendered = render(
        route_root,
        route_props(rec.clone(), "forms", "acme", "bad id"),
    );
    assert_has(&rendered, "Not found");
    assert_has(&rendered, "This page is not available.");
    assert_lacks(&rendered, "Send request");
    assert_no_tag(&rendered, "form");
    assert!(rec.calls().is_empty());
}

#[test]
fn denied_role_load_hides_sensitive_content_and_protected_controls() {
    let rec = Rec::new(vec![Ok((401, err_body("UNAUTHENTICATED", "Sign in required.")))]);
    let rendered = render(form_root, form_props(rec.clone()));
    assert_has(&rendered, "Sign in required.");
    assert_lacks(&rendered, "Contact");
    assert_lacks(&rendered, "Approved hi");
    assert_lacks(&rendered, "Approved sum");
    assert_lacks(&rendered, "Preview hi");
    assert_lacks(&rendered, "Preview sum");
    assert_lacks(&rendered, "Acme mark");
    assert_lacks(&rendered, "media-publications");
    assert_lacks(&rendered, "How can we contact you?");
    assert_lacks(&rendered, "How can we help?");
    assert_lacks(&rendered, "I agree to be contacted about this request.");
    assert_lacks(&rendered, "Send request");
    assert_lacks(&rendered, "Try again");
    assert_no_tag(&rendered, "form");
    assert_no_tag(&rendered, "input");
    assert_no_tag(&rendered, "textarea");
    assert_no_tag(&rendered, "button");
    assert_no_tag(&rendered, "img");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(
        calls[0].url,
        "https://acme.example.test/api/public/marketing/acme/form-1"
    );
}

#[test]
fn wrong_window_route_hides_sensitive_content_until_authorized_host_renders_controls() {
    let rec = Rec::new(vec![Ok((200, ready_body()))]);
    let rendered = render(
        route_root,
        RouteProps {
            rec: Trans(rec.clone()),
            host_key: None,
            slug: "acme".to_owned(),
            form_id: "form-1".to_owned(),
        },
    );
    assert_has(&rendered, "Not found");
    assert_has(&rendered, "This page is not available.");
    assert_lacks(&rendered, "Contact");
    assert_lacks(&rendered, "Approved hi");
    assert_lacks(&rendered, "Approved sum");
    assert_lacks(&rendered, "Preview hi");
    assert_lacks(&rendered, "Preview sum");
    assert_lacks(&rendered, "Approved form content");
    assert_lacks(&rendered, "Acme mark");
    assert_lacks(&rendered, "media-publications");
    assert_lacks(&rendered, "How can we contact you?");
    assert_lacks(&rendered, "How can we help?");
    assert_lacks(&rendered, "I agree to be contacted about this request.");
    assert_lacks(&rendered, "Send request");
    assert_no_tag(&rendered, "form");
    assert_no_tag(&rendered, "input");
    assert_no_tag(&rendered, "textarea");
    assert_no_tag(&rendered, "button");
    assert_no_tag(&rendered, "img");
    assert!(rec.calls().is_empty());
    let rec = Rec::new(vec![Ok((200, ready_body()))]);
    let rendered = render(
        route_root,
        route_props(rec.clone(), "forms", "acme", "form-1"),
    );
    assert_has(&rendered, "Approved hi");
    assert_has(
        &rendered,
        "https://acme.example.test/api/public/holdings/acme/media-publications/pub-1/content",
    );
    assert_has(&rendered, "Send request");
    assert_tag(&rendered, "form");
    assert_tag(&rendered, "input");
    assert_tag(&rendered, "textarea");
    assert_tag(&rendered, "button");
    assert_tag(&rendered, "img");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

impl El {
    fn blank(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            text: String::new(),
            attrs: Vec::new(),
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
        let mut out = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            out.push_str(&self.text_of(kid));
        }
        out
    }

    fn attr(&self, idx: usize, name: &str) -> Option<&str> {
        self.els[idx]
            .attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn id_of(&self, idx: usize) -> Option<ElementId> {
        self.by_id
            .iter()
            .find(|(_, node)| **node == idx)
            .map(|(raw, _)| ElementId::from_raw(*raw))
    }

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut out = Vec::new();
        walk(self, 0, &mut out);
        out
    }

    fn field(&self, id: &str) -> usize {
        self.live()
            .into_iter()
            .find(|idx| self.attr(*idx, "id") == Some(id))
            .expect("field not found")
    }

    fn button(&self, needle: &str) -> usize {
        self.live()
            .into_iter()
            .find(|idx| {
                self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle)
            })
            .expect("button not found")
    }

    fn form(&self) -> usize {
        self.live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "form")
            .expect("form not found")
    }
}

struct ClickData;

impl InteractionLocation for ClickData {
    fn client_coordinates(&self) -> ClientPoint {
        ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> ScreenPoint {
        ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> PagePoint {
        PagePoint::new(0.0, 0.0)
    }
}

impl InteractionElementOffset for ClickData {
    fn element_coordinates(&self) -> ElementPoint {
        ElementPoint::new(0.0, 0.0)
    }
}

impl ModifiersInteraction for ClickData {
    fn modifiers(&self) -> Modifiers {
        Modifiers::empty()
    }
}

impl PointerInteraction for ClickData {
    fn trigger_button(&self) -> Option<MouseButton> {
        Some(MouseButton::Primary)
    }

    fn held_buttons(&self) -> MouseButtonSet {
        MouseButtonSet::new()
    }
}

impl HasMouseData for ClickData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Text {
    value: String,
}

impl HasFileData for Text {
    fn files(&self) -> Vec<FileData> {
        Vec::new()
    }
}

impl HasFormData for Text {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, FormValue)> {
        vec![("value".to_owned(), FormValue::Text(self.value.clone()))]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _event: &PlatformEventData) -> AnimationData {
        panic!("unsupported test event conversion")
    }

    fn convert_before_input_data(&self, _event: &PlatformEventData) -> BeforeInputData {
        panic!("unsupported test event conversion")
    }

    fn convert_cancel_data(&self, _event: &PlatformEventData) -> CancelData {
        panic!("unsupported test event conversion")
    }

    fn convert_clipboard_data(&self, _event: &PlatformEventData) -> ClipboardData {
        panic!("unsupported test event conversion")
    }

    fn convert_composition_data(&self, _event: &PlatformEventData) -> CompositionData {
        panic!("unsupported test event conversion")
    }

    fn convert_drag_data(&self, _event: &PlatformEventData) -> DragData {
        panic!("unsupported test event conversion")
    }

    fn convert_focus_data(&self, _event: &PlatformEventData) -> FocusData {
        panic!("unsupported test event conversion")
    }

    fn convert_form_data(&self, event: &PlatformEventData) -> FormData {
        let data = event.downcast::<Text>().expect("test text events carry text");
        FormData::new(Text {
            value: data.value.clone(),
        })
    }

    fn convert_image_data(&self, _event: &PlatformEventData) -> ImageData {
        panic!("unsupported test event conversion")
    }

    fn convert_keyboard_data(&self, _event: &PlatformEventData) -> KeyboardData {
        panic!("unsupported test event conversion")
    }

    fn convert_media_data(&self, _event: &PlatformEventData) -> MediaData {
        panic!("unsupported test event conversion")
    }

    fn convert_mounted_data(&self, _event: &PlatformEventData) -> MountedData {
        panic!("unsupported test event conversion")
    }

    fn convert_mouse_data(&self, event: &PlatformEventData) -> MouseData {
        event
            .downcast::<MouseData>()
            .expect("test clicks carry mouse data");
        MouseData::new(ClickData)
    }

    fn convert_pointer_data(&self, _event: &PlatformEventData) -> PointerData {
        panic!("unsupported test event conversion")
    }

    fn convert_resize_data(&self, _event: &PlatformEventData) -> ResizeData {
        panic!("unsupported test event conversion")
    }

    fn convert_scroll_data(&self, _event: &PlatformEventData) -> ScrollData {
        panic!("unsupported test event conversion")
    }

    fn convert_selection_data(&self, _event: &PlatformEventData) -> SelectionData {
        panic!("unsupported test event conversion")
    }

    fn convert_toggle_data(&self, _event: &PlatformEventData) -> ToggleData {
        panic!("unsupported test event conversion")
    }

    fn convert_touch_data(&self, _event: &PlatformEventData) -> TouchData {
        panic!("unsupported test event conversion")
    }

    fn convert_transition_data(&self, _event: &PlatformEventData) -> TransitionData {
        panic!("unsupported test event conversion")
    }

    fn convert_visible_data(&self, _event: &PlatformEventData) -> VisibleData {
        panic!("unsupported test event conversion")
    }

    fn convert_wheel_data(&self, _event: &PlatformEventData) -> WheelData {
        panic!("unsupported test event conversion")
    }
}

fn install_converter() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| set_event_converter(Box::new(Conv)));
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
    slot: Option<Rc<Mutex<Option<Signal<Config>>>>>,
    port_slot: Option<Rc<Mutex<Option<Signal<Port>>>>>,
    seen: Vec<String>,
}

impl Live {
    fn start(rec: Rec) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(form_root, form_props(rec)),
            tree: Tree::new(),
            slot: None,
            port_slot: None,
            seen: Vec::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        let mut scratch = Rendered::default();
        collect(&mut scratch, &mutations);
        live.seen.extend(scratch.texts);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switch(rec: Rec, config: Config) -> Self {
        install_converter();
        let slot: Rc<Mutex<Option<Signal<Config>>>> = Rc::new(Mutex::new(None));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                switch_root,
                SwitchProps {
                    port: Port(Arc::new(HttpFormPort::new(rec))),
                    config,
                    slot: slot.clone(),
                },
            ),
            tree: Tree::new(),
            slot: Some(slot),
            port_slot: None,
            seen: Vec::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        let mut scratch = Rendered::default();
        collect(&mut scratch, &mutations);
        live.seen.extend(scratch.texts);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_port_swap(port: Port, config: Config) -> Self {
        install_converter();
        let slot: Rc<Mutex<Option<Signal<Port>>>> = Rc::new(Mutex::new(None));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                port_swap_root,
                PortSwapProps {
                    port,
                    config,
                    slot: slot.clone(),
                },
            ),
            tree: Tree::new(),
            slot: None,
            port_slot: Some(slot),
            seen: Vec::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        let mut scratch = Rendered::default();
        collect(&mut scratch, &mutations);
        live.seen.extend(scratch.texts);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn swap_port_to(&mut self, port: Port) {
        let mut signal = self
            .port_slot
            .as_ref()
            .expect("port slot")
            .lock()
            .unwrap()
            .expect("port signal");
        signal.set(port);
        self.settle();
    }

    fn switch_to(&mut self, config: Config) {
        let mut signal = self
            .slot
            .as_ref()
            .expect("switch slot")
            .lock()
            .unwrap()
            .expect("switch signal");
        signal.set(config);
        self.settle();
    }

    fn settle(&mut self) {
        let mut empty = 0;
        for _ in 0..128 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            let mut scratch = Rendered::default();
            collect(&mut scratch, &mutations);
            self.seen.extend(scratch.texts);
            self.tree.apply(mutations);
            if done {
                empty += 1;
                if empty >= 3 {
                    break;
                }
            } else {
                empty = 0;
            }
        }
    }

    fn send(&mut self, name: &str, data: Box<dyn Any>, idx: usize) {
        let id = self.tree.id_of(idx).expect("element id");
        let event = Event::new(
            Rc::new(PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
        self.settle();
    }

    fn type_in(&mut self, field: &str, value: &str) {
        let idx = self.tree.field(field);
        self.send(
            "input",
            Box::new(Text {
                value: value.to_owned(),
            }),
            idx,
        );
    }

    fn click_field(&mut self, field: &str) {
        let idx = self.tree.field(field);
        self.send("click", Box::new(MouseData::new(ClickData)), idx);
    }

    fn click_button(&mut self, needle: &str) {
        let idx = self.tree.button(needle);
        self.send("click", Box::new(MouseData::new(ClickData)), idx);
    }

    fn submit(&mut self) {
        let idx = self.tree.form();
        self.send(
            "submit",
            Box::new(Text {
                value: String::new(),
            }),
            idx,
        );
    }

    fn queue_submit(&mut self) {
        let idx = self.tree.form();
        let id = self.tree.id_of(idx).expect("element id");
        let data: Box<dyn Any> = Box::new(Text {
            value: String::new(),
        });
        let event = Event::new(
            Rc::new(PlatformEventData::new(data)) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "submit", event, id);
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn attr(&self, field: &str, name: &str) -> Option<String> {
        let idx = self.tree.field(field);
        self.tree.attr(idx, name).map(ToOwned::to_owned)
    }
}

fn receipt_body(id: &str) -> String {
    json!({"data":{"id":id,"status":"pending"}}).to_string()
}

fn header_of(call: &Call, name: &str) -> Option<String> {
    call.headers
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

fn fill(live: &mut Live) {
    live.type_in("frm-name", "Ada Lovelace");
    live.type_in("frm-detail", "ada@example.invalid");
    live.type_in("frm-brief", "Please help with delivery");
}

const FORM_URL: &str = "https://acme.example.test/api/public/marketing/acme/form-1";

#[test]
fn exit_next_authorized_submit_thanks_and_send_another_starts_fresh() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((201, receipt_body("lead-1"))),
        Ok((200, ready_body())),
        Ok((201, receipt_body("lead-2"))),
    ]);
    let mut live = Live::start(rec.clone());
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    fill(&mut live);
    live.click_field("frm-consent");
    live.submit();
    assert!(live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Your message is awaiting review."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("lead-1"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Send another request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Send request"), "{}", live.tree.text_of(0));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
    assert_eq!(calls[1].method, "POST");
    assert_eq!(calls[1].url, FORM_URL);
    assert!(calls[1].body.contains("\"contactName\":\"Ada Lovelace\""), "{}", calls[1].body);
    assert!(calls[1].body.contains("\"consentAccepted\":true"), "{}", calls[1].body);
    assert!(calls[1].body.contains("\"formVersion\":2"), "{}", calls[1].body);
    let first_key = header_of(&calls[1], "idempotency-key").expect("idempotency key");
    live.click_button("Send another request");
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(!live.showing("lead-1"), "{}", live.tree.text_of(0));
    assert_eq!(live.attr("frm-name", "value").as_deref(), Some(""));
    assert_eq!(live.attr("frm-detail", "value").as_deref(), Some(""));
    assert_eq!(live.attr("frm-brief", "value").as_deref(), Some(""));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].method, "GET");
    assert_eq!(calls[2].url, FORM_URL);
    fill(&mut live);
    live.type_in("frm-brief", "Weekend room inquiry");
    live.click_field("frm-consent");
    live.submit();
    assert!(live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(live.showing("lead-2"), "{}", live.tree.text_of(0));
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[3].method, "POST");
    assert_eq!(calls[3].url, FORM_URL);
    assert!(calls[3].body.contains("\"brief\":\"Weekend room inquiry\""), "{}", calls[3].body);
    let second_key = header_of(&calls[3], "idempotency-key").expect("idempotency key");
    assert_ne!(second_key, first_key);
}

#[test]
fn exit_next_denied_submit_keeps_details_without_exit() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((403, err_body("ORIGIN_FORBIDDEN", "Use the form website."))),
        Ok((201, receipt_body("lead-1"))),
    ]);
    let mut live = Live::start(rec.clone());
    fill(&mut live);
    live.click_field("frm-consent");
    live.submit();
    assert!(live.showing("Use the form website."), "{}", live.tree.text_of(0));
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Send another request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    assert_eq!(live.attr("frm-name", "value").as_deref(), Some("Ada Lovelace"));
    assert_eq!(
        live.attr("frm-brief", "value").as_deref(),
        Some("Please help with delivery")
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    let denied_key = header_of(&calls[1], "idempotency-key").expect("idempotency key");
    live.type_in("frm-brief", "Please help with pickup");
    live.submit();
    assert!(live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(live.showing("lead-1"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Send another request"),
        "{}",
        live.tree.text_of(0)
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].method, "POST");
    assert!(calls[2].body.contains("\"brief\":\"Please help with pickup\""), "{}", calls[2].body);
    let retry_key = header_of(&calls[2], "idempotency-key").expect("idempotency key");
    assert_ne!(retry_key, denied_key);
}

#[test]
fn exit_next_stale_retry_keeps_newer_details_without_exit() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((503, err_body("UNAVAILABLE", "Down."))),
        Ok((201, receipt_body("lead-1"))),
    ]);
    let mut live = Live::start(rec.clone());
    fill(&mut live);
    live.click_field("frm-consent");
    live.submit();
    assert!(
        live.showing("The result is uncertain. Retry sends the exact submitted request."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Retry submitted request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    live.type_in("frm-brief", "A different brief");
    live.submit();
    assert!(
        live.showing("Retry the submitted request first. Your newer details are still here."),
        "{}",
        live.tree.text_of(0)
    );
    assert_eq!(rec.calls().len(), 2);
    live.click_button("Retry submitted request");
    assert!(
        live.showing("Your submitted request is awaiting review. Your newer details are still here."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Send another request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    assert_eq!(live.attr("frm-brief", "value").as_deref(), Some("A different brief"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].method, "POST");
    assert_eq!(calls[2].url, FORM_URL);
    assert_eq!(calls[2].body, calls[1].body);
    assert!(calls[2].body.contains("\"brief\":\"Please help with delivery\""), "{}", calls[2].body);
    assert_eq!(
        header_of(&calls[2], "idempotency-key"),
        header_of(&calls[1], "idempotency-key")
    );
}

#[test]
fn exit_next_queued_double_submit_while_pending_sends_once() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((201, receipt_body("lead-1"))),
    ]);
    let mut live = Live::start(rec.clone());
    fill(&mut live);
    live.click_field("frm-consent");
    live.queue_submit();
    live.queue_submit();
    live.settle();
    assert!(live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(live.showing("lead-1"), "{}", live.tree.text_of(0));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
    assert_eq!(calls[1].method, "POST");
    assert_eq!(calls[1].url, FORM_URL);
    assert!(calls[1].body.contains("\"contactName\":\"Ada Lovelace\""), "{}", calls[1].body);
    assert!(header_of(&calls[1], "idempotency-key").is_some());
}

#[test]
fn exit_next_repeated_submit_in_uncertain_replays_same_key_without_minting() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((503, err_body("UNAVAILABLE", "Down."))),
        Ok((503, err_body("UNAVAILABLE", "Down."))),
        Ok((201, receipt_body("lead-1"))),
    ]);
    let mut live = Live::start(rec.clone());
    fill(&mut live);
    live.click_field("frm-consent");
    live.submit();
    assert!(
        live.showing("The result is uncertain. Retry sends the exact submitted request."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert_eq!(rec.calls().len(), 2);
    live.submit();
    assert!(
        live.showing("The result is uncertain. Retry sends the exact submitted request."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Retry submitted request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert_eq!(rec.calls().len(), 3);
    live.click_button("Retry submitted request");
    assert!(live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(live.showing("lead-1"), "{}", live.tree.text_of(0));
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    for call in &calls[1..] {
        assert_eq!(call.method, "POST");
        assert_eq!(call.url, FORM_URL);
        assert_eq!(call.body, calls[1].body);
        assert_eq!(
            header_of(call, "idempotency-key"),
            header_of(&calls[1], "idempotency-key")
        );
    }
}

#[test]
fn exit_next_stale_details_after_recorded_mint_for_newer_request() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((503, err_body("UNAVAILABLE", "Down."))),
        Ok((201, receipt_body("lead-1"))),
        Ok((201, receipt_body("lead-2"))),
    ]);
    let mut live = Live::start(rec.clone());
    fill(&mut live);
    live.click_field("frm-consent");
    live.submit();
    assert!(
        live.showing("Retry submitted request"),
        "{}",
        live.tree.text_of(0)
    );
    live.type_in("frm-brief", "A different brief");
    live.click_button("Retry submitted request");
    assert!(
        live.showing("Your submitted request is awaiting review. Your newer details are still here."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    assert_eq!(live.attr("frm-brief", "value").as_deref(), Some("A different brief"));
    live.submit();
    assert!(live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(live.showing("lead-2"), "{}", live.tree.text_of(0));
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[2].body, calls[1].body);
    assert_eq!(
        header_of(&calls[2], "idempotency-key"),
        header_of(&calls[1], "idempotency-key")
    );
    assert_eq!(calls[3].method, "POST");
    assert_eq!(calls[3].url, FORM_URL);
    assert!(calls[3].body.contains("\"brief\":\"A different brief\""), "{}", calls[3].body);
    assert_ne!(
        header_of(&calls[3], "idempotency-key"),
        header_of(&calls[1], "idempotency-key")
    );
}

#[test]
fn exit_next_switch_denied_clears_sensitive_details() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((200, other_ready_body())),
        Ok((403, err_body("ORIGIN_FORBIDDEN", "Use the form website."))),
    ]);
    let mut live = Live::start_switch(rec.clone(), config());
    assert!(live.showing("Approved hi"), "{}", live.tree.text_of(0));
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    fill(&mut live);
    live.click_field("frm-consent");
    assert_eq!(
        live.attr("frm-brief", "value").as_deref(),
        Some("Please help with delivery")
    );
    live.switch_to(
        Config::new("https://acme.example.test", "acme", "form-2")
            .with_origin("https://acme.example.test"),
    );
    assert!(live.showing("Pickup"), "{}", live.tree.text_of(0));
    assert!(live.showing("Pickup hi"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Approved hi"), "{}", live.tree.text_of(0));
    assert_eq!(live.attr("frm-name", "value").as_deref(), Some(""));
    assert_eq!(live.attr("frm-detail", "value").as_deref(), Some(""));
    assert_eq!(live.attr("frm-brief", "value").as_deref(), Some(""));
    assert_ne!(
        live.attr("frm-consent", "checked").as_deref(),
        Some("true")
    );
    live.type_in("frm-brief", "Pickup vans on Friday");
    assert_eq!(
        live.attr("frm-brief", "value").as_deref(),
        Some("Pickup vans on Friday")
    );
    let seen_at = live.seen.len();
    live.switch_to(
        Config::new("https://acme.example.test", "acme", "form-3")
            .with_origin("https://acme.example.test"),
    );
    assert!(
        !live.seen[seen_at..]
            .iter()
            .any(|text| text.contains("Pickup hi")),
        "{:?}",
        &live.seen[seen_at..]
    );
    assert!(
        !live.seen[seen_at..]
            .iter()
            .any(|text| text.contains("Pickup vans on Friday")),
        "{:?}",
        &live.seen[seen_at..]
    );
    assert!(
        live.showing("Use the form website."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Try again"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Pickup hi"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Approved hi"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Pickup vans on Friday"),
        "{}",
        live.tree.text_of(0)
    );
    let tags: Vec<String> = live
        .tree
        .live()
        .iter()
        .map(|idx| live.tree.els[*idx].tag.clone())
        .collect();
    for tag in ["form", "input", "textarea", "button", "img"] {
        assert!(!tags.iter().any(|found| found == tag), "{tags:?}");
    }
    assert!(
        live.tree
            .live()
            .iter()
            .all(|idx| live.tree.attr(*idx, "id") != Some("frm-brief")),
        "{}",
        live.tree.text_of(0)
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
    assert_eq!(calls[1].method, "GET");
    assert_eq!(
        calls[1].url,
        "https://acme.example.test/api/public/marketing/acme/form-2"
    );
    assert_eq!(calls[2].method, "GET");
    assert_eq!(
        calls[2].url,
        "https://acme.example.test/api/public/marketing/acme/form-3"
    );
}

#[test]
fn exit_next_switch_unavailable_then_retry_recovers_clean_form2() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((503, err_body("UNAVAILABLE", "Down."))),
        Ok((200, other_ready_body())),
        Ok((201, receipt_body("lead-2"))),
    ]);
    let mut live = Live::start_switch(rec.clone(), config());
    assert!(live.showing("Approved hi"), "{}", live.tree.text_of(0));
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    fill(&mut live);
    live.click_field("frm-consent");
    assert_eq!(
        live.attr("frm-brief", "value").as_deref(),
        Some("Please help with delivery")
    );
    let seen_at = live.seen.len();
    live.switch_to(
        Config::new("https://acme.example.test", "acme", "form-2")
            .with_origin("https://acme.example.test"),
    );
    for needle in [
        "Approved hi",
        "Approved sum",
        "Ada Lovelace",
        "ada@example.invalid",
        "Please help with delivery",
    ] {
        assert!(
            !live.seen[seen_at..]
                .iter()
                .any(|text| text.contains(needle)),
            "{needle} in {:?}",
            &live.seen[seen_at..]
        );
        assert!(!live.showing(needle), "{}", live.tree.text_of(0));
    }
    assert!(live.showing("Down."), "{}", live.tree.text_of(0));
    assert!(live.showing("Try again"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Loading form…"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Contact"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Send request"), "{}", live.tree.text_of(0));
    let tags: Vec<String> = live
        .tree
        .live()
        .iter()
        .map(|idx| live.tree.els[*idx].tag.clone())
        .collect();
    for tag in ["form", "input", "textarea", "img"] {
        assert!(!tags.iter().any(|found| found == tag), "{tags:?}");
    }
    assert!(
        live.tree
            .live()
            .iter()
            .all(|idx| live.tree.attr(*idx, "id") != Some("frm-brief")),
        "{}",
        live.tree.text_of(0)
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
    assert_eq!(calls[1].method, "GET");
    assert_eq!(
        calls[1].url,
        "https://acme.example.test/api/public/marketing/acme/form-2"
    );
    live.click_button("Try again");
    assert!(live.showing("Pickup"), "{}", live.tree.text_of(0));
    assert!(live.showing("Pickup hi"), "{}", live.tree.text_of(0));
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Down."), "{}", live.tree.text_of(0));
    assert!(!live.showing("Try again"), "{}", live.tree.text_of(0));
    assert_eq!(live.attr("frm-name", "value").as_deref(), Some(""));
    assert_eq!(live.attr("frm-detail", "value").as_deref(), Some(""));
    assert_eq!(live.attr("frm-brief", "value").as_deref(), Some(""));
    assert_ne!(live.attr("frm-consent", "checked").as_deref(), Some("true"));
    live.type_in("frm-name", "Sam Pickup");
    live.type_in("frm-detail", "sam@pickup.invalid");
    live.type_in("frm-brief", "Pickup vans on Friday");
    live.click_field("frm-consent");
    live.submit();
    assert!(live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(live.showing("lead-2"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Send another request"),
        "{}",
        live.tree.text_of(0)
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[2].method, "GET");
    assert_eq!(
        calls[2].url,
        "https://acme.example.test/api/public/marketing/acme/form-2"
    );
    assert_eq!(calls[3].method, "POST");
    assert_eq!(
        calls[3].url,
        "https://acme.example.test/api/public/marketing/acme/form-2"
    );
    assert!(
        calls[3].body.contains("\"brief\":\"Pickup vans on Friday\""),
        "{}",
        calls[3].body
    );
    assert!(
        calls[3].body.contains("\"formVersion\":5"),
        "{}",
        calls[3].body
    );
    assert!(
        calls[3].body.contains("\"consentAccepted\":true"),
        "{}",
        calls[3].body
    );
    assert!(!calls[3].body.contains("Ada Lovelace"), "{}", calls[3].body);
    assert!(
        !calls[3].body.contains("Please help with delivery"),
        "{}",
        calls[3].body
    );
    assert!(
        calls
            .iter()
            .all(|call| call.method != "POST"
                || call.url != FORM_URL),
        "{:?}",
        calls.iter().map(|call| call.url.as_str()).collect::<Vec<_>>()
    );
}

#[test]
fn port_swap_with_submit_in_flight_never_presents_old_receipt_and_new_submit_uses_new_scope() {
    let rec_old = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((201, receipt_body("lead-old"))),
    ]);
    let rec_new = Rec::new(vec![
        Ok((
            200,
            body(Some("Swapped hi"), Some("Swapped sum"), true, false),
        )),
        Ok((201, receipt_body("lead-new"))),
    ]);
    let mut live = Live::start_port_swap(scoped_port(rec_old.clone(), "user-old"), config());
    assert!(live.showing("Approved hi"), "{}", live.tree.text_of(0));
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    assert_eq!(
        header_of(&rec_old.calls()[0], "x-erpx-context-user").as_deref(),
        Some("user-old")
    );
    fill(&mut live);
    live.click_field("frm-consent");
    live.queue_submit();
    live.swap_port_to(scoped_port(rec_new.clone(), "user-new"));
    assert!(live.showing("Swapped hi"), "{}", live.tree.text_of(0));
    assert!(live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Approved hi"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(
        !live.seen.iter().any(|text| text.contains("lead-old")),
        "{:?}",
        live.seen
    );
    assert_eq!(
        live.attr("frm-name", "value").as_deref(),
        Some("Ada Lovelace")
    );
    assert_eq!(
        header_of(&rec_new.calls()[0], "x-erpx-context-user").as_deref(),
        Some("user-new")
    );
    live.submit();
    assert!(live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(live.showing("lead-new"), "{}", live.tree.text_of(0));
    assert!(
        !live.seen.iter().any(|text| text.contains("lead-old")),
        "{:?}",
        live.seen
    );
    let calls = rec_new.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[1].method, "POST");
    assert_eq!(calls[1].url, FORM_URL);
    assert_eq!(
        header_of(&calls[1], "x-erpx-context-user").as_deref(),
        Some("user-new")
    );
    assert!(
        calls[1].body.contains("\"brief\":\"Please help with delivery\""),
        "{}",
        calls[1].body
    );
}

#[test]
fn exit_next_cross_tenant_public_link_hides_form_and_cannot_submit() {
    let rec = Rec::new(vec![Ok((404, err_body("NOT_FOUND", "Not found.")))]);
    let rendered = render(
        route_root,
        route_props(rec.clone(), "forms", "otherco", "form-1"),
    );
    assert_has(&rendered, "Not found.");
    assert_lacks(&rendered, "Try again");
    assert_lacks(&rendered, "Contact");
    assert_lacks(&rendered, "Approved hi");
    assert_lacks(&rendered, "Approved sum");
    assert_lacks(&rendered, "Preview hi");
    assert_lacks(&rendered, "Preview sum");
    assert_lacks(&rendered, "Approved form content");
    assert_lacks(&rendered, "Acme mark");
    assert_lacks(&rendered, "media-publications");
    assert_lacks(&rendered, "How can we contact you?");
    assert_lacks(&rendered, "How can we help?");
    assert_lacks(&rendered, "I agree to be contacted about this request.");
    assert_lacks(&rendered, "Send request");
    assert_lacks(&rendered, "Thank you");
    assert_no_tag(&rendered, "form");
    assert_no_tag(&rendered, "input");
    assert_no_tag(&rendered, "textarea");
    assert_no_tag(&rendered, "button");
    assert_no_tag(&rendered, "img");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(
        calls[0].url,
        "https://acme.example.test/api/public/marketing/otherco/form-1"
    );
    assert!(
        calls.iter().all(|call| call.method != "POST"),
        "{:?}",
        calls.iter().map(|call| call.method.as_str()).collect::<Vec<_>>()
    );
    assert!(
        calls.iter().all(|call| !call.url.contains("marketing/acme/")),
        "{:?}",
        calls.iter().map(|call| call.url.as_str()).collect::<Vec<_>>()
    );
}

#[test]
fn exit_next_unauthorized_visitor_denied_load_has_no_submit_path() {
    let rec = Rec::new(vec![
        Ok((401, err_body("UNAUTHENTICATED", "Sign in required."))),
        Ok((200, ready_body())),
        Ok((201, receipt_body("lead-1"))),
    ]);
    let live = Live::start(rec.clone());
    assert!(live.showing("Sign in required."), "{}", live.tree.text_of(0));
    assert!(!live.showing("Contact"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Approved hi"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Preview hi"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Try again"), "{}", live.tree.text_of(0));
    let tags: Vec<String> = live
        .tree
        .live()
        .iter()
        .map(|idx| live.tree.els[*idx].tag.clone())
        .collect();
    for tag in ["form", "input", "textarea", "button", "img"] {
        assert!(!tags.iter().any(|found| found == tag), "{tags:?}");
    }
    assert!(
        live.tree
            .live()
            .iter()
            .all(|idx| live.tree.attr(*idx, "id") != Some("frm-name")),
        "{}",
        live.tree.text_of(0)
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
    assert!(
        calls.iter().all(|call| call.method != "POST"),
        "{:?}",
        calls.iter().map(|call| call.method.as_str()).collect::<Vec<_>>()
    );
}

#[test]
fn exit_next_denied_load_shows_terminal_without_retry_form_or_submit() {
    let rec = Rec::new(vec![
        Ok((403, err_body("ORIGIN_FORBIDDEN", "Use the form website."))),
        Ok((200, ready_body())),
        Ok((201, receipt_body("lead-1"))),
    ]);
    let live = Live::start(rec.clone());
    assert!(
        live.seen.iter().any(|text| text.contains("Loading form…")),
        "{:?}",
        live.seen
    );
    assert!(
        live.showing("Use the form website."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Try again"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Contact"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Approved hi"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(
        !live.seen.iter().any(|text| text.contains("Approved hi")),
        "{:?}",
        live.seen
    );
    let tags: Vec<String> = live
        .tree
        .live()
        .iter()
        .map(|idx| live.tree.els[*idx].tag.clone())
        .collect();
    for tag in ["form", "input", "textarea", "button", "img"] {
        assert!(!tags.iter().any(|found| found == tag), "{tags:?}");
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
}

#[test]
fn exit_next_duplicate_key_receipt_stays_uncertain_and_replays_exact() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((
            201,
            r#"{"data":{"id":"wrong-1","id":"lead-1","status":"pending"}}"#.to_owned(),
        )),
        Ok((201, receipt_body("lead-1"))),
    ]);
    let mut live = Live::start(rec.clone());
    fill(&mut live);
    live.click_field("frm-consent");
    live.submit();
    assert!(
        live.showing("invalid form response"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("The result is uncertain. Retry sends the exact submitted request."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Retry submitted request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(!live.showing("lead-1"), "{}", live.tree.text_of(0));
    assert_eq!(rec.calls().len(), 2);
    live.click_button("Retry submitted request");
    assert!(live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(live.showing("lead-1"), "{}", live.tree.text_of(0));
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].method, "POST");
    assert_eq!(calls[2].url, FORM_URL);
    assert_eq!(calls[2].body, calls[1].body);
    assert_eq!(
        header_of(&calls[2], "idempotency-key"),
        header_of(&calls[1], "idempotency-key")
    );
}

#[test]
fn exit_next_uncertain_invalid_edit_keeps_frozen_attempt_for_exact_retry() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((503, err_body("UNAVAILABLE", "Down."))),
        Ok((201, receipt_body("lead-1"))),
    ]);
    let mut live = Live::start(rec.clone());
    fill(&mut live);
    live.click_field("frm-consent");
    live.submit();
    assert!(
        live.showing("The result is uncertain. Retry sends the exact submitted request."),
        "{}",
        live.tree.text_of(0)
    );
    assert_eq!(rec.calls().len(), 2);
    live.type_in("frm-brief", "");
    live.submit();
    assert!(
        live.showing("Brief must be between 3 and 3000 characters."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("The result is uncertain. Retry sends the exact submitted request."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Retry submitted request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        !live.showing("Retry the submitted request first."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert_eq!(live.attr("frm-brief", "value").as_deref(), Some(""));
    assert_eq!(
        live.attr("frm-brief", "aria-invalid").as_deref(),
        Some("true")
    );
    assert_eq!(rec.calls().len(), 2);
    live.type_in("frm-brief", "Please help with delivery");
    live.click_button("Retry submitted request");
    assert!(
        live.showing("Your submitted request is awaiting review. Your newer details are still here."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(!live.showing("lead-1"), "{}", live.tree.text_of(0));
    assert_eq!(
        live.attr("frm-brief", "value").as_deref(),
        Some("Please help with delivery")
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].method, "POST");
    assert_eq!(calls[2].url, FORM_URL);
    assert_eq!(calls[2].body, calls[1].body);
    assert_eq!(
        header_of(&calls[2], "idempotency-key"),
        header_of(&calls[1], "idempotency-key")
    );
}

#[test]
fn exit_next_forbidden_deep_link_stays_on_requested_form_without_actions() {
    let rec = Rec::new(vec![
        Ok((403, err_body("ORIGIN_FORBIDDEN", "Use the form website."))),
        Ok((200, other_ready_body())),
    ]);
    let rendered = render(
        route_root,
        route_props(rec.clone(), "forms", "acme", "form-1"),
    );
    assert_has(&rendered, "Use the form website.");
    assert_lacks(&rendered, "Try again");
    assert_lacks(&rendered, "Contact");
    assert_lacks(&rendered, "Approved hi");
    assert_lacks(&rendered, "Pickup");
    assert_lacks(&rendered, "Pickup hi");
    assert_lacks(&rendered, "Preview hi");
    assert_lacks(&rendered, "media-publications");
    assert_lacks(&rendered, "Send request");
    assert_lacks(&rendered, "Thank you");
    assert_no_tag(&rendered, "form");
    assert_no_tag(&rendered, "input");
    assert_no_tag(&rendered, "textarea");
    assert_no_tag(&rendered, "button");
    assert_no_tag(&rendered, "img");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
}

#[test]
fn exit_next_fresh_gone_load_shows_terminal_without_reload_action() {
    let rec = Rec::new(vec![Ok((
        404,
        err_body("FORM_NOT_FOUND", "Form not found."),
    ))]);
    let rendered = render(form_root, form_props(rec.clone()));
    assert_has(&rendered, "Form not found.");
    assert_lacks(&rendered, "Try again");
    assert_lacks(&rendered, "Reload form");
    assert_lacks(&rendered, "Send request");
    assert_lacks(&rendered, "Contact");
    assert_no_tag(&rendered, "form");
    assert_no_tag(&rendered, "button");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
}

#[test]
fn exit_next_reload_to_withdrawn_form_is_terminal_without_retry() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Ok((
            409,
            err_body(
                "FORM_CHANGED",
                "The approved form changed. Reload before submitting.",
            ),
        )),
        Ok((404, err_body("FORM_NOT_FOUND", "Form not found."))),
    ]);
    let mut live = Live::start(rec.clone());
    fill(&mut live);
    live.click_field("frm-consent");
    live.submit();
    assert!(
        live.showing("The approved form changed. Reload before submitting."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Reload form"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Retry submitted request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert_eq!(
        live.attr("frm-brief", "value").as_deref(),
        Some("Please help with delivery")
    );
    assert_eq!(rec.calls().len(), 2);
    live.click_button("Reload form");
    assert!(live.showing("Form not found."), "{}", live.tree.text_of(0));
    assert!(!live.showing("Try again"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Reload form"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Send request"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Contact"), "{}", live.tree.text_of(0));
    for tag in ["form", "input", "textarea", "button", "img"] {
        assert!(
            live.tree
                .live()
                .iter()
                .all(|idx| live.tree.els[*idx].tag != tag),
            "{tag}"
        );
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, FORM_URL);
    assert_eq!(calls[1].method, "POST");
    assert_eq!(calls[1].url, FORM_URL);
    assert_eq!(calls[2].method, "GET");
    assert_eq!(calls[2].url, FORM_URL);
}

#[test]
fn exit_next_lost_response_then_gone_replay_keeps_same_key() {
    let rec = Rec::new(vec![
        Ok((200, ready_body())),
        Err("lost response".to_owned()),
        Ok((404, err_body("FORM_NOT_FOUND", "Form not found."))),
        Ok((201, receipt_body("lead-1"))),
    ]);
    let mut live = Live::start(rec.clone());
    fill(&mut live);
    live.click_field("frm-consent");
    live.submit();
    assert!(
        live.showing("Form service is unavailable."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("The result is uncertain. Retry sends the exact submitted request."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Retry submitted request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Reload form"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert_eq!(rec.calls().len(), 2);
    live.type_in("frm-brief", "A different brief");
    live.click_button("Retry submitted request");
    assert!(live.showing("Form not found."), "{}", live.tree.text_of(0));
    assert!(
        live.showing("The result is uncertain. Retry sends the exact submitted request."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Retry submitted request"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Reload form"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("This form is no longer available. Your details are still here."),
        "{}",
        live.tree.text_of(0)
    );
    assert_eq!(
        live.attr("frm-brief", "value").as_deref(),
        Some("A different brief")
    );
    assert_eq!(rec.calls().len(), 3);
    live.click_button("Retry submitted request");
    assert!(
        live.showing("Your submitted request is awaiting review. Your newer details are still here."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Thank you"), "{}", live.tree.text_of(0));
    assert_eq!(
        live.attr("frm-brief", "value").as_deref(),
        Some("A different brief")
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    for call in &calls[1..] {
        assert_eq!(call.method, "POST");
        assert_eq!(call.url, FORM_URL);
        assert_eq!(call.body, calls[1].body);
        assert_eq!(
            header_of(call, "idempotency-key"),
            header_of(&calls[1], "idempotency-key")
        );
    }
    assert!(
        calls[1].body.contains("\"brief\":\"Please help with delivery\""),
        "{}",
        calls[1].body
    );
}
