use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_portal_product_ui::port::{
    BindingScope, Fulfillment, Fut, PortalError, PortalPage, PortalPort, PortalRecord,
    PurchaseControls, QuickAccess, RecordAction, SharedFile, Thread, ThreadResponse, TicketItem,
    TicketProjection, TicketResponse,
};
use erpx_portal_product_ui::screens::{
    EnrollForm, EnrollNotice, PortalHome, TicketList, TicketRecord,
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
struct Fake {
    page: PortalPage,
    scope: Option<BindingScope>,
    threads: Option<Vec<Thread>>,
    quick: QuickAccess,
    tickets: TicketProjection,
    fail: Option<PortalError>,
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
            fail: None,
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
            fail: None,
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
        let found = self.tickets.items.iter().find(|item| item.id == id).cloned();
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
