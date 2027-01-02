use std::any::Any;
use std::collections::HashMap;
use std::future::poll_fn;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_customer_product_ui::booking::{
    BookingPort, GuestInput, Hotel, ManagedBooking, OfferGroup, PaymentStatus, Quoted, Receipt,
    RoomSelection, SearchInput,
};
use erpx_customer_product_ui::notes::{NoteHistory, NoteOrder, NoteRow, NoteSource, NotesView};
use erpx_customer_product_ui::port::{
    AckOutcome, Customer, CustomerError, CustomerPage, CustomerPort, Doc, DocPage, Fut,
    OrgChoice, OrgList, OrgSwitch, TimelineDetail, TimelineItem, TimelinePage,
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
use erpx_customer_product_ui::tickets::TicketCreate;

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

fn ticket_create_root(props: RootProps) -> Element {
    TicketCreate(props.port.0)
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
    ack_keys: Arc<Mutex<Vec<String>>>,
    ack_gate: Arc<AckGate>,
    support_keys: Arc<Mutex<Vec<String>>>,
    support_notes: Arc<Mutex<Vec<String>>>,
    support_gate: Arc<AckGate>,
    support_error: Option<CustomerError>,
}

#[derive(Default)]
struct AckGate {
    open: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl AckGate {
    fn release(&self) {
        self.open.store(true, Ordering::SeqCst);
        if let Some(waker) = self.waker.lock().unwrap().take() {
            waker.wake();
        }
    }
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
                fulfillments: Vec::new(),
                pending_refunds: Vec::new(),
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
            ack_keys: Arc::new(Mutex::new(Vec::new())),
            ack_gate: Arc::new(AckGate {
                open: AtomicBool::new(true),
                waker: Mutex::new(None),
            }),
            support_keys: Arc::new(Mutex::new(Vec::new())),
            support_notes: Arc::new(Mutex::new(Vec::new())),
            support_gate: Arc::new(AckGate {
                open: AtomicBool::new(true),
                waker: Mutex::new(None),
            }),
            support_error: None,
        }
    }

    fn ack_blocked() -> Self {
        let mut fake = Self::sample();
        fake.ack_gate = Arc::new(AckGate::default());
        fake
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

    fn acknowledge_delivery<'a>(&'a self, _doc: &'a Doc, key: &'a str) -> Fut<'a, AckOutcome> {
        let keys = self.ack_keys.clone();
        let gate = self.ack_gate.clone();
        Box::pin(async move {
            keys.lock().unwrap().push(key.to_owned());
            poll_fn(move |cx| {
                if gate.open.load(Ordering::SeqCst) {
                    Poll::Ready(())
                } else {
                    *gate.waker.lock().unwrap() = Some(cx.waker().clone());
                    Poll::Pending
                }
            })
            .await;
            Err(CustomerError::Unavailable(
                "Delivery outcome unknown".to_owned(),
            ))
        })
    }

    fn request_support<'a>(&'a self, _doc: &'a Doc, note: &'a str, key: &'a str) -> Fut<'a, AckOutcome> {
        let keys = self.support_keys.clone();
        let notes = self.support_notes.clone();
        let gate = self.support_gate.clone();
        let error = self.support_error.clone();
        Box::pin(async move {
            keys.lock().unwrap().push(key.to_owned());
            notes.lock().unwrap().push(note.to_owned());
            poll_fn(move |cx| {
                if gate.open.load(Ordering::SeqCst) {
                    Poll::Ready(())
                } else {
                    *gate.waker.lock().unwrap() = Some(cx.waker().clone());
                    Poll::Pending
                }
            })
            .await;
            match error {
                Some(error) => Err(error),
                None => Ok(AckOutcome {
                    id: "sup-1".to_owned(),
                    binding_id: "b1".to_owned(),
                    order_id: "o1".to_owned(),
                    action: "request_support".to_owned(),
                    status: "recorded".to_owned(),
                    created_at: 1,
                }),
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
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None if found => Ok(notes),
                None => Err(CustomerError::NotFound),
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
fn customer_record_denied_role_hides_sensitive_values_and_note_actions() {
    let denied = render(
        customer_record_root,
        props(Fake::failing(CustomerError::Unauthorized), "c1"),
    );
    assert_has(&denied, "Sign-in required");
    assert_lacks(&denied, "ACM-1");
    assert_lacks(&denied, "Order 1001");
    assert_lacks(&denied, "Called Acme about renewal");
    assert_lacks(&denied, "Save internal note");
    assert_lacks(&denied, "Correct or archive");

    let authorized = render(customer_record_root, props(Fake::sample(), "c1"));
    assert_has(&authorized, "Save internal note");
    assert_has(&authorized, "Correct or archive");
}

#[test]
fn customer_record_archived_note_is_read_only_with_history() {
    let mut fake = Fake::sample();
    fake.notes.notes[0].status = "archived".to_owned();
    fake.notes.history = vec![NoteHistory {
        id: "h1".to_owned(),
        note_id: "n1".to_owned(),
        version: 1,
        action: "create".to_owned(),
        body: "Called Acme about renewal".to_owned(),
        reason: "Initial contact record".to_owned(),
        actor_id: "u1".to_owned(),
        created_at: 1_700_000_000_000,
    }];
    let rendered = render(customer_record_root, props(fake, "c1"));
    assert_has(&rendered, "Called Acme about renewal");
    assert_has(&rendered, "Archived record — read-only. Change history is preserved.");
    assert_has(&rendered, "Change history (1)");
    assert_lacks(&rendered, "Correct or archive");
    assert_lacks(&rendered, "Save with history");
}

#[test]
fn doc_record_missing_shows_not_found() {
    let rendered = render(doc_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Document not found");
    assert_lacks(&rendered, "INV-9");
    assert_lacks(&rendered, "Acknowledge delivery");
}

#[test]
fn customer_home_without_organization_selection_shows_no_organization() {
    let mut fake = Fake::sample();
    fake.orgs = OrgList {
        items: Vec::new(),
        active_id: None,
    };
    let rendered = render(home_root, props(fake, ""));
    assert_has(
        &rendered,
        "No organization is available for this account.",
    );
    assert_has(&rendered, "/legal");
    assert_lacks(&rendered, "Alpha Org");
    assert_lacks(&rendered, "Beta Org");
    assert_lacks(&rendered, "Current organization");
    assert_lacks(&rendered, "Switch");
}

#[test]
fn doc_record_denied_across_organizations_hides_file_sets_and_actions() {
    let denied = render(
        doc_record_root,
        props(Fake::failing(CustomerError::Unauthorized), "b1"),
    );
    assert_has(&denied, "Sign-in required");
    assert_has(&denied, "session has expired");
    assert_lacks(&denied, "INV-9");
    assert_lacks(&denied, "Shared files");
    assert_lacks(&denied, "Load available file sets");
    assert_lacks(&denied, "Request support");
    assert_lacks(&denied, "Acknowledge delivery");
    assert_lacks(&denied, "Adding evidence files");

    let authorized = render(doc_record_root, props(Fake::sample(), "b1"));
    assert_has(&authorized, "Load available file sets");
}

#[test]
fn portal_enroll_route_without_portal_port_shows_unavailable() {
    let rendered = render(
        public_route_root,
        RouteProps {
            port: Port(Arc::new(Fake::sample())),
            holding_slug: "acme".to_owned(),
            route: PublicRoute::portal_enroll(None),
        },
    );
    assert_has(
        &rendered,
        "This link is not available for this workspace.",
    );
    assert_lacks(
        &rendered,
        "Accept your Customer Portal invitation",
    );
    assert_lacks(&rendered, "Invitation link required");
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

#[derive(Clone)]
struct BookingWrap(Arc<dyn BookingPort>);

impl PartialEq for BookingWrap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct BookingRouteProps {
    port: Port,
    booking: BookingWrap,
    holding_slug: String,
    route: PublicRoute,
}

fn booking_route_root(props: BookingRouteProps) -> Element {
    CustomerPublicRoute(
        props.port.0,
        HomePorts::none().with_booking(props.booking.0),
        props.holding_slug,
        props.route,
    )
}

struct StubBooking;

impl BookingPort for StubBooking {
    fn catalog<'a>(&'a self) -> Fut<'a, Vec<Hotel>> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn availability<'a>(
        &'a self,
        _search: &'a SearchInput,
        _property_id: Option<&'a str>,
    ) -> Fut<'a, Vec<OfferGroup>> {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn quote<'a>(
        &'a self,
        _property: &'a str,
        _rooms: &'a [RoomSelection],
    ) -> Fut<'a, Quoted> {
        Box::pin(async move {
            Err(CustomerError::Unavailable("unused".to_owned()))
        })
    }

    fn reserve<'a>(
        &'a self,
        _property: &'a str,
        _quote_token: &'a str,
        _guest: &'a GuestInput,
        _notes: &'a str,
        _key: &'a str,
    ) -> Fut<'a, Receipt> {
        Box::pin(async move {
            Err(CustomerError::Unavailable("unused".to_owned()))
        })
    }

    fn manage<'a>(&'a self, _token: &'a str) -> Fut<'a, ManagedBooking> {
        Box::pin(async move {
            Err(CustomerError::Unavailable("unused".to_owned()))
        })
    }

    fn recover<'a>(&'a self, _number: &'a str, _email: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            Err(CustomerError::Unavailable("unused".to_owned()))
        })
    }

    fn payment_status<'a>(
        &'a self,
        attempt: &'a str,
        _property_id: Option<&'a str>,
    ) -> Fut<'a, Option<PaymentStatus>> {
        let found = attempt == "att-known";
        Box::pin(async move {
            Ok(found.then(|| PaymentStatus {
                number: "BK-9".to_owned(),
                state: "confirmed".to_owned(),
                payment_state: "received".to_owned(),
                hotel_id: "hotel-1".to_owned(),
                hotel_name: "River Hotel".to_owned(),
                checkout_url: Some("https://pay.example/checkout".to_owned()),
                management_token: Some("mgmt-1".to_owned()),
                refund_state: None,
                attempt_token: "att-known".to_owned(),
                expires_at: 1_800_000_000_000,
            }))
        })
    }
}

