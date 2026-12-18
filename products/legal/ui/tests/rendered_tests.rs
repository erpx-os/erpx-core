use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_legal_product_ui::port::{
    Fut, LegalDetail, LegalError, LegalPort, LegalRecord, RecordPage,
};
use erpx_legal_product_ui::screens::{
    ContractList, ContractRecord, DeadlineList, KindList, KindRecord, LegalHome, MatterList,
    MatterRecord, RequestList, RequestRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn LegalPort>);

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
    kind: &'static str,
}

fn home_root(props: RootProps) -> Element {
    LegalHome(props.port.0, props.holding_slug)
}

fn deadline_root(props: RootProps) -> Element {
    DeadlineList(props.port.0, props.holding_slug)
}

fn request_list_root(props: RootProps) -> Element {
    RequestList(props.port.0, props.holding_slug)
}

fn matter_list_root(props: RootProps) -> Element {
    MatterList(props.port.0, props.holding_slug)
}

fn contract_list_root(props: RootProps) -> Element {
    ContractList(props.port.0, props.holding_slug)
}

fn request_record_root(props: RootProps) -> Element {
    RequestRecord(props.port.0, props.holding_slug, props.id)
}

fn matter_record_root(props: RootProps) -> Element {
    MatterRecord(props.port.0, props.holding_slug, props.id)
}

fn contract_record_root(props: RootProps) -> Element {
    ContractRecord(props.port.0, props.holding_slug, props.id)
}

fn kind_list_root(props: RootProps) -> Element {
    KindList(props.port.0, props.holding_slug, props.kind)
}

