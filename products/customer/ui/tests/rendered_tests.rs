use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_customer_product_ui::notes::{NoteRow, NoteSource, NotesView};
use erpx_customer_product_ui::port::{
    Customer, CustomerError, CustomerPage, CustomerPort, Doc, DocPage, Fut, OrgChoice, OrgList,
    TimelineDetail, TimelineItem, TimelinePage,
};
use erpx_customer_product_ui::portal_enroll::{
    PortalAccept, PortalEnrollPort, PortalSignup,
};
use erpx_customer_product_ui::public_route::PublicRoute;
use erpx_customer_product_ui::quick_access::QuickAccess;
use erpx_customer_product_ui::screens::{
    CustomerHome, CustomerList, CustomerPublicRoute, CustomerRecord, DocList, DocRecord,
    HomePorts,
};

#[derive(Clone)]
struct Port(Arc<dyn CustomerPort>);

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

#[derive(Clone, PartialEq, Props)]
struct RouteProps {
    port: Port,
    holding_slug: String,
    route: PublicRoute,
}

fn home_root(props: RootProps) -> Element {
    CustomerHome(props.port.0, props.holding_slug)
}

fn customer_list_root(props: RootProps) -> Element {
    CustomerList(props.port.0, props.holding_slug)
}

fn customer_record_root(props: RootProps) -> Element {
    CustomerRecord(props.port.0, props.holding_slug, props.id)
}

fn doc_list_root(props: RootProps) -> Element {
    DocList(props.port.0, props.holding_slug)
}

fn doc_record_root(props: RootProps) -> Element {
    DocRecord(props.port.0, props.holding_slug, props.id)
}

fn public_route_root(props: RouteProps) -> Element {
    CustomerPublicRoute(
        props.port.0,
        HomePorts::none(),
        props.holding_slug,
        props.route,
    )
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
    }
}

#[derive(Clone)]
struct Fake {
    customers: Vec<Customer>,
    details: Vec<TimelineDetail>,
    docs: Vec<Doc>,
    fail: Option<CustomerError>,
    orgs: OrgList,
    notes: NotesView,
    quick: QuickAccess,
}

impl Fake {
    fn sample() -> Self {
        let acme = Customer {
            id: "c1".to_owned(),
            name: "Acme".to_owned(),
            code: "ACM-1".to_owned(),
        };
        Self {
            details: vec![TimelineDetail {
                customer: acme.clone(),
                items: vec![TimelineItem {
                    id: "order:o1".to_owned(),
                    source_id: "o1".to_owned(),
                    source_type: "order".to_owned(),
                    title: "Order 1001".to_owned(),
                    status: "fulfilled".to_owned(),
                    version: 2,
                    at: 1_700_000_000_000,
                    href: "/orders/o1".to_owned(),
                }],
                has_more: false,
                coverage: vec!["orders".to_owned()],
                limitations: "Visible history only".to_owned(),
                next_cursor: None,
            }],
            customers: vec![
                acme,
                Customer {
                    id: "c2".to_owned(),
                    name: "Northstar".to_owned(),
                    code: "NOR-2".to_owned(),
                },
            ],
            docs: vec![Doc {
                id: "b1".to_owned(),
                number: "INV-9".to_owned(),
                kind: "invoice".to_owned(),
                state: "fulfilled".to_owned(),
                due_date: "2026-01-15".to_owned(),
                currency: "THB".to_owned(),
                shared_files: 2,
                binding_version: 1,
                order_id: "o1".to_owned(),
                actions: Vec::new(),
            }],
            fail: None,
            orgs: OrgList {
                items: vec![
                    OrgChoice {
                        id: "org1".to_owned(),
                        slug: "alpha".to_owned(),
                        name: "Alpha Org".to_owned(),
                    },
                    OrgChoice {
                        id: "org2".to_owned(),
                        slug: "beta".to_owned(),
                        name: "Beta Org".to_owned(),
                    },
                ],
                active_id: Some("org1".to_owned()),
            },
            notes: NotesView {
                customer: NoteSource {
                    id: "c1".to_owned(),
                    name: "Acme".to_owned(),
                    code: "ACM-1".to_owned(),
                    version: 1,
                },
                order: None,
                notes: vec![NoteRow {
                    id: "n1".to_owned(),
                    customer_id: "c1".to_owned(),
                    order_id: None,
                    channel: "phone".to_owned(),
                    occurred_at: 1_700_000_000_000,
                    body: "Called Acme about renewal".to_owned(),
                    status: "active".to_owned(),
                    version: 1,
                    created_by: "u1".to_owned(),
                    created_at: 1_700_000_000_000,
                    updated_at: 1_700_000_000_000,
                    can_change: true,
                }],
                history: Vec::new(),
                can_create: true,
            },
            quick: QuickAccess {
                pinned_ids: Vec::new(),
                version: 1,
            },
        }
    }