fn booking_props(route: PublicRoute) -> BookingRouteProps {
    BookingRouteProps {
        port: Port(Arc::new(Fake::sample())),
        booking: BookingWrap(Arc::new(StubBooking)),
        holding_slug: "acme".to_owned(),
        route,
    }
}

#[test]
fn booking_payment_deep_link_missing_attempt_shows_not_found_without_actions() {
    let missing = render(
        booking_route_root,
        booking_props(
            PublicRoute::parse("/book/acme/hotel-1?attempt=att-gone")
                .expect("booking payment route"),
        ),
    );
    assert_has(&missing, "Booking payment not found");
    assert_has(
        &missing,
        "It may belong to another workspace, or it may no longer exist.",
    );
    assert_lacks(&missing, "BK-9");
    assert_lacks(&missing, "River Hotel");
    assert_lacks(&missing, "Continue to secure payment");
    assert_lacks(&missing, "Manage booking");

    let known = render(
        booking_route_root,
        booking_props(
            PublicRoute::parse("/book/acme/hotel-1?attempt=att-known")
                .expect("booking payment route"),
        ),
    );
    assert_has(&known, "Booking confirmed");
    assert_has(&known, "River Hotel");
    assert_has(&known, "Manage booking");
    assert_lacks(&known, "Booking payment not found");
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
        let mut s = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            s.push_str(&self.text_of(kid));
        }
        s
    }

    fn button_id(&self, needle: &str) -> ElementId {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        let node = live
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle))
            .expect("button");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("button id")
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

    fn field(&self, tag: &str, id: &str) -> usize {
        self.live_nodes()
            .into_iter()
            .find(|idx| {
                self.els[*idx].tag == tag
                    && self.els[*idx]
                        .attrs
                        .iter()
                        .any(|(key, value)| key == "id" && value == id)
            })
            .expect("field")
    }

    fn field_id(&self, tag: &str, id: &str) -> ElementId {
        let node = self.field(tag, id);
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("field id")
    }

    fn field_attr(&self, tag: &str, id: &str, name: &str) -> Option<String> {
        let idx = self.field(tag, id);
        self.els[idx]
            .attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    }

    fn button_disabled(&self, needle: &str) -> bool {
        let node = self.live_nodes()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle))
            .expect("button");
        self.els[node]
            .attrs
            .iter()
            .any(|(key, value)| key == "disabled" && value == "true")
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

fn install_clicks() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

fn pump_live(dom: &mut VirtualDom, tree: &mut Tree) {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        tree.apply(mutations);
        if done {
            break;
        }
    }
}

fn click_live(dom: &mut VirtualDom, tree: &Tree, needle: &str) {
    install_clicks();
    let id = tree.button_id(needle);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
}

