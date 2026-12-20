use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::Transport as _;
use erpx_customer_product_ui::{
    BookingPanel, BookingPort, CustomerDuplicates, CustomerHomeWithPorts, CustomerList,
    CustomerNotes, CustomerPort, CustomerPublicRoute, CustomerRecord, CustomerRouteUnavailable,
    DocList, DocRecord, DupReview, HomePorts, HttpBookingPort, HttpCustomerPort,
    HttpLegalPortalPort, HttpPublicFormPort, LegalEnrollForm, LegalPortalHome,
    LegalPortalHomePreselected, LegalPortalPort, PortalEnrollForm, PortalEnrollPort,
    PublicCustomerForm, PublicFormConfig, PublicFormPort, PublicRoute, PublicRouteError,
    TicketList, TicketPort, TicketRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn CustomerPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct Tickets(Arc<dyn TicketPort>);

impl PartialEq for Tickets {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct Booking(Arc<dyn BookingPort>);

impl PartialEq for Booking {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct Legal(Arc<dyn LegalPortalPort>);

impl PartialEq for Legal {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct Forms(Arc<dyn PublicFormPort>);

impl PartialEq for Forms {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct Portal(Arc<dyn PortalEnrollPort>);

impl PartialEq for Portal {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Customers,
    Customer,
    Notes,
    Documents,
    Document,
    Duplicates,
    DuplicateReview,
    Tickets,
    Ticket,
    Booking,
    ContactForm,
    PortalEnroll,
    LegalPortal,
    LegalShare,
    LegalEnroll,
}

impl Screen {
    fn all() -> [Screen; 16] {
        [
            Screen::Home,
            Screen::Customers,
            Screen::Customer,
            Screen::Notes,
            Screen::Documents,
            Screen::Document,
            Screen::Duplicates,
            Screen::DuplicateReview,
            Screen::Tickets,
            Screen::Ticket,
            Screen::Booking,
            Screen::ContactForm,
            Screen::PortalEnroll,
            Screen::LegalPortal,
            Screen::LegalShare,
            Screen::LegalEnroll,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "cus-home",
            Screen::Customers => "cus-customers",
            Screen::Customer => "cus-customer",
            Screen::Notes => "cus-notes",
            Screen::Documents => "cus-documents",
            Screen::Document => "cus-document",
            Screen::Duplicates => "cus-duplicates",
            Screen::DuplicateReview => "cus-duplicate-review",
            Screen::Tickets => "cus-tickets",
            Screen::Ticket => "cus-ticket",
            Screen::Booking => "cus-booking",
            Screen::ContactForm => "cus-contact-form",
            Screen::PortalEnroll => "cus-portal-enroll",
            Screen::LegalPortal => "cus-legal-portal",
            Screen::LegalShare => "cus-legal-share",
            Screen::LegalEnroll => "cus-legal-enroll",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Customers => "Customers",
            Screen::Customer => "Customer record",
            Screen::Notes => "Contact notes",
            Screen::Documents => "Documents",
            Screen::Document => "Document record",
            Screen::Duplicates => "Duplicates",
            Screen::DuplicateReview => "Duplicate review",
            Screen::Tickets => "Support tickets",
            Screen::Ticket => "Support ticket",
            Screen::Booking => "Book a stay",
            Screen::ContactForm => "Contact form",
            Screen::PortalEnroll => "Portal enrolment",
            Screen::LegalPortal => "Legal portal",
            Screen::LegalShare => "Legal share",
            Screen::LegalEnroll => "Legal enrolment",
        }
    }

    fn customer_lookup(self) -> bool {
        matches!(self, Screen::Customer)
    }

    fn notes_lookup(self) -> bool {
        matches!(self, Screen::Notes)
    }

    fn doc_lookup(self) -> bool {
        matches!(self, Screen::Document)
    }

    fn ticket_lookup(self) -> bool {
        matches!(self, Screen::Ticket)
    }

    fn booking_lookup(self) -> bool {
        matches!(self, Screen::Booking)
    }

    fn form_lookup(self) -> bool {
        matches!(self, Screen::ContactForm)
    }

    fn enroll_lookup(self) -> bool {
        matches!(self, Screen::LegalEnroll)
    }

    fn duplicate_lookup(self) -> bool {
        matches!(self, Screen::DuplicateReview)
    }

    fn portal_lookup(self) -> bool {
        matches!(self, Screen::PortalEnroll)
    }

    fn share_lookup(self) -> bool {
        matches!(self, Screen::LegalShare)
    }

    fn portal_surface(self) -> bool {
        matches!(
            self,
            Screen::Home
                | Screen::Documents
                | Screen::Document
                | Screen::Tickets
                | Screen::Ticket
        )
    }
}

fn lookup_ready(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= 200
        && !trimmed.chars().any(char::is_control)
}

fn token_ready(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= 8000
        && !trimmed.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Public(PublicRoute),
    Unavailable,
}

fn strip_base(raw: &str) -> &str {
    for base in ["/dom", "/blitz"] {
        if let Some(rest) = raw.strip_prefix(base) {
            if rest.is_empty() {
                return "/";
            }
            if rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#') {
                return rest;
            }
        }
    }
    raw
}

pub(crate) fn ticket_entry_path(path: &str) -> bool {
    path.starts_with("/dom/customer-portal/")
        && matches!(PublicRoute::parse(strip_base(path)), Ok(PublicRoute::TicketList { .. }))
}

fn entry_for(stand: &crate::select::Stand, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    match PublicRoute::parse(strip_base(&raw)) {
        Ok(route) if route.scoped_to(&stand.slug) => Entry::Public(route),
        Ok(_) => Entry::Unavailable,
        Err(PublicRouteError::UnknownRoute) => Entry::Nav,
        Err(_) => Entry::Unavailable,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Gate {
    Open(erpx_client::Context),
    Portal,
    SignInRequired,
}

fn gate(context: Option<erpx_client::Context>, portal: bool) -> Gate {
    match context {
        Some(context) => Gate::Open(context),
        None if portal => Gate::Portal,
        None => Gate::SignInRequired,
    }
}

fn portal_open(slug: &str, status: Option<u16>) -> bool {
    erpx_client::slug(slug) && matches!(status, Some(200..300))
}

fn portal_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| {
            ![
                "x-erpx-context-company",
                "x-erpx-context-assignment",
                "x-erpx-context-revision",
                "x-erpx-context-assignment-version",
                "x-erpx-workspace-branch",
                "x-erpx-workspace-department",
            ]
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect();
    if !out.iter().any(|(name, _)| name.eq_ignore_ascii_case("accept")) {
        out.push(("accept".to_owned(), "application/json".to_owned()));
    }
    out
}

fn portal_session_valid(base: &str, slug: &str, headers: &[(String, String)]) -> bool {
    if !erpx_client::slug(slug) {
        return false;
    }
    let transport = erpx_ui::live_transport();
    let url = format!(
        "{}/api/v1/holdings/{}/customer-portal",
        base.trim_end_matches('/'),
        erpx_client::wire::escape(slug)
    );
    let status = transport
        .get(&url, &portal_headers(headers))
        .ok()
        .map(|reply| reply.status);
    portal_open(slug, status)
}

#[cfg(target_arch = "wasm32")]
fn company_selector() -> Option<String> {
    crate::select::stored_company_selector()
}

#[cfg(not(target_arch = "wasm32"))]
fn company_selector() -> Option<String> {
    None
}

fn live_context(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    fallback: Option<erpx_client::Context>,
) -> (Option<erpx_client::Context>, Option<String>) {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    let user_id = inbox
        .work_context()
        .and_then(|work| work.user_id().map(str::to_owned));
    (inbox.context().cloned().or(fallback), user_id)
}

#[component]
fn HomeView(port: Port, slug: String, booking: Option<Booking>) -> Element {
    let mut ports = HomePorts::none();
    if let Some(booking) = booking {
        ports = ports.with_booking(booking.0);
    }
    CustomerHomeWithPorts(port.0, ports, slug)
}

#[component]
fn CustomersView(port: Port, slug: String) -> Element {
    CustomerList(port.0, slug)
}

#[component]
fn CustomerView(port: Port, slug: String, id: String) -> Element {
    CustomerRecord(port.0, slug, id)
}

#[component]
fn NotesView(port: Port, customer_id: String) -> Element {
    CustomerNotes(port.0, customer_id)
}

#[component]
fn DocumentsView(port: Port, slug: String) -> Element {
    DocList(port.0, slug)
}

#[component]
fn DocumentView(port: Port, slug: String, id: String) -> Element {
    DocRecord(port.0, slug, id)
}

#[component]
fn TicketsView(port: Tickets, slug: String) -> Element {
    TicketList(port.0, slug)
}

#[component]
fn TicketView(port: Tickets, slug: String, id: String) -> Element {
    TicketRecord(port.0, slug, id)
}

#[component]
fn BookingView(port: Booking, slug: String, property_id: Option<String>) -> Element {
    BookingPanel(port.0, slug, property_id)
}

#[component]
fn FormView(port: Forms, config: PublicFormConfig) -> Element {
    PublicCustomerForm(port.0, config)
}

#[component]
fn LegalView(port: Legal, slug: String) -> Element {
    LegalPortalHome(port.0, slug)
}

#[component]
fn EnrollView(port: Legal, token: String) -> Element {
    LegalEnrollForm(port.0, token)
}

#[component]
fn DuplicatesView(port: Port, slug: String) -> Element {
    CustomerDuplicates(port.0, slug)
}

#[component]
fn DuplicateReviewView(port: Port, id: String, on_refresh: Callback<()>) -> Element {
    DupReview(port.0, id, on_refresh)
}

#[component]
fn PortalView(port: Portal, token: String) -> Element {
    PortalEnrollForm(port.0, token)
}

#[component]
fn LegalShareView(port: Legal, slug: String, share: Option<String>) -> Element {
    LegalPortalHomePreselected(port.0, slug, share)
}

#[component]
fn LookupPanel(
    heading: &'static str,
    field_label: &'static str,
    button: &'static str,
    field_id: &'static str,
    value: String,
    ready: bool,
    secret: bool,
    oninput: Callback<String>,
    onsubmit: Callback<()>,
) -> Element {
    let enter = onsubmit.clone();
    rsx! {
        div { class: "cus-root",
            section { class: "cus-card", aria_label: "{heading} lookup",
                h2 { class: "cus-h2", "{heading}" }
                label { class: "cus-support-label", r#for: "{field_id}",
                    "{field_label}"
                    input {
                        id: "{field_id}",
                        class: "cus-input",
                        type: if secret { "password" } else { "text" },
                        value: "{value}",
                        placeholder: "{field_label}",
                        aria_label: "{field_label}",
                        autocomplete: "off",
                        oninput: move |evt| oninput.call(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                enter.call(());
                            }
                        },
                    }
                }
                button {
                    class: "cus-btn",
                    type: "button",
                    disabled: !ready,
                    onclick: move |_| onsubmit.call(()),
                    "{button}"
                }
            }
        }
    }
}

#[component]
pub fn CustomerStandalone() -> Element {
    let stand = crate::select::stand("CUSTOMER");
    let fallback = crate::select::context("CUSTOMER");
    let entry = entry_for(&stand, raw_route(&stand));
    let nav_entry = matches!(&entry, Entry::Nav);
    let boot_base = stand.base.clone();
    let boot_slug = stand.slug.clone();
    let boot_headers = stand.headers.clone();
    let decided = use_signal(move || {
        let (staff, held_user) = live_context(&boot_base, &boot_slug, &boot_headers, fallback);
        let portal = staff.is_none()
            && nav_entry
            && portal_session_valid(&boot_base, &boot_slug, &boot_headers);
        (gate(staff, portal), held_user)
    });
    let (decided_value, held_user) = decided.read().clone();
    let opened = match &decided_value {
        Gate::Open(context) => Some(context.clone()),
        Gate::Portal | Gate::SignInRequired => None,
    };
    let portal_only = matches!(&decided_value, Gate::Portal);
    if matches!(&entry, Entry::Nav) && matches!(&decided_value, Gate::SignInRequired) {
        return rsx! {
            div { class: "cus-root",
                section { class: "cus-card", aria_label: "Customer sign in required",
                    h2 { class: "cus-h2", "Sign in required" }
                    p { class: "cus-muted", "Sign in and choose a company workspace to open Customer." }
                }
            }
        };
    }
    let mut http = HttpCustomerPort::new(
        stand.base.clone(),
        stand.slug.clone(),
        stand.headers.clone(),
        erpx_ui::live_transport(),
    );
    if let Some(context) = opened {
        http = http.with_context(context);
    }
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn CustomerPort> = Arc::new(http);
    let slug = stand.slug.clone();
    let mut screen = use_signal(|| Screen::Home);
    let customer_text = use_signal(String::new);
    let customer_id = use_signal(|| None::<String>);
    let notes_text = use_signal(String::new);
    let notes_id = use_signal(|| None::<String>);
    let doc_text = use_signal(String::new);
    let doc_id = use_signal(|| None::<String>);
    let ticket_text = use_signal(String::new);
    let ticket_id = use_signal(|| None::<String>);
    let property_text = use_signal(String::new);
    let property_id = use_signal(|| None::<String>);
    let form_text = use_signal(String::new);
    let form_id = use_signal(|| None::<String>);
    let token_text = use_signal(String::new);
    let token = use_signal(|| None::<String>);
    let dup_text = use_signal(String::new);
    let dup_id = use_signal(|| None::<String>);
    let dup_epoch = use_signal(|| 0u32);
    let portal_text = use_signal(String::new);
    let portal_token = use_signal(|| None::<String>);
    let share_text = use_signal(String::new);
    let share_id = use_signal(|| None::<String>);
    let tickets_source = port.clone();
    let tickets_memo = use_signal(move || tickets_source.ticket_port());
    let legal_source = port.clone();
    let legal_memo = use_signal(move || legal_source.legal_port());
    let forms_source = port.clone();
    let forms_memo = use_signal(move || forms_source.form_port());
    let portal_source = port.clone();
    let portal_memo = use_signal(move || portal_source.portal_enroll_port());
    let booking_source = port.clone();
    let booking_stand = crate::select::Stand {
        slug: stand.slug.clone(),
        base: stand.base.clone(),
        headers: stand.headers.clone(),
    };
    let booking_slug = slug.clone();
    let booking_memo = use_signal(move || {
        booking_port(&booking_stand, &booking_slug).or_else(|| booking_source.booking_port())
    });
    let enroll_stand = crate::select::Stand {
        slug: stand.slug.clone(),
        base: stand.base.clone(),
        headers: stand.headers.clone(),
    };
    let enroll_memo = use_signal(move || enroll_port(&enroll_stand));
    let raw_active = *screen.read();
    let active = if portal_only && !raw_active.portal_surface() {
        Screen::Home
    } else {
        raw_active
    };
    let customer_value = customer_text.read().clone();
    let open_customer = customer_id.read().clone();
    let notes_value = notes_text.read().clone();
    let open_notes = notes_id.read().clone();
    let doc_value = doc_text.read().clone();
    let open_doc = doc_id.read().clone();
    let ticket_value = ticket_text.read().clone();
    let open_ticket = ticket_id.read().clone();
    let property_value = property_text.read().clone();
    let open_property = property_id.read().clone();
    let form_value = form_text.read().clone();
    let open_form = form_id.read().clone();
    let token_value = token_text.read().clone();
    let open_token = token.read().clone();
    let dup_value = dup_text.read().clone();
    let open_dup = dup_id.read().clone();
    let dup_epoch_value = *dup_epoch.read();
    let portal_value_text = portal_text.read().clone();
    let open_portal = portal_token.read().clone();
    let share_value = share_text.read().clone();
    let open_share = share_id.read().clone();
    let tickets_value = tickets_memo.read().clone();
    let legal_value = legal_memo.read().clone();
    let forms_value = forms_memo.read().clone();
    let portal_value = portal_memo.read().clone();
    let booking_value = booking_memo.read().clone();
    let enroll_value = enroll_memo.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home if portal_only => rsx! {
            section { class: "cus-card",
                h2 { class: "cus-h2", "Customer home" }
                DocumentsView { port: view.clone(), slug: slug.clone() }
                if let Some(tickets) = &tickets_value {
                    TicketsView { port: Tickets(tickets.clone()), slug: slug.clone() }
                }
            }
        },
        Screen::Home => rsx! {
            div { key: "{Screen::Home.key()}",
                HomeView {
                    port: view.clone(),
                    slug: slug.clone(),
                    booking: booking_value.clone().map(Booking),
                }
            }
        },
        Screen::Customers => rsx! {
            div { key: "{Screen::Customers.key()}",
                CustomersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Customer => {
            if let Some(id) = &open_customer {
                rsx! {
                    div { key: "cus-customer-{id}",
                        CustomerView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Notes => {
            if let Some(id) = &open_notes {
                rsx! {
                    div { key: "cus-notes-{id}",
                        NotesView { port: view.clone(), customer_id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Documents => rsx! {
            div { key: "{Screen::Documents.key()}",
                DocumentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Document => {
            if let Some(id) = &open_doc {
                rsx! {
                    div { key: "cus-document-{id}",
                        DocumentView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Duplicates => rsx! {
            div { key: "{Screen::Duplicates.key()}",
                DuplicatesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::DuplicateReview => {
            if let Some(id) = &open_dup {
                rsx! {
                    div { key: "cus-duplicate-review-{id}-{dup_epoch_value}",
                        DuplicateReviewView {
                            port: view.clone(),
                            id: id.clone(),
                            on_refresh: Callback::new(move |_: ()| {
                                let mut epoch = dup_epoch;
                                let next = epoch.read().wrapping_add(1);
                                epoch.set(next);
                            }),
                        }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Tickets => {
            if let Some(tickets) = &tickets_value {
                rsx! {
                    div { key: "{Screen::Tickets.key()}",
                        TicketsView { port: Tickets(tickets.clone()), slug: slug.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Ticket => {
            if let (Some(id), Some(tickets)) = (&open_ticket, &tickets_value) {
                rsx! {
                    div { key: "cus-ticket-{id}",
                        TicketView {
                            port: Tickets(tickets.clone()),
                            slug: slug.clone(),
                            id: id.clone(),
                        }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Booking => {
            if let Some(booking) = &booking_value {
                rsx! {
                    div { key: "{Screen::Booking.key()}",
                        BookingView {
                            port: Booking(booking.clone()),
                            slug: slug.clone(),
                            property_id: open_property.clone(),
                        }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::ContactForm => {
            if let (Some(id), Some(forms)) = (&open_form, &forms_value) {
                if let Some(config) = form_config(&stand, &slug, id) {
                    rsx! {
                        div { key: "cus-contact-form-{id}",
                            FormView { port: Forms(forms.clone()), config }
                        }
                    }
                } else {
                    rsx! {}
                }
            } else {
                rsx! {}
            }
        }
        Screen::PortalEnroll => {
            if let (Some(tok), Some(portal)) = (&open_portal, &portal_value) {
                rsx! {
                    div { key: "{Screen::PortalEnroll.key()}",
                        PortalView { port: Portal(portal.clone()), token: tok.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::LegalPortal => {
            if let Some(legal) = &legal_value {
                rsx! {
                    div { key: "{Screen::LegalPortal.key()}",
                        LegalView { port: Legal(legal.clone()), slug: slug.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::LegalShare => {
            if let Some(legal) = &legal_value {
                rsx! {
                    div { key: "{Screen::LegalShare.key()}",
                        LegalShareView {
                            port: Legal(legal.clone()),
                            slug: slug.clone(),
                            share: open_share.clone(),
                        }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::LegalEnroll => {
            if let Some(tok) = &open_token {
                if let Some(legal) = &enroll_value {
                    rsx! {
                        div { key: "{Screen::LegalEnroll.key()}",
                            EnrollView { port: Legal(legal.clone()), token: tok.clone() }
                        }
                    }
                } else {
                    rsx! {
                        { CustomerRouteUnavailable() }
                    }
                }
            } else {
                rsx! {}
            }
        }
    };
    let tabs: Vec<Screen> = Screen::all()
        .into_iter()
        .filter(|tab| !portal_only || tab.portal_surface())
        .collect();
    match entry {
        Entry::Public(route) => {
            let ports = route_ports(&stand, &port, &route);
            rsx! {
                { CustomerPublicRoute(port, ports, slug, route) }
            }
        }
        Entry::Unavailable => rsx! {
            { CustomerRouteUnavailable() }
        },
        Entry::Nav => rsx! {
            nav { class: "cus-nav", aria_label: "Customer screens",
                ul { class: "cus-nav-list",
                    for tab in tabs {
                        li {
                            button {
                                key: "{tab.key()}",
                                class: if tab == active { "cus-btn" } else { "cus-btn cus-btn-ghost" },
                                type: "button",
                                aria_pressed: if tab == active { "true" } else { "false" },
                                onclick: move |_| screen.set(tab),
                                "{tab.label()}"
                            }
                        }
                    }
                }
            }
            if active.customer_lookup() {
                LookupPanel {
                    heading: "Customer record",
                    field_label: "Customer ID",
                    button: "Open customer",
                    field_id: "cus-lookup-customer",
                    value: customer_value.clone(),
                    ready: lookup_ready(&customer_value),
                    secret: false,
                    oninput: Callback::new(move |value: String| {
                        let mut text = customer_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = customer_text.read().trim().to_owned();
                        if lookup_ready(&query) {
                            let mut opened = customer_id;
                            opened.set(Some(query));
                        }
                    }),
                }
            }
            if active.notes_lookup() {
                LookupPanel {
                    heading: "Contact notes",
                    field_label: "Customer ID",
                    button: "Open notes",
                    field_id: "cus-lookup-notes",
                    value: notes_value.clone(),
                    ready: lookup_ready(&notes_value),
                    secret: false,
                    oninput: Callback::new(move |value: String| {
                        let mut text = notes_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = notes_text.read().trim().to_owned();
                        if lookup_ready(&query) {
                            let mut opened = notes_id;
                            opened.set(Some(query));
                        }
                    }),
                }
            }
            if active.doc_lookup() {
                LookupPanel {
                    heading: "Document record",
                    field_label: "Document ID",
                    button: "Open document",
                    field_id: "cus-lookup-document",
                    value: doc_value.clone(),
                    ready: lookup_ready(&doc_value),
                    secret: false,
                    oninput: Callback::new(move |value: String| {
                        let mut text = doc_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = doc_text.read().trim().to_owned();
                        if lookup_ready(&query) {
                            let mut opened = doc_id;
                            opened.set(Some(query));
                        }
                    }),
                }
            }
            if active.ticket_lookup() {
                LookupPanel {
                    heading: "Support ticket",
                    field_label: "Ticket ID",
                    button: "Open ticket",
                    field_id: "cus-lookup-ticket",
                    value: ticket_value.clone(),
                    ready: lookup_ready(&ticket_value),
                    secret: false,
                    oninput: Callback::new(move |value: String| {
                        let mut text = ticket_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = ticket_text.read().trim().to_owned();
                        if lookup_ready(&query) {
                            let mut opened = ticket_id;
                            opened.set(Some(query));
                        }
                    }),
                }
            }
            if active.booking_lookup() {
                LookupPanel {
                    heading: "Book a stay",
                    field_label: "Property ID (optional)",
                    button: "Open booking",
                    field_id: "cus-lookup-property",
                    value: property_value.clone(),
                    ready: property_value.trim().is_empty() || lookup_ready(&property_value),
                    secret: false,
                    oninput: Callback::new(move |value: String| {
                        let mut text = property_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = property_text.read().trim().to_owned();
                        let mut opened = property_id;
                        if lookup_ready(&query) {
                            opened.set(Some(query));
                        } else if query.is_empty() {
                            opened.set(None);
                        }
                    }),
                }
            }
            if active.form_lookup() {
                LookupPanel {
                    heading: "Contact form",
                    field_label: "Form ID",
                    button: "Open form",
                    field_id: "cus-lookup-form",
                    value: form_value.clone(),
                    ready: lookup_ready(&form_value),
                    secret: false,
                    oninput: Callback::new(move |value: String| {
                        let mut text = form_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = form_text.read().trim().to_owned();
                        if lookup_ready(&query) {
                            let mut opened = form_id;
                            opened.set(Some(query));
                        }
                    }),
                }
            }
            if active.enroll_lookup() {
                LookupPanel {
                    heading: "Legal enrolment",
                    field_label: "Enrolment token",
                    button: "Open enrolment",
                    field_id: "cus-lookup-token",
                    value: token_value.clone(),
                    ready: token_ready(&token_value),
                    secret: true,
                    oninput: Callback::new(move |value: String| {
                        let mut text = token_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = token_text.read().trim().to_owned();
                        if token_ready(&query) {
                            let mut opened = token;
                            opened.set(Some(query));
                        }
                    }),
                }
            }
            if active.duplicate_lookup() {
                LookupPanel {
                    heading: "Duplicate review",
                    field_label: "Review ID",
                    button: "Open review",
                    field_id: "cus-lookup-duplicate",
                    value: dup_value.clone(),
                    ready: lookup_ready(&dup_value),
                    secret: false,
                    oninput: Callback::new(move |value: String| {
                        let mut text = dup_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = dup_text.read().trim().to_owned();
                        if lookup_ready(&query) {
                            let mut opened = dup_id;
                            opened.set(Some(query));
                        }
                    }),
                }
            }
            if active.portal_lookup() {
                LookupPanel {
                    heading: "Portal enrolment",
                    field_label: "Enrolment token",
                    button: "Open enrolment",
                    field_id: "cus-lookup-portal-token",
                    value: portal_value_text.clone(),
                    ready: token_ready(&portal_value_text),
                    secret: true,
                    oninput: Callback::new(move |value: String| {
                        let mut text = portal_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = portal_text.read().trim().to_owned();
                        if token_ready(&query) {
                            let mut opened = portal_token;
                            opened.set(Some(query));
                        }
                    }),
                }
            }
            if active.share_lookup() {
                LookupPanel {
                    heading: "Legal share",
                    field_label: "Share ID (optional)",
                    button: "Open legal share",
                    field_id: "cus-lookup-share",
                    value: share_value.clone(),
                    ready: share_value.trim().is_empty() || lookup_ready(&share_value),
                    secret: false,
                    oninput: Callback::new(move |value: String| {
                        let mut text = share_text;
                        text.set(value);
                    }),
                    onsubmit: Callback::new(move |_: ()| {
                        let query = share_text.read().trim().to_owned();
                        let mut opened = share_id;
                        if lookup_ready(&query) {
                            opened.set(Some(query));
                        } else if query.is_empty() {
                            opened.set(None);
                        }
                    }),
                }
            }
            { body }
        },
    }
}

fn route_ports(
    stand: &crate::select::Stand,
    port: &Arc<dyn CustomerPort>,
    route: &PublicRoute,
) -> HomePorts {
    let mut ports = HomePorts::none();
    match route {
        PublicRoute::BookingCatalog { holding_slug }
        | PublicRoute::BookingProperty { holding_slug, .. }
        | PublicRoute::BookingManage { holding_slug } => {
            if let Some(booking) = booking_port(stand, holding_slug) {
                ports = ports.with_booking(booking);
            }
        }
        PublicRoute::TicketList { .. } => {
            if let Some(tickets) = port.ticket_port() {
                ports = ports.with_tickets(tickets);
            }
        }
        PublicRoute::LegalPortal { .. } | PublicRoute::LegalContinue { .. } => {
            if let Some(legal) = port.legal_port() {
                ports = HomePorts::with_legal(legal);
            }
        }
        PublicRoute::PortalEnroll { .. } => {
            if let Some(enroll) = port.portal_enroll_port() {
                ports = ports.with_portal_enroll(enroll);
            }
        }
        PublicRoute::PublicForm {
            holding_slug,
            form_id,
        } => {
            if let Some(config) = form_config(stand, holding_slug, form_id) {
                let forms: Arc<dyn PublicFormPort> =
                    Arc::new(HttpPublicFormPort::new(erpx_ui::live_transport()));
                ports = ports.with_form(forms, config);
            }
        }
        PublicRoute::LegalEnroll { .. } => {
            if let Some(legal) = enroll_port(stand) {
                ports = HomePorts::with_legal(legal);
            }
        }
        _ => {}
    }
    ports
}

fn booking_port(stand: &crate::select::Stand, slug: &str) -> Option<Arc<dyn BookingPort>> {
    let origin = page_origin()?;
    let base = if stand.base.is_empty() {
        origin.clone()
    } else {
        stand.base.clone()
    };
    let port = HttpBookingPort::new(
        base,
        slug.to_owned(),
        origin,
        public_headers(&stand.headers),
        erpx_ui::live_transport(),
    )
    .ok()?;
    let port: Arc<dyn BookingPort> = Arc::new(port);
    Some(port)
}

fn enroll_port(stand: &crate::select::Stand) -> Option<Arc<dyn LegalPortalPort>> {
    let account = crate::select::account_origin()?;
    let port = HttpLegalPortalPort::for_enroll(
        account,
        stand.slug.clone(),
        stand.headers.clone(),
        erpx_ui::live_transport(),
    )?;
    let port: Arc<dyn LegalPortalPort> = Arc::new(port);
    Some(port)
}

fn public_headers(headers: &[(String, String)]) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| {
            !name.eq_ignore_ascii_case("cookie") && !name.eq_ignore_ascii_case("authorization")
        })
        .cloned()
        .collect()
}

fn form_config(
    stand: &crate::select::Stand,
    slug: &str,
    form_id: &str,
) -> Option<PublicFormConfig> {
    let origin = page_origin().or_else(|| base_origin(&stand.base))?;
    let config = PublicFormConfig::new(stand.base.clone(), slug.to_owned(), form_id.to_owned())
        .with_origin(origin);
    Some(config)
}

fn raw_route(stand: &crate::select::Stand) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let location = web_sys::window()?.location();
        let raw = format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        );
        Some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_CUSTOMER_ROUTE") {
            return Some(route);
        }
        let form_id = crate::select::setting("ERPX_CUSTOMER_FORM_ID")?;
        synthesized_form_route(&stand.slug, &form_id)
    }
}

fn synthesized_form_route(slug: &str, form_id: &str) -> Option<String> {
    if slug.is_empty() || form_id.is_empty() {
        return None;
    }
    Some(format!("/forms/{slug}/{form_id}"))
}

fn page_origin() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|window| window.location().origin().ok())
            .filter(|origin| origin.starts_with("https://"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

fn base_origin(base: &str) -> Option<String> {
    let rest = base.trim_end_matches('/').strip_prefix("https://")?;
    let authority = rest.split('/').next().filter(|a| !a.is_empty())?;
    Some(format!("https://{authority}"))
}

#[cfg(test)]
mod screen_tests {
    use std::sync::Arc;

    use super::{
        Entry, Gate, Screen, entry_for, gate, lookup_ready, portal_headers, portal_open,
        public_headers, route_ports, synthesized_form_route, token_ready,
    };
    use erpx_customer_product_ui::{
        CustomerPort, EnrollToken, HttpCustomerPort, PublicRoute,
    };

    fn stand(slug: &str) -> crate::select::Stand {
        crate::select::Stand {
            slug: slug.to_owned(),
            base: String::new(),
            headers: Vec::new(),
        }
    }

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 16);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_needs_bounded_nonblank_id() {
        assert!(lookup_ready("customer-1"));
        assert!(lookup_ready("  customer-1  "));
        assert!(!lookup_ready(""));
        assert!(!lookup_ready("   "));
        assert!(!lookup_ready("customer\n1"));
        assert!(!lookup_ready(&"x".repeat(201)));
        assert!(lookup_ready(&"x".repeat(200)));
    }

    #[test]
    fn enroll_token_allows_long_invitation_tokens() {
        assert!(token_ready("token-1"));
        assert!(token_ready(&"x".repeat(8000)));
        assert!(!token_ready(""));
        assert!(!token_ready("   "));
        assert!(!token_ready("token\n1"));
        assert!(!token_ready(&"x".repeat(8001)));
    }

    #[test]
    fn entry_routes_scoped_public_and_falls_back_to_nav() {
        let stand = stand("acme");
        assert_eq!(entry_for(&stand, None), Entry::Nav);
        assert_eq!(
            entry_for(&stand, Some("/book/acme".to_owned())),
            Entry::Public(PublicRoute::booking_catalog("acme").expect("catalog route"))
        );
        assert_eq!(
            entry_for(&stand, Some("/book/other".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(&stand, Some("/nowhere".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(&stand, Some("/book//acme".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn entry_treats_dom_base_product_link_as_nav() {
        let stand = stand("acme");
        assert_eq!(
            crate::select::product_from_search("?product=customer"),
            Some(crate::select::Product::Customer)
        );
        assert_eq!(crate::select::product_from_search("?product=nope"), None);
        assert_eq!(
            entry_for(&stand, Some("/dom/?product=customer".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(&stand, Some("/blitz/?product=customer".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(&stand, Some("/dom/book/acme".to_owned())),
            Entry::Public(PublicRoute::booking_catalog("acme").expect("catalog route"))
        );
        assert_eq!(
            entry_for(&stand, Some("/dom/book/other".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(&stand, Some("/domestic/book/acme".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn entry_routes_portal_tickets_and_legal_links() {
        assert!(super::ticket_entry_path("/dom/customer-portal/acme/tickets"));
        assert!(!super::ticket_entry_path("/dom/customer-portal/acme/tickets/extra"));
        assert!(!super::ticket_entry_path("/dom/admin/acme/tickets"));
        let stand = stand("acme");
        assert_eq!(
            entry_for(&stand, Some("/customer-portal/acme/tickets".to_owned())),
            Entry::Public(PublicRoute::ticket_list("acme").expect("ticket route"))
        );
        assert_eq!(
            entry_for(&stand, Some("/dom/customer-portal/acme/tickets".to_owned())),
            Entry::Public(PublicRoute::ticket_list("acme").expect("ticket route"))
        );
        assert_eq!(
            entry_for(&stand, Some("/customer-portal/enroll#token=invite-1".to_owned())),
            Entry::Public(PublicRoute::PortalEnroll {
                token: Some(EnrollToken::new("invite-1").expect("token")),
            })
        );
        assert_eq!(
            entry_for(&stand, Some("/legal-portal/acme?share=share-1".to_owned())),
            Entry::Public(PublicRoute::legal_portal("acme", Some("share-1")).expect("legal route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/legal-portal/continue?holding=acme&share=share-1".to_owned())
            ),
            Entry::Public(PublicRoute::legal_continue("acme", "share-1").expect("continue route"))
        );
        assert_eq!(
            entry_for(&stand, Some("/customer-portal/other/tickets".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(&stand, Some("/legal-portal/other?share=share-1".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn route_ports_supply_real_subports() {
        let stand = crate::select::Stand {
            slug: "acme".to_owned(),
            base: "https://api.example.test".to_owned(),
            headers: Vec::new(),
        };
        let port: Arc<dyn CustomerPort> = Arc::new(HttpCustomerPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            Vec::new(),
            erpx_ui::live_transport(),
        ));
        let tickets = route_ports(
            &stand,
            &port,
            &PublicRoute::ticket_list("acme").expect("tickets route"),
        );
        assert!(tickets.tickets.is_some());
        let legal = route_ports(
            &stand,
            &port,
            &PublicRoute::legal_portal("acme", Some("share-1")).expect("legal route"),
        );
        assert!(legal.legal.is_some());
        let continued = route_ports(
            &stand,
            &port,
            &PublicRoute::legal_continue("acme", "share-1").expect("continue route"),
        );
        assert!(continued.legal.is_some());
        let portal = route_ports(&stand, &port, &PublicRoute::portal_enroll(None));
        assert!(portal.portal_enroll.is_some());
        let form = route_ports(
            &stand,
            &port,
            &PublicRoute::public_form("acme", "form-1").expect("form route"),
        );
        assert!(form.forms.is_some());
        assert!(form.form_config.is_some());
    }

    #[test]
    fn public_headers_drop_session_credentials() {
        let headers = public_headers(&[
            ("cookie".to_owned(), "session=secret".to_owned()),
            ("Authorization".to_owned(), "Bearer secret".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ]);
        assert_eq!(
            headers,
            vec![("host".to_owned(), "acme.example".to_owned())]
        );
    }

    #[test]
    fn synthesized_form_route_needs_slug_and_form() {
        assert_eq!(
            synthesized_form_route("acme", "form-1").as_deref(),
            Some("/forms/acme/form-1")
        );
        assert_eq!(synthesized_form_route("", "form-1"), None);
        assert_eq!(synthesized_form_route("acme", ""), None);
    }

    #[test]
    fn gate_staff_context_opens_with_stamps_and_portal_flag_cannot_replace_it() {
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context.clone()), false) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
        assert_eq!(gate(Some(context), true), Gate::Open(open));
    }

    #[test]
    fn gate_opens_portal_only_without_staff_context_and_valid_portal() {
        assert_eq!(gate(None, true), Gate::Portal);
        assert_eq!(gate(None, false), Gate::SignInRequired);
    }

    #[test]
    fn portal_open_requires_correct_holding_and_success_status() {
        assert!(erpx_client::slug("acme"));
        assert!(portal_open("acme", Some(200)));
        assert!(portal_open("local", Some(299)));
        assert!(!portal_open("acme", Some(401)));
        assert!(!portal_open("acme", Some(403)));
        assert!(!portal_open("acme", Some(404)));
        assert!(!portal_open("acme", Some(409)));
        assert!(!portal_open("acme", Some(500)));
        assert!(!portal_open("acme", None));
        assert!(!portal_open("", Some(200)));
        assert!(!portal_open("Acme", Some(200)));
        assert!(!portal_open("a/b", Some(200)));
        assert!(!portal_open("a b", Some(200)));
        assert!(!erpx_client::slug(&"x".repeat(129)));
    }

    #[test]
    fn portal_surface_keeps_only_docs_and_tickets_screens() {
        let portal: Vec<Screen> = Screen::all()
            .into_iter()
            .filter(|tab| tab.portal_surface())
            .collect();
        assert_eq!(
            portal,
            vec![
                Screen::Home,
                Screen::Documents,
                Screen::Document,
                Screen::Tickets,
                Screen::Ticket,
            ]
        );
        for staff in [
            Screen::Customers,
            Screen::Customer,
            Screen::Notes,
            Screen::Duplicates,
            Screen::DuplicateReview,
            Screen::Booking,
            Screen::ContactForm,
            Screen::PortalEnroll,
            Screen::LegalPortal,
            Screen::LegalShare,
            Screen::LegalEnroll,
        ] {
            assert!(!staff.portal_surface());
        }
    }

    #[test]
    fn portal_headers_drop_staff_stamps_and_keep_session_headers() {
        let stripped = portal_headers(&[
            ("cookie".to_owned(), "session=secret".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
            ("x-erpx-context-company".to_owned(), "co-acme".to_owned()),
            ("X-Erpx-Context-Assignment".to_owned(), "as-7".to_owned()),
            ("accept".to_owned(), "application/vnd.example".to_owned()),
        ]);
        assert_eq!(
            stripped,
            vec![
                ("cookie".to_owned(), "session=secret".to_owned()),
                ("host".to_owned(), "acme.example".to_owned()),
                ("accept".to_owned(), "application/vnd.example".to_owned()),
            ]
        );
        let accepted = portal_headers(&[("host".to_owned(), "acme.example".to_owned())]);
        assert_eq!(
            accepted,
            vec![
                ("host".to_owned(), "acme.example".to_owned()),
                ("accept".to_owned(), "application/json".to_owned()),
            ]
        );
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_customer_fetch() {
        let source = include_str!("customer.rs");
        let start = source.find("pub fn CustomerStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let probe = mount.find("portal_session_valid").expect("portal probe");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpCustomerPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < probe && probe < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
        assert!(mount.contains("matches!(&entry, Entry::Nav)"));
        assert!(mount.contains("Gate::Portal"));
        assert!(mount.contains("portal_surface()"));
    }
}