    fn failing(error: CustomerError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn blank() -> Self {
        let mut fake = Self::sample();
        fake.customers = Vec::new();
        fake.docs = Vec::new();
        fake
    }
}

impl CustomerPort for Fake {
    fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
        let page = CustomerPage {
            items: self.customers.clone(),
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_customer<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TimelinePage>> {
        let found = self
            .details
            .iter()
            .find(|detail| detail.customer.id == id)
            .map(|detail| TimelinePage {
                customer: detail.customer.clone(),
                items: detail.items.clone(),
                next_cursor: detail.next_cursor.clone(),
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_customer_page<'a>(
        &'a self,
        id: &'a str,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>> {
        let found = self
            .details
            .iter()
            .find(|detail| detail.customer.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
        let page = DocPage {
            items: self.docs.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_doc<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        let found = self.docs.iter().find(|doc| doc.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_organizations<'a>(&'a self) -> Fut<'a, OrgList> {
        let orgs = self.orgs.clone();
        Box::pin(async move { Ok(orgs) })
    }

    fn active_organization(&self) -> Option<String> {
        Some("org1".to_owned())
    }

    fn list_notes<'a>(&'a self, customer_id: &'a str) -> Fut<'a, NotesView> {
        let found = self
            .details
            .iter()
            .any(|detail| detail.customer.id == customer_id);
        let notes = self.notes.clone();
        Box::pin(async move {
            if found {
                Ok(notes)
            } else {
                Err(CustomerError::NotFound)
            }
        })
    }

    fn list_quick_access<'a>(&'a self) -> Fut<'a, QuickAccess> {
        let quick = self.quick.clone();
        Box::pin(async move { Ok(quick) })
    }
}

#[test]
fn customer_list_renders_rows() {
    let rendered = render(customer_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Acme");
    assert_has(&rendered, "ACM-1");
    assert_has(&rendered, "Northstar");
    assert_has(&rendered, "NOR-2");
    assert_lacks(&rendered, "No customers yet");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn customer_record_renders_timeline_and_notes() {
    let rendered = render(customer_record_root, props(Fake::sample(), "c1"));
    assert_has(&rendered, "Customer · acme");
    assert_has(&rendered, "Acme");
    assert_has(&rendered, "ACM-1");
    assert_has(&rendered, "Coverage: orders");
    assert_has(&rendered, "Visible history only");
    assert_has(&rendered, "All services");
    assert_has(&rendered, "Order 1001");
    assert_has(&rendered, "order · fulfilled");
    assert_has(&rendered, "Called Acme about renewal");
    assert_lacks(&rendered, "Customer not found");
    assert_lacks(&rendered, "No contact notes for this customer yet.");
}

#[test]
fn doc_list_renders_rows_and_quick_access() {
    let rendered = render(doc_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "INV-9");
    assert_has(&rendered, "invoice · fulfilled");
    assert_has(&rendered, "2026-01-15");
    assert_has(
        &rendered,
        "Pin up to six documents to find them first.",
    );
    assert_has(&rendered, "Quick access is up to date.");
    assert_lacks(&rendered, "No documents yet");
}

#[test]
fn doc_record_renders_detail_and_actions() {
    let rendered = render(doc_record_root, props(Fake::sample(), "b1"));
    assert_has(&rendered, "INV-9");
    assert_has(&rendered, "invoice");
    assert_has(&rendered, "fulfilled");
    assert_has(&rendered, "2026-01-15");
    assert_has(&rendered, "THB");
    assert_has_exact(&rendered, "2");
    assert_has(&rendered, "Acknowledge delivery");
    assert_has(&rendered, "Request support");
    assert_has(&rendered, "Load available file sets");
    assert_lacks(&rendered, "Document not found");
}

#[test]
fn customer_home_renders_tiles() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Customer home");
    assert_has(&rendered, "Customer · acme");
    assert_has_exact(&rendered, "2");
    assert_has_exact(&rendered, "1");
    assert_has(&rendered, "First page");
    assert_has(&rendered, "Portal documents");
}

#[test]
fn customer_home_renders_activity_section() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Recent customer activity");
    assert_has(&rendered, "Search activity");
    assert_has(&rendered, "Totals by");
}

#[test]
fn customer_list_empty_shows_empty_state() {
    let rendered = render(customer_list_root, props(Fake::blank(), ""));
    assert_has(&rendered, "No customers yet");
    assert_lacks(&rendered, "Acme");
    assert_lacks(&rendered, "NOR-2");
}

#[test]
fn doc_list_empty_shows_empty_state() {
    let rendered = render(doc_list_root, props(Fake::blank(), ""));
    assert_has(&rendered, "No documents yet");
    assert_has(&rendered, "No documents are available to pin yet.");
    assert_lacks(&rendered, "INV-9");
}

#[test]
fn customer_list_unauthorized_shows_sign_in() {
    let rendered = render(
        customer_list_root,
        props(Fake::failing(CustomerError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Acme");
}

#[test]
fn customer_home_unavailable_shows_tile_error() {
    let rendered = render(
        home_root,
        props(
            Fake::failing(CustomerError::Unavailable(
                "Service unavailable marker".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Service unavailable marker");
    assert_has_exact(&rendered, "!");
    assert_lacks(&rendered, "First page");
}

#[test]
fn customer_record_missing_shows_not_found() {
    let rendered = render(customer_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Customer not found");
    assert_has(&rendered, "That record was not found.");
    assert_lacks(&rendered, "Order 1001");
    assert_lacks(&rendered, "Called Acme about renewal");
}

#[test]
fn doc_record_missing_shows_not_found() {
    let rendered = render(doc_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Document not found");
    assert_lacks(&rendered, "INV-9");
    assert_lacks(&rendered, "Acknowledge delivery");
}

#[derive(Clone)]
struct EnrollWrap(Arc<dyn PortalEnrollPort>);

impl PartialEq for EnrollWrap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct EnrollRouteProps {
    port: Port,
    enroll: EnrollWrap,
    holding_slug: String,
    route: PublicRoute,
}

fn enroll_route_root(props: EnrollRouteProps) -> Element {
    CustomerPublicRoute(
        props.port.0,
        HomePorts::none().with_portal_enroll(props.enroll.0),
        props.holding_slug,
        props.route,
    )
}

struct StubEnroll;

impl PortalEnrollPort for StubEnroll {
    fn signup<'a>(
        &'a self,
        _token: &'a str,
        _name: &'a str,
        _password: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PortalSignup> {
        Box::pin(async move {
            Err(CustomerError::Unavailable("unused".to_owned()))
        })
    }

    fn accept<'a>(&'a self, _token: &'a str, _key: &'a str) -> Fut<'a, PortalAccept> {
        Box::pin(async move {
            Err(CustomerError::Unavailable("unused".to_owned()))
        })
    }
}

fn enroll_props(route: PublicRoute) -> EnrollRouteProps {
    EnrollRouteProps {
        port: Port(Arc::new(Fake::sample())),
        enroll: EnrollWrap(Arc::new(StubEnroll)),
        holding_slug: "acme".to_owned(),
        route,
    }
}

#[test]
fn portal_enroll_route_with_token_renders_invitation_form() {
    let route = PublicRoute::parse("/customer-portal/enroll#token=secret-token")
        .expect("portal enroll route");
    let rendered = render(enroll_route_root, enroll_props(route));
    assert_has(&rendered, "Accept your Customer Portal invitation");
    assert_has(&rendered, "Create the invited account");
    assert_has(&rendered, "Accept while signed in");
    assert_lacks(&rendered, "secret-token");
}

#[test]
fn portal_enroll_route_without_token_shows_link_required() {
    let rendered = render(
        enroll_route_root,
        enroll_props(PublicRoute::portal_enroll(None)),
    );
    assert_has(&rendered, "Invitation link required");
    assert_lacks(&rendered, "Accept while signed in");
}

#[test]
fn public_route_wrong_workspace_shows_unavailable() {
    let route = PublicRoute::public_form("other", "form1").expect("public form route");
    let rendered = render(
        public_route_root,
        RouteProps {
            port: Port(Arc::new(Fake::sample())),
            holding_slug: "acme".to_owned(),
            route,
        },
    );
    assert_has(
        &rendered,
        "This link is not available for this workspace.",
    );
    assert_lacks(&rendered, "Contact form");
}