fn input_live(dom: &mut VirtualDom, tree: &Tree, value: &str) {
    install_clicks();
    let id = tree.field_id("textarea", "cus-support-note");
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Text {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
}

fn create_input_live(dom: &mut VirtualDom, tree: &Tree, value: &str) {
    install_clicks();
    let id = tree.field_id("textarea", "tkt-create-note");
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Text {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
}

fn support_note_disabled(tree: &Tree) -> bool {
    tree.field_attr("textarea", "cus-support-note", "disabled")
        .as_deref()
        == Some("true")
}

fn support_note_value(tree: &Tree) -> Option<String> {
    tree.field_attr("textarea", "cus-support-note", "value")
}

#[test]
fn doc_record_acknowledge_pending_blocks_repeat_and_keyboard_resubmission() {
    let fake = Fake::ack_blocked();
    let keys = fake.ack_keys.clone();
    let gate = fake.ack_gate.clone();
    let mut dom = VirtualDom::new_with_props(doc_record_root, props(fake, "b1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump_live(&mut dom, &mut tree);
    assert!(tree.text_of(0).contains("Acknowledge delivery"), "{}", tree.text_of(0));
    click_live(&mut dom, &tree, "Acknowledge delivery");
    click_live(&mut dom, &tree, "Acknowledge delivery");
    pump_live(&mut dom, &mut tree);
    assert_eq!(keys.lock().unwrap().len(), 1);
    let shown = tree.text_of(0);
    assert!(shown.contains("Recording acknowledgement…"), "{shown}");
    assert!(shown.contains("Recording…"), "{shown}");
    assert!(!shown.contains("Acknowledge delivery"), "{shown}");
    click_live(&mut dom, &tree, "Recording…");
    click_live(&mut dom, &tree, "Recording…");
    pump_live(&mut dom, &mut tree);
    assert_eq!(keys.lock().unwrap().len(), 1);
    assert!(tree.text_of(0).contains("Recording…"), "{}", tree.text_of(0));
    gate.release();
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("Delivery outcome unknown"), "{shown}");
    assert!(shown.contains("Try again"), "{shown}");
    assert_eq!(keys.lock().unwrap().len(), 1);
    click_live(&mut dom, &tree, "Try again");
    click_live(&mut dom, &tree, "Try again");
    pump_live(&mut dom, &mut tree);
    let seen = keys.lock().unwrap().clone();
    assert!(seen.len() >= 2, "{seen:?}");
    assert!(seen[0].starts_with("ack-"), "{seen:?}");
    assert!(seen.iter().all(|key| key == &seen[0]), "{seen:?}");
    let before = seen.len();
    click_live(&mut dom, &tree, "Try again");
    pump_live(&mut dom, &mut tree);
    let seen = keys.lock().unwrap().clone();
    assert_eq!(seen.len(), before + 1, "{seen:?}");
    assert!(seen.iter().all(|key| key == &seen[0]), "{seen:?}");
}

struct ActorState {
    stamp: String,
    customers: Vec<Customer>,
    fail: Option<CustomerError>,
    timeline: String,
    list_calls: Vec<String>,
    record_calls: Vec<(String, String)>,
}

struct ActorPort {
    state: Arc<Mutex<ActorState>>,
    gate: Arc<AckGate>,
}

impl CustomerPort for ActorPort {
    fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
        let (stamp, customers, fail) = {
            let state = self.state.lock().unwrap();
            (
                state.stamp.clone(),
                state.customers.clone(),
                state.fail.clone(),
            )
        };
        self.state.lock().unwrap().list_calls.push(stamp);
        let gate = self.gate.clone();
        Box::pin(async move {
            poll_fn(move |cx| {
                if gate.open.load(Ordering::SeqCst) {
                    Poll::Ready(())
                } else {
                    *gate.waker.lock().unwrap() = Some(cx.waker().clone());
                    Poll::Pending
                }
            })
            .await;
            match fail {
                Some(error) => Err(error),
                None => Ok(CustomerPage {
                    items: customers,
                    next_cursor: None,
                }),
            }
        })
    }

    fn get_customer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TimelinePage>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_customer_page<'a>(
        &'a self,
        id: &'a str,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>> {
        let (stamp, name, title) = {
            let state = self.state.lock().unwrap();
            (
                state.stamp.clone(),
                state
                    .customers
                    .first()
                    .map(|customer| customer.name.clone())
                    .unwrap_or_default(),
                state.timeline.clone(),
            )
        };
        self.state
            .lock()
            .unwrap()
            .record_calls
            .push((id.to_owned(), stamp));
        Box::pin(async move {
            Ok(Some(TimelineDetail {
                customer: Customer {
                    id: id.to_owned(),
                    name,
                    code: "ACM-1".to_owned(),
                },
                items: vec![TimelineItem {
                    id: "t1".to_owned(),
                    source_id: "s1".to_owned(),
                    source_type: "order".to_owned(),
                    title,
                    status: "open".to_owned(),
                    version: 1,
                    at: 1,
                    href: "/orders/o1".to_owned(),
                }],
                has_more: false,
                coverage: vec!["orders".to_owned()],
                limitations: "Visible history only".to_owned(),
                next_cursor: None,
            }))
        })
    }

    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
        Box::pin(async move { Ok(DocPage { items: Vec::new() }) })
    }

    fn get_doc<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move { Ok(None) })
    }

    fn active_organization(&self) -> Option<String> {
        Some("org1".to_owned())
    }

    fn scope_stamp(&self) -> String {
        self.state.lock().unwrap().stamp.clone()
    }
}

fn pump_collect(dom: &mut VirtualDom, tree: &mut Tree, seen: &mut Rendered) {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(seen, &mutations);
        tree.apply(mutations);
        if done {
            break;
        }
    }
}