fn kind_record_root(props: RootProps) -> Element {
    KindRecord(props.port.0, props.holding_slug, props.kind, props.id)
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

    fn has_exact(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text == needle)
    }

    fn index(&self, needle: &str) -> usize {
        self.texts
            .iter()
            .position(|text| text.contains(needle))
            .unwrap_or_else(|| panic!("missing {needle:?} in texts {:?}", self.short_texts()))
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

fn assert_has_exact(rendered: &Rendered, needle: &str) {
    assert!(
        rendered.has_exact(needle),
        "missing exact {needle:?} in texts {:?} tags {:?}",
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
        kind: "obligation",
    }
}

fn rec(
    id: &str,
    kind: &str,
    title: &str,
    state: &str,
    priority: &str,
    due_date: &str,
) -> LegalRecord {
    LegalRecord {
        id: id.to_owned(),
        kind: kind.to_owned(),
        title: title.to_owned(),
        description: format!("{title} description"),
        classification: "confidential".to_owned(),
        jurisdiction: "TH".to_owned(),
        priority: priority.to_owned(),
        due_date: due_date.to_owned(),
        owner_id: "u1".to_owned(),
        state: state.to_owned(),
    }
}

#[derive(Clone)]
struct Fake {
    records: Vec<LegalRecord>,
    fail: Option<LegalError>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            records: vec![
                rec(
                    "r1",
                    "request",
                    "Review NDA",
                    "active",
                    "high",
                    "2026-01-31",
                ),
                rec("r2", "request", "Undated request", "draft", "low", ""),
                rec(
                    "m1",
                    "matter",
                    "Matter Alpha",
                    "active",
                    "high",
                    "2026-02-15",
                ),
                rec("c1", "contract", "MSA Acme", "active", "high", "2026-01-15"),
                rec(
                    "o1",
                    "obligation",
                    "Regulatory filing",
                    "active",
                    "normal",
                    "2026-03-01",
                ),
            ],
            fail: None,
        }
    }

    fn empty() -> Self {
        Self {
            records: Vec::new(),
            fail: None,
        }
    }

    fn failing(error: LegalError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

impl LegalPort for Fake {
    fn list_kind<'a>(&'a self, kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        let items: Vec<LegalRecord> = self
            .records
            .iter()
            .filter(|record| record.kind == kind)
            .cloned()
            .collect();
        let total = items.len() as i64;
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(RecordPage {
                    items,
                    total,
                    page,
                    has_more: false,
                }),
            }
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = self
            .records
            .iter()
            .find(|record| record.kind == kind && record.id == id)
            .map(|record| {
                let (doc_count, event_count, comment_count) = match record.kind.as_str() {
                    "contract" => (0, 1, 3),
                    "matter" => (2, 4, 1),
                    "obligation" => (1, 1, 1),
                    _ => (1, 2, 0),
                };
                LegalDetail {
                    record: record.clone(),
                    doc_count,
                    event_count,
                    comment_count,
                }
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }
}

#[test]
fn legal_home_renders_tiles_deadlines_and_matters() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Legal home");
    assert_has(&rendered, "Legal · acme");
    assert_has(&rendered, "Requests");
    assert_has(&rendered, "Contracts");
    assert_has(&rendered, "Matters");
    assert_has_exact(&rendered, "2");
    assert_has(&rendered, "First page");
    assert_has(&rendered, "MSA Acme");
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Matter Alpha");
    assert_lacks(&rendered, "Undated request");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn deadline_list_renders_soonest_first_and_skips_undated() {
    let rendered = render(deadline_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Deadlines");
    assert_has(
        &rendered,
        "Soonest due dates across matters, contracts and requests.",
    );
    assert_has(&rendered, "MSA Acme");
    assert_has(&rendered, "Contract · active · high");
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Request · active · high");
    assert_has(&rendered, "Matter Alpha");
    assert_has(&rendered, "Matter · active · high");
    assert!(
        rendered.index("MSA Acme") < rendered.index("Review NDA"),
        "contract deadline must precede request deadline in {:?}",
        rendered.short_texts()
    );
    assert!(
        rendered.index("Review NDA") < rendered.index("Matter Alpha"),
        "request deadline must precede matter deadline in {:?}",
        rendered.short_texts()
    );
    assert_has_exact(&rendered, "2026-01-15");
    assert_lacks(&rendered, "Undated request");
    assert_lacks(&rendered, "Regulatory filing");
}

#[test]
fn request_list_renders_rows() {
    let rendered = render(request_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Requests");
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Undated request");
    assert_has(&rendered, "active · high");
    assert_has(&rendered, "draft · low");
    assert_has_exact(&rendered, "2026-01-31");
    assert_has(&rendered, "With deadline only");
    assert_has(&rendered, "Due soonest first");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn matter_list_renders_rows() {
    let rendered = render(matter_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Matters");
    assert_has(&rendered, "Matter Alpha");
    assert_has(&rendered, "active · high");
    assert_has_exact(&rendered, "2026-02-15");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn contract_list_renders_rows_and_filters() {
    let rendered = render(contract_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Contracts");
    assert_has(&rendered, "MSA Acme");
    assert_has(&rendered, "active · high");
    assert_has_exact(&rendered, "2026-01-15");
    assert_has(&rendered, "All contracts");
    assert_has(&rendered, "Active — renewal watch");
    assert_has(&rendered, "Expired");
    assert_has(&rendered, "Terminated");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn kind_list_renders_obligations() {
    let rendered = render(kind_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Obligations");
    assert_has(&rendered, "Regulatory filing");
    assert_has(&rendered, "active · normal");
    assert_has_exact(&rendered, "2026-03-01");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn request_record_renders_detail_and_forms() {
    let rendered = render(request_record_root, props(Fake::sample(), "r1"));
    assert_has(&rendered, "Review NDA");
    assert_has(&rendered, "Review NDA description");
    assert_has(&rendered, "confidential");
    assert_has_exact(&rendered, "TH");
    assert_has_exact(&rendered, "2026-01-31");
    assert_has_exact(&rendered, "u1");
    assert_has(&rendered, "Title");
    assert_has(&rendered, "Classification");
    assert_has(&rendered, "Jurisdiction");
    assert_has(&rendered, "Change state");
    assert_has(&rendered, "Owner");
    assert_has(&rendered, "Comments");
    assert_has(&rendered, "Links");
    assert_has(&rendered, "Documents");
    assert_has(&rendered, "Preservation hold");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn matter_record_renders_detail() {
    let rendered = render(matter_record_root, props(Fake::sample(), "m1"));
    assert_has(&rendered, "Matter Alpha");
    assert_has(&rendered, "Matter Alpha description");
    assert_has(&rendered, "confidential");
    assert_has_exact(&rendered, "2026-02-15");
    assert_has(&rendered, "Change state");
    assert_has(&rendered, "Preservation hold");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn contract_record_renders_detail() {
    let rendered = render(contract_record_root, props(Fake::sample(), "c1"));
    assert_has(&rendered, "MSA Acme");
    assert_has(&rendered, "MSA Acme description");
    assert_has(&rendered, "confidential");
    assert_has_exact(&rendered, "2026-01-15");
    assert_has(&rendered, "Change state");
    assert_has(&rendered, "Preservation hold");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn kind_record_renders_obligation_detail() {
    let rendered = render(kind_record_root, props(Fake::sample(), "o1"));
    assert_has(&rendered, "Regulatory filing");
    assert_has(&rendered, "Regulatory filing description");
    assert_has(&rendered, "confidential");
    assert_has_exact(&rendered, "2026-03-01");
    assert_has(&rendered, "Change state");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn request_list_empty_shows_empty_state() {
    let rendered = render(request_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No requests yet");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn deadline_list_empty_shows_empty_state() {
    let rendered = render(deadline_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No deadlines yet");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn request_record_missing_shows_not_found() {
    let rendered = render(request_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Request not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn contract_record_missing_shows_not_found() {
    let rendered = render(contract_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Contract not found");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn request_list_unauthorized_shows_sign_in_message() {
    let rendered = render(
        request_list_root,
        props(Fake::failing(LegalError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Review NDA");
}

#[test]
fn contract_list_forbidden_shows_access_denied_message() {
    let rendered = render(
        contract_list_root,
        props(Fake::failing(LegalError::Forbidden), ""),
    );
    assert_has(&rendered, "does not include Legal");
    assert_lacks(&rendered, "MSA Acme");
}

#[test]
fn legal_home_unauthorized_shows_sign_in_message() {
    let rendered = render(
        home_root,
        props(Fake::failing(LegalError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Review NDA");
    assert_lacks(&rendered, "MSA Acme");
}
