use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Transport, TransportResponse};
use erpx_forms_product_ui::port::{Config, FormPort, HttpFormPort};
use erpx_forms_product_ui::screens::{FormsEntry, PublicForm, PublicFormRoute};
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
    host_key: String,
    slug: String,
    form_id: String,
}

fn route_root(props: RouteProps) -> Element {
    PublicFormRoute(
        props.rec.0,
        Some(props.host_key),
        "https://acme.example.test".to_owned(),
        props.slug,
        props.form_id,
        Some("https://acme.example.test".to_owned()),
        None,
        None,
    )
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
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        self.inner.calls.lock().unwrap().push(Call {
            method: method.to_owned(),
            url: url.to_owned(),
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

fn body(headline: Option<&str>, summary: Option<&str>, approved: bool, with_media: bool) -> String {
    let content = approved
        .then(|| json!({"id":"content-1","version":3,"headline":headline,"summary":summary}))
        .unwrap_or(Value::Null);
    let media = with_media
        .then(|| json!({"id":"pub-1","altText":"Acme mark","revision":1}))
        .unwrap_or(Value::Null);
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

fn route_props(rec: Rec, host_key: &str, slug: &str, form_id: &str) -> RouteProps {
    RouteProps {
        rec: Trans(rec),
        host_key: host_key.to_owned(),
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
    let rec = Rec::new(vec![Ok((503, err_body("UNAVAILABLE", "Down.")))]);
    let rendered = render(form_root, form_props(rec));
    assert_has(&rendered, "Down.");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Send request");
    assert_no_tag(&rendered, "form");
}

#[test]
fn public_form_transport_error_shows_unavailable_and_try_again() {
    let rec = Rec::new(vec![Err("connection refused".into())]);
    let rendered = render(form_root, form_props(rec));
    assert_has(&rendered, "Form service is unavailable.");
    assert_has(&rendered, "Try again");
    assert_lacks(&rendered, "Send request");
    assert_no_tag(&rendered, "form");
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
    let rendered = render(form_root, form_props(rec));
    assert_has(&rendered, "Not found.");
    assert_lacks(&rendered, "Try again");
    assert_lacks(&rendered, "Send request");
    assert_no_tag(&rendered, "form");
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
    let rendered = render(entry_root, EntryProps { host_key: None });
    assert_has(&rendered, "Not found");
    assert_has(&rendered, "This page is not available.");
    assert_lacks(
        &rendered,
        "Use the published form link supplied by the company.",
    );
    assert_no_tag(&rendered, "form");
}