fn actor_switch_run(fail_old: bool) -> (VirtualDom, Tree, Rendered, Arc<ActorPort>) {
    let gate = Arc::new(AckGate::default());
    let actor = Arc::new(ActorPort {
        state: Arc::new(Mutex::new(ActorState {
            stamp: "actor-old".to_owned(),
            customers: vec![Customer {
                id: "c1".to_owned(),
                name: "Old Actor Customer".to_owned(),
                code: "OLD-1".to_owned(),
            }],
            fail: fail_old.then(|| {
                CustomerError::Unavailable("Old actor error marker".to_owned())
            }),
            timeline: "Old actor timeline".to_owned(),
            list_calls: Vec::new(),
            record_calls: Vec::new(),
        })),
        gate: gate.clone(),
    });
    let port: Arc<dyn CustomerPort> = actor.clone();
    let mut dom = VirtualDom::new_with_props(
        customer_list_root,
        RootProps {
            port: Port(port),
            holding_slug: "acme".to_owned(),
            id: String::new(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump_live(&mut dom, &mut tree);
    let pending = tree.text_of(0);
    assert!(pending.contains("Loading…"), "{pending}");
    assert!(!pending.contains("Old Actor Customer"), "{pending}");
    assert!(!pending.contains("New Actor Customer"), "{pending}");
    {
        let mut state = actor.state.lock().unwrap();
        state.stamp = "actor-new".to_owned();
        state.customers = vec![Customer {
            id: "c1".to_owned(),
            name: "New Actor Customer".to_owned(),
            code: "NEW-1".to_owned(),
        }];
        state.fail = None;
        state.timeline = "New actor timeline".to_owned();
    }
    gate.release();
    let mut seen = Rendered::default();
    pump_collect(&mut dom, &mut tree, &mut seen);
    (dom, tree, seen, actor)
}

fn assert_actor_switch_settled(tree: &Tree, seen: &Rendered) {
    let shown = tree.text_of(0);
    assert!(shown.contains("New Actor Customer"), "{shown}");
    assert!(!shown.contains("Old Actor Customer"), "{shown}");
    assert!(!shown.contains("Old actor error marker"), "{shown}");
    assert!(seen.has("New Actor Customer"), "{:?}", seen.short_texts());
    assert!(!seen.has("Old Actor Customer"), "{:?}", seen.short_texts());
    assert!(
        !seen.has("Old actor error marker"),
        "{:?}",
        seen.short_texts()
    );
}

#[test]
fn customer_list_rejects_old_actor_content_after_actor_switch() {
    let (mut dom, mut tree, seen, actor) = actor_switch_run(false);
    assert_actor_switch_settled(&tree, &seen);
    click_live(&mut dom, &tree, "New Actor Customer");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("New actor timeline"), "{shown}");
    assert!(!shown.contains("Old actor timeline"), "{shown}");
    let state = actor.state.lock().unwrap();
    assert_eq!(state.list_calls.first().map(String::as_str), Some("actor-old"));
    assert_eq!(
        state.list_calls.last().map(String::as_str),
        Some("actor-new")
    );
    assert!(!state.record_calls.is_empty(), "{:?}", state.record_calls);
    assert!(
        state
            .record_calls
            .iter()
            .all(|(id, stamp)| id == "c1" && stamp == "actor-new"),
        "{:?}",
        state.record_calls
    );
}

#[test]
fn customer_list_rejects_old_actor_error_after_actor_switch() {
    let (mut dom, mut tree, seen, actor) = actor_switch_run(true);
    assert_actor_switch_settled(&tree, &seen);
    click_live(&mut dom, &tree, "New Actor Customer");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("New actor timeline"), "{shown}");
    assert!(!shown.contains("Old actor timeline"), "{shown}");
    let state = actor.state.lock().unwrap();
    assert!(
        state
            .record_calls
            .iter()
            .all(|(id, stamp)| id == "c1" && stamp == "actor-new"),
        "{:?}",
        state.record_calls
    );
}

struct LatePagePort {
    stamp: Arc<Mutex<String>>,
    gate: Arc<AckGate>,
    fail_page2: bool,
    calls: Arc<Mutex<Vec<(String, Option<String>)>>>,
}

fn late_detail(id: &str, stamp: &str, page_two: bool) -> TimelineDetail {
    let affected = stamp == "dept-a";
    let title = match (affected, page_two) {
        (true, false) => "Scope A page one",
        (true, true) => "Scope A page two",
        (false, false) => "Scope B page one",
        (false, true) => "Scope B page two",
    };
    TimelineDetail {
        customer: Customer {
            id: id.to_owned(),
            name: "Late Page Customer".to_owned(),
            code: "LATE-1".to_owned(),
        },
        items: vec![TimelineItem {
            id: format!("t-{title}"),
            source_id: "s1".to_owned(),
            source_type: "order".to_owned(),
            title: title.to_owned(),
            status: "open".to_owned(),
            version: 1,
            at: 1,
            href: "/orders/o1".to_owned(),
        }],
        has_more: !page_two,
        coverage: vec!["orders".to_owned()],
        limitations: String::new(),
        next_cursor: (!page_two).then(|| "p2".to_owned()),
    }
}

impl CustomerPort for LatePagePort {
    fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
        Box::pin(async move {
            Ok(CustomerPage {
                items: vec![Customer {
                    id: "c1".to_owned(),
                    name: "Late Page Customer".to_owned(),
                    code: "LATE-1".to_owned(),
                }],
                next_cursor: None,
            })
        })
    }

    fn get_customer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TimelinePage>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_customer_page<'a>(
        &'a self,
        id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>> {
        let stamp = self.stamp.lock().unwrap().clone();
        self.calls
            .lock()
            .unwrap()
            .push((stamp.clone(), cursor.map(str::to_owned)));
        let gate = self.gate.clone();
        let fail_page2 = self.fail_page2;
        let id = id.to_owned();
        Box::pin(async move {
            if cursor.is_none() {
                let detail = late_detail(&id, &stamp, false);
                return Ok(Some(detail));
            }
            poll_fn(move |cx| {
                if gate.open.load(Ordering::SeqCst) {
                    Poll::Ready(())
                } else {
                    *gate.waker.lock().unwrap() = Some(cx.waker().clone());
                    Poll::Pending
                }
            })
            .await;
            if fail_page2 {
                return Err(CustomerError::Unavailable("Scope A late error".to_owned()));
            }
            Ok(Some(late_detail(&id, &stamp, true)))
        })
    }

    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
        Box::pin(async move { Ok(DocPage { items: Vec::new() }) })
    }

    fn get_doc<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move { Ok(None) })
    }

    fn active_organization(&self) -> Option<String> {
        Some("org1".to_owned())
    }

    fn scope_stamp(&self) -> String {
        self.stamp.lock().unwrap().clone()
    }
}

fn late_page_run(fail_page2: bool) -> (String, Rendered, Vec<(String, Option<String>)>) {
    let gate = Arc::new(AckGate::default());
    let stamp = Arc::new(Mutex::new("dept-a".to_owned()));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn CustomerPort> = Arc::new(LatePagePort {
        stamp: stamp.clone(),
        gate: gate.clone(),
        fail_page2,
        calls: calls.clone(),
    });
    let mut dom = VirtualDom::new_with_props(
        customer_record_root,
        RootProps {
            port: Port(port),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump_live(&mut dom, &mut tree);
    let first = tree.text_of(0);
    assert!(first.contains("Scope A page one"), "{first}");
    assert!(first.contains("Load more history"), "{first}");
    click_live(&mut dom, &tree, "Load more history");
    pump_live(&mut dom, &mut tree);
    *stamp.lock().unwrap() = "dept-b".to_owned();
    pump_live(&mut dom, &mut tree);
    let mut seen = Rendered::default();
    gate.release();
    pump_collect(&mut dom, &mut tree, &mut seen);
    pump_live(&mut dom, &mut tree);
    (tree.text_of(0), seen, calls.lock().unwrap().clone())
}

fn assert_late_page_not_rendered(fail_page2: bool) {
    let (shown, seen, calls) = late_page_run(fail_page2);
    assert!(shown.contains("Scope B page one"), "{shown}");
    assert!(!shown.contains("Scope A page one"), "{shown}");
    assert!(!shown.contains("Scope A page two"), "{shown}");
    assert!(!shown.contains("Scope A late error"), "{shown}");
    assert!(!seen.has("Scope A page two"), "{:?}", seen.short_texts());
    assert!(!seen.has("Scope A late error"), "{:?}", seen.short_texts());
    assert!(
        calls
            .iter()
            .any(|(stamp, cursor)| stamp == "dept-a" && cursor.as_deref() == Some("p2")),
        "{calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|(stamp, cursor)| stamp == "dept-b" && cursor.is_none()),
        "{calls:?}"
    );
}

#[test]
fn late_page_success_after_department_scope_change_is_not_rendered() {
    assert_late_page_not_rendered(false);
}

#[test]
fn late_page_error_after_department_scope_change_is_not_rendered() {
    assert_late_page_not_rendered(true);
}

struct OrgSwitchState {
    active: String,
    timeline_calls: Vec<(String, String)>,
    order_note_calls: Vec<(String, String)>,
    switch_calls: Vec<String>,
}

struct OrgSwitchPort {
    state: Arc<Mutex<OrgSwitchState>>,
    gate: Arc<AckGate>,
}

fn org_customer(org: &str) -> (Customer, &'static str) {
    if org == "org2" {
        (
            Customer {
                id: "c1".to_owned(),
                name: "Beta Customer".to_owned(),
                code: "BETA-2".to_owned(),
            },
            "New-org timeline",
        )
    } else {
        (
            Customer {
                id: "c1".to_owned(),
                name: "Stale Alpha Customer".to_owned(),
                code: "ALPHA-1".to_owned(),
            },
            "Old-org timeline",
        )
    }
}

impl CustomerPort for OrgSwitchPort {
    fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
        Box::pin(async move {
            Ok(CustomerPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_customer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TimelinePage>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_customer_page<'a>(
        &'a self,
        id: &'a str,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>> {
        let gate = self.gate.clone();
        let state = self.state.clone();
        Box::pin(async move {
            let org = state.lock().unwrap().active.clone();
            state
                .lock()
                .unwrap()
                .timeline_calls
                .push((id.to_owned(), org.clone()));
            if org == "org1" {
                poll_fn(move |cx| {
                    if gate.open.load(Ordering::SeqCst) {
                        Poll::Ready(())
                    } else {
                        *gate.waker.lock().unwrap() = Some(cx.waker().clone());
                        Poll::Pending
                    }
                })
                .await;
            }
            let (customer, title) = org_customer(&org);
            Ok(Some(TimelineDetail {
                customer,
                items: vec![TimelineItem {
                    id: "t1".to_owned(),
                    source_id: "s1".to_owned(),
                    source_type: "order".to_owned(),
                    title: title.to_owned(),
                    status: "open".to_owned(),
                    version: 1,
                    at: 1,
                    href: "/orders/o1".to_owned(),
                }],
                has_more: false,
                coverage: vec!["orders".to_owned()],
                limitations: "Visible history only".to_owned(),
                next_cursor: None,
            }))
        })
    }

    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
        Box::pin(async move { Ok(DocPage { items: Vec::new() }) })
    }

    fn get_doc<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        let found = (id == "b1").then(|| Doc {
            id: "b1".to_owned(),
            number: "INV-9".to_owned(),
            kind: "invoice".to_owned(),
            state: "fulfilled".to_owned(),
            due_date: "2026-01-15".to_owned(),
            currency: "THB".to_owned(),
            shared_files: 2,
            binding_version: 1,
            order_id: "o1".to_owned(),
            fulfillments: Vec::new(),
            pending_refunds: Vec::new(),
            actions: Vec::new(),
        });
        Box::pin(async move { Ok(found) })
    }

    fn list_organizations<'a>(&'a self) -> Fut<'a, OrgList> {
        let active = self.state.lock().unwrap().active.clone();
        Box::pin(async move {
            Ok(OrgList {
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
                active_id: Some(active),
            })
        })
    }

    fn active_organization(&self) -> Option<String> {
        Some(self.state.lock().unwrap().active.clone())
    }

    fn switch_organization<'a>(&'a self, org_id: &'a str, _key: &'a str) -> Fut<'a, OrgSwitch> {
        let state = self.state.clone();
        let org_id = org_id.to_owned();
        Box::pin(async move {
            {
                let mut locked = state.lock().unwrap();
                locked.switch_calls.push(org_id.clone());
                locked.active = org_id.clone();
            }
            Ok(OrgSwitch {
                organization_id: org_id,
            })
        })
    }

    fn list_notes<'a>(&'a self, customer_id: &'a str) -> Fut<'a, NotesView> {
        let org = self.state.lock().unwrap().active.clone();
        let (customer, _) = org_customer(&org);
        let body = if org == "org2" {
            "Beta-only note"
        } else {
            "Alpha-only note"
        };
        Box::pin(async move {
            Ok(NotesView {
                customer: NoteSource {
                    id: customer_id.to_owned(),
                    name: customer.name,
                    code: customer.code,
                    version: 1,
                },
                order: None,
                notes: vec![NoteRow {
                    id: "n1".to_owned(),
                    customer_id: customer_id.to_owned(),
                    order_id: None,
                    channel: "phone".to_owned(),
                    occurred_at: 1_700_000_000_000,
                    body: body.to_owned(),
                    status: "active".to_owned(),
                    version: 1,
                    created_by: "u1".to_owned(),
                    created_at: 1_700_000_000_000,
                    updated_at: 1_700_000_000_000,
                    can_change: true,
                }],
                history: Vec::new(),
                can_create: true,
            })
        })
    }

    fn list_notes_for_order<'a>(&'a self, order_id: &'a str) -> Fut<'a, NotesView> {
        let state = self.state.clone();
        let org = self.state.lock().unwrap().active.clone();
        let order = order_id.to_owned();
        let (customer, _) = org_customer(&org);
        let body = if org == "org2" {
            "Beta-only order note"
        } else {
            "Alpha-only order note"
        };
        Box::pin(async move {
            state
                .lock()
                .unwrap()
                .order_note_calls
                .push((order.clone(), org.clone()));
            Ok(NotesView {
                customer: NoteSource {
                    id: customer.id.clone(),
                    name: customer.name.clone(),
                    code: customer.code.clone(),
                    version: 1,
                },
                order: Some(NoteOrder {
                    id: order.clone(),
                    party_id: customer.id.clone(),
                    party_name: customer.name,
                    number: "SO-1".to_owned(),
                    version: 1,
                }),
                notes: vec![NoteRow {
                    id: "on1".to_owned(),
                    customer_id: customer.id,
                    order_id: Some(order),
                    channel: "phone".to_owned(),
                    occurred_at: 1_700_000_000_000,
                    body: body.to_owned(),
                    status: "active".to_owned(),
                    version: 1,
                    created_by: "u1".to_owned(),
                    created_at: 1_700_000_000_000,
                    updated_at: 1_700_000_000_000,
                    can_change: true,
                }],
                history: Vec::new(),
                can_create: true,
            })
        })
    }
}

#[test]
fn customer_record_switches_org_while_timeline_pending_denies_stale_and_clears_previous() {
    let gate = Arc::new(AckGate::default());
    let state = Arc::new(Mutex::new(OrgSwitchState {
        active: "org1".to_owned(),
        timeline_calls: Vec::new(),
        order_note_calls: Vec::new(),
        switch_calls: Vec::new(),
    }));
    let org_port: Arc<dyn CustomerPort> = Arc::new(OrgSwitchPort {
        state: state.clone(),
        gate: gate.clone(),
    });
    let mut dom = VirtualDom::new_with_props(
        customer_record_root,
        RootProps {
            port: Port(org_port),
            holding_slug: "acme".to_owned(),
            id: "c1".to_owned(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump_live(&mut dom, &mut tree);
    let pending = tree.text_of(0);
    assert!(pending.contains("Loading…"), "{pending}");
    assert!(pending.contains("Current organization"), "{pending}");
    assert!(pending.contains("Beta Org"), "{pending}");
    assert!(!pending.contains("Stale Alpha Customer"), "{pending}");
    assert!(!pending.contains("Old-org timeline"), "{pending}");
    assert!(!pending.contains("Beta Customer"), "{pending}");
    click_live(&mut dom, &tree, "Beta Org");
    pump_live(&mut dom, &mut tree);
    let switched = tree.text_of(0);
    assert!(switched.contains("Beta Customer"), "{switched}");
    assert!(switched.contains("New-org timeline"), "{switched}");
    assert!(!switched.contains("Stale Alpha Customer"), "{switched}");
    assert!(!switched.contains("Old-org timeline"), "{switched}");
    assert!(!switched.contains("ALPHA-1"), "{switched}");
    assert!(!switched.contains("Alpha-only note"), "{switched}");
    let mut seen = Rendered::default();
    gate.release();
    pump_collect(&mut dom, &mut tree, &mut seen);
    let shown = tree.text_of(0);
    assert!(shown.contains("Beta Customer"), "{shown}");
    assert!(shown.contains("New-org timeline"), "{shown}");
    assert!(shown.contains("Beta-only note"), "{shown}");
    assert!(!shown.contains("Stale Alpha Customer"), "{shown}");
    assert!(!shown.contains("Old-org timeline"), "{shown}");
    assert!(!shown.contains("ALPHA-1"), "{shown}");
    assert!(!shown.contains("Alpha-only note"), "{shown}");
    assert!(
        !seen.has("Stale Alpha Customer"),
        "{:?}",
        seen.short_texts()
    );
    assert!(!seen.has("Old-org timeline"), "{:?}", seen.short_texts());
    let locked = state.lock().unwrap();
    assert!(
        !locked.switch_calls.is_empty()
            && locked.switch_calls.iter().all(|org| org == "org2"),
        "{:?}",
        locked.switch_calls
    );
    assert_eq!(
        locked.timeline_calls.first().map(|(_, org)| org.as_str()),
        Some("org1")
    );
    assert!(
        locked
            .timeline_calls
            .iter()
            .all(|(id, _)| id == "c1"),
        "{:?}",
        locked.timeline_calls
    );
    assert!(
        locked.timeline_calls.iter().any(|(_, org)| org == "org2"),
        "{:?}",
        locked.timeline_calls
    );
}

#[test]
fn doc_record_order_notes_switch_org_same_order_clears_old_and_reads_new_scope() {
    let state = Arc::new(Mutex::new(OrgSwitchState {
        active: "org1".to_owned(),
        timeline_calls: Vec::new(),
        order_note_calls: Vec::new(),
        switch_calls: Vec::new(),
    }));
    let org_port: Arc<dyn CustomerPort> = Arc::new(OrgSwitchPort {
        state: state.clone(),
        gate: Arc::new(AckGate::default()),
    });
    let mut dom = VirtualDom::new_with_props(
        doc_record_root,
        RootProps {
            port: Port(org_port),
            holding_slug: "acme".to_owned(),
            id: "b1".to_owned(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("Order contact notes"), "{shown}");
    assert!(shown.contains("Alpha-only order note"), "{shown}");
    assert!(!shown.contains("Beta-only order note"), "{shown}");
    {
        let locked = state.lock().unwrap();
        assert!(
            !locked.order_note_calls.is_empty()
                && locked
                    .order_note_calls
                    .iter()
                    .all(|(order, org)| order == "o1" && org == "org1"),
            "{:?}",
            locked.order_note_calls
        );
    }
    click_live(&mut dom, &tree, "Beta Org");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("Order contact notes"), "{shown}");
    assert!(shown.contains("Beta-only order note"), "{shown}");
    assert!(!shown.contains("Alpha-only order note"), "{shown}");
    assert!(!shown.contains("Alpha-only note"), "{shown}");
    let locked = state.lock().unwrap();
    assert!(
        !locked.switch_calls.is_empty()
            && locked.switch_calls.iter().all(|org| org == "org2"),
        "{:?}",
        locked.switch_calls
    );
    assert!(
        locked
            .order_note_calls
            .iter()
            .all(|(order, _)| order == "o1"),
        "{:?}",
        locked.order_note_calls
    );
    assert_eq!(
        locked.order_note_calls.first().map(|(_, org)| org.as_str()),
        Some("org1")
    );
    assert!(
        locked
            .order_note_calls
            .iter()
            .any(|(order, org)| order == "o1" && org == "org2"),
        "{:?}",
        locked.order_note_calls
    );
}

#[test]
fn doc_record_support_pending_unavailable_locks_note_and_retries_same_key() {
    let mut fake = Fake::sample();
    fake.support_gate = Arc::new(AckGate::default());
    fake.support_error = Some(CustomerError::Unavailable(
        "Support outcome unknown".to_owned(),
    ));
    let keys = fake.support_keys.clone();
    let gate = fake.support_gate.clone();
    let mut dom = VirtualDom::new_with_props(doc_record_root, props(fake, "b1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump_live(&mut dom, &mut tree);
    assert!(tree.text_of(0).contains("Request support"), "{}", tree.text_of(0));
    assert!(!support_note_disabled(&tree));
    input_live(&mut dom, &tree, "Please check this invoice");
    pump_live(&mut dom, &mut tree);
    assert_eq!(support_note_value(&tree).as_deref(), Some("Please check this invoice"));
    assert!(!tree.button_disabled("Request support"));
    click_live(&mut dom, &tree, "Request support");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("Sending support request…"), "{shown}");
    assert!(shown.contains("Sending…"), "{shown}");
    assert!(support_note_disabled(&tree), "{shown}");
    assert_eq!(keys.lock().unwrap().len(), 1);
    assert!(keys.lock().unwrap()[0].starts_with("sup-"), "{:?}", keys.lock().unwrap());
    click_live(&mut dom, &tree, "Sending…");
    click_live(&mut dom, &tree, "Sending…");
    pump_live(&mut dom, &mut tree);
    assert_eq!(keys.lock().unwrap().len(), 1);
    gate.release();
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("Support outcome unknown"), "{shown}");
    assert!(shown.contains("Try again"), "{shown}");
    assert!(!shown.contains("Refresh document"), "{shown}");
    assert!(!shown.contains("Request support"), "{shown}");
    assert!(support_note_disabled(&tree), "{shown}");
    assert_eq!(support_note_value(&tree).as_deref(), Some("Please check this invoice"));
    click_live(&mut dom, &tree, "Try again");
    click_live(&mut dom, &tree, "Try again");
    pump_live(&mut dom, &mut tree);
    let seen = keys.lock().unwrap().clone();
    assert!(seen.len() >= 2, "{seen:?}");
    assert!(seen.iter().all(|key| key == &seen[0]), "{seen:?}");
    assert!(tree.text_of(0).contains("Support outcome unknown"), "{}", tree.text_of(0));
}

#[test]
fn doc_record_support_note_edit_after_rejection_returns_to_ready_without_resend() {
    let mut fake = Fake::sample();
    fake.support_error = Some(CustomerError::Invalid(
        "Stale document version".to_owned(),
    ));
    let keys = fake.support_keys.clone();
    let notes = fake.support_notes.clone();
    let mut dom = VirtualDom::new_with_props(doc_record_root, props(fake, "b1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump_live(&mut dom, &mut tree);
    input_live(&mut dom, &tree, "Please check this invoice");
    pump_live(&mut dom, &mut tree);
    click_live(&mut dom, &tree, "Request support");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("Stale document version"), "{shown}");
    assert!(shown.contains("Refresh document"), "{shown}");
    assert!(!shown.contains("Try again"), "{shown}");
    assert!(!shown.contains("Request support"), "{shown}");
    assert!(!support_note_disabled(&tree), "{shown}");
    assert_eq!(support_note_value(&tree).as_deref(), Some("Please check this invoice"));
    assert_eq!(keys.lock().unwrap().len(), 1);
    assert!(keys.lock().unwrap()[0].starts_with("sup-"), "{:?}", keys.lock().unwrap());
    input_live(&mut dom, &tree, "Please check this invoice today");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(!shown.contains("Stale document version"), "{shown}");
    assert!(!shown.contains("Refresh document"), "{shown}");
    assert!(shown.contains("Request support"), "{shown}");
    assert!(!tree.button_disabled("Request support"), "{shown}");
    assert!(!support_note_disabled(&tree), "{shown}");
    assert_eq!(
        support_note_value(&tree).as_deref(),
        Some("Please check this invoice today")
    );
    assert_eq!(keys.lock().unwrap().len(), 1, "{:?}", keys.lock().unwrap());
    click_live(&mut dom, &tree, "Request support");
    pump_live(&mut dom, &mut tree);
    let seen_keys = keys.lock().unwrap().clone();
    assert_eq!(seen_keys.len(), 2, "{seen_keys:?}");
    assert_ne!(seen_keys[1], seen_keys[0], "{seen_keys:?}");
    assert_eq!(
        notes.lock().unwrap().clone(),
        vec![
            "Please check this invoice".to_owned(),
            "Please check this invoice today".to_owned(),
        ]
    );
    assert!(tree.text_of(0).contains("Refresh document"), "{}", tree.text_of(0));
}

struct FlipPort {
    docs: Vec<Doc>,
    denied: Arc<AtomicBool>,
    calls: Arc<Mutex<Vec<String>>>,
    acked: Arc<Mutex<Vec<String>>>,
    supported: Arc<Mutex<Vec<(String, String)>>>,
}

fn flip_doc(id: &str, number: &str, due: &str, currency: &str, shared: usize, order: &str) -> Doc {
    Doc {
        id: id.to_owned(),
        number: number.to_owned(),
        kind: "invoice".to_owned(),
        state: "fulfilled".to_owned(),
        due_date: due.to_owned(),
        currency: currency.to_owned(),
        shared_files: shared,
        binding_version: 1,
        order_id: order.to_owned(),
        fulfillments: Vec::new(),
        pending_refunds: Vec::new(),
        actions: Vec::new(),
    }
}

impl CustomerPort for FlipPort {
    fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
        Box::pin(async move {
            Ok(CustomerPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_customer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TimelinePage>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_customer_page<'a>(
        &'a self,
        _id: &'a str,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, Option<TimelineDetail>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
        let docs = self.docs.clone();
        Box::pin(async move { Ok(DocPage { items: docs }) })
    }

    fn get_doc<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        self.calls.lock().unwrap().push(id.to_owned());
        let denied = id == "b2" && self.denied.load(Ordering::SeqCst);
        let found = self.docs.iter().find(|doc| doc.id == id).cloned();
        Box::pin(async move {
            if denied {
                Err(CustomerError::Unauthorized)
            } else {
                Ok(found)
            }
        })
    }

    fn acknowledge_delivery<'a>(&'a self, doc: &'a Doc, key: &'a str) -> Fut<'a, AckOutcome> {
        let binding = doc.id.clone();
        let order = doc.order_id.clone();
        self.acked.lock().unwrap().push(binding.clone());
        let _ = key;
        Box::pin(async move {
            Ok(AckOutcome {
                id: "ack-1".to_owned(),
                binding_id: binding,
                order_id: order,
                action: "acknowledge_delivery".to_owned(),
                status: "recorded".to_owned(),
                created_at: 1,
            })
        })
    }

    fn request_support<'a>(
        &'a self,
        doc: &'a Doc,
        note: &'a str,
        key: &'a str,
    ) -> Fut<'a, AckOutcome> {
        let binding = doc.id.clone();
        let order = doc.order_id.clone();
        self.supported
            .lock()
            .unwrap()
            .push((binding.clone(), note.to_owned()));
        let _ = key;
        Box::pin(async move {
            Ok(AckOutcome {
                id: "sup-1".to_owned(),
                binding_id: binding,
                order_id: order,
                action: "request_support".to_owned(),
                status: "recorded".to_owned(),
                created_at: 1,
            })
        })
    }

    fn list_organizations<'a>(&'a self) -> Fut<'a, OrgList> {
        Box::pin(async move {
            Ok(OrgList {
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
            })
        })
    }

    fn active_organization(&self) -> Option<String> {
        Some("org1".to_owned())
    }

    fn list_quick_access<'a>(&'a self) -> Fut<'a, QuickAccess> {
        Box::pin(async move {
            Ok(QuickAccess {
                pinned_ids: Vec::new(),
                version: 1,
            })
        })
    }
}

#[test]
fn doc_detail_denied_after_success_hides_previous_and_recovers() {
    let denied = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let acked = Arc::new(Mutex::new(Vec::new()));
    let supported = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn CustomerPort> = Arc::new(FlipPort {
        docs: vec![
            flip_doc("b1", "INV-9", "2026-01-15", "THB", 2, "o1"),
            flip_doc("b2", "INV-10", "2026-02-20", "USD", 5, "o2"),
        ],
        denied: denied.clone(),
        calls: calls.clone(),
        acked: acked.clone(),
        supported: supported.clone(),
    });
    let mut dom = VirtualDom::new_with_props(
        doc_list_root,
        RootProps {
            port: Port(port),
            holding_slug: "acme".to_owned(),
            id: String::new(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump_live(&mut dom, &mut tree);
    click_live(&mut dom, &tree, "INV-9");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("THB"), "{shown}");
    assert!(shown.contains("Shared files"), "{shown}");
    assert!(shown.contains("Acknowledge delivery"), "{shown}");
    assert!(shown.contains("Request support"), "{shown}");
    input_live(&mut dom, &tree, "Please check INV-9");
    pump_live(&mut dom, &mut tree);
    assert_eq!(
        support_note_value(&tree).as_deref(),
        Some("Please check INV-9")
    );
    denied.store(true, Ordering::SeqCst);
    click_live(&mut dom, &tree, "INV-10");
    let mut seen = Rendered::default();
    pump_collect(&mut dom, &mut tree, &mut seen);
    let shown = tree.text_of(0);
    assert!(shown.contains("Sign-in required"), "{shown}");
    assert!(shown.contains("session has expired"), "{shown}");
    assert!(!shown.contains("THB"), "{shown}");
    assert!(!shown.contains("Shared files"), "{shown}");
    assert!(!shown.contains("Acknowledge delivery"), "{shown}");
    assert!(!shown.contains("Request support"), "{shown}");
    assert!(!seen.has("THB"), "{:?}", seen.short_texts());
    assert!(
        acked.lock().unwrap().is_empty(),
        "{:?}",
        acked.lock().unwrap()
    );
    assert!(
        supported.lock().unwrap().is_empty(),
        "{:?}",
        supported.lock().unwrap()
    );
    denied.store(false, Ordering::SeqCst);
    click_live(&mut dom, &tree, "Try again");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("USD"), "{shown}");
    assert!(shown.contains("Acknowledge delivery"), "{shown}");
    assert!(shown.contains("Request support"), "{shown}");
    assert!(!shown.contains("THB"), "{shown}");
    assert!(!shown.contains("Sign-in required"), "{shown}");
    assert!(matches!(
        support_note_value(&tree).as_deref(),
        None | Some("")
    ));
    assert!(
        acked.lock().unwrap().is_empty(),
        "{:?}",
        acked.lock().unwrap()
    );
    assert!(
        supported.lock().unwrap().is_empty(),
        "{:?}",
        supported.lock().unwrap()
    );
    let seen_calls = calls.lock().unwrap().clone();
    assert_eq!(seen_calls.first().map(String::as_str), Some("b1"), "{seen_calls:?}");
    assert!(
        seen_calls.iter().filter(|id| id.as_str() == "b2").count() >= 2,
        "{seen_calls:?}"
    );
    assert!(
        seen_calls.iter().all(|id| id == "b1" || id == "b2"),
        "{seen_calls:?}"
    );
}

#[test]
fn ticket_create_submit_shows_receipt() {
    let fake = Fake::sample();
    let keys = fake.support_keys.clone();
    let notes = fake.support_notes.clone();
    let mut dom = VirtualDom::new_with_props(ticket_create_root, props(fake, ""));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump_live(&mut dom, &mut tree);
    assert!(
        tree.text_of(0).contains("New support request"),
        "{}",
        tree.text_of(0)
    );
    assert!(keys.lock().unwrap().is_empty());
    click_live(&mut dom, &tree, "New support request");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("Document this ticket is about"), "{shown}");
    assert!(shown.contains("INV-9"), "{shown}");
    assert!(shown.contains("What do you need help with?"), "{shown}");
    assert!(tree.button_disabled("Request support"), "{shown}");
    click_live(&mut dom, &tree, "INV-9");
    pump_live(&mut dom, &mut tree);
    create_input_live(&mut dom, &tree, "Please check this invoice");
    pump_live(&mut dom, &mut tree);
    assert_eq!(
        tree.field_attr("textarea", "tkt-create-note", "value")
            .as_deref(),
        Some("Please check this invoice")
    );
    assert!(
        !tree.button_disabled("Request support"),
        "{}",
        tree.text_of(0)
    );
    assert!(
        keys.lock().unwrap().is_empty(),
        "{:?}",
        keys.lock().unwrap()
    );
    click_live(&mut dom, &tree, "Request support");
    pump_live(&mut dom, &mut tree);
    let shown = tree.text_of(0);
    assert!(shown.contains("Support request sup-1"), "{shown}");
    assert!(shown.contains("was recorded on 1970-01-01"), "{shown}");
    assert!(shown.contains("Open the document to view replies."), "{shown}");
    assert!(shown.contains("Create another"), "{shown}");
    assert!(!shown.contains("Document this ticket is about"), "{shown}");
    assert!(!shown.contains("Request support"), "{shown}");
    assert_eq!(
        notes.lock().unwrap().clone(),
        vec!["Please check this invoice".to_owned()]
    );
    let seen = keys.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(seen[0].starts_with("sup-"), "{seen:?}");
    pump_live(&mut dom, &mut tree);
    assert_eq!(keys.lock().unwrap().len(), 1);
}
