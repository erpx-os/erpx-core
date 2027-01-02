use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::{
    blocked_transport, client_transport, held_context, pct_decode, with_selector_header,
};

#[derive(Clone)]
pub(super) struct CustomerPort(pub(super) Arc<dyn erpx_customer_product_ui::CustomerPort>);

impl PartialEq for CustomerPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_customer_port(
    held: Option<erpx_client::Context>,
    user_id: Option<String>,
) -> CustomerPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_customer_product_ui::HttpCustomerPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    if let Some(user_id) = user_id {
        http = http.with_context_user(user_id);
    }
    CustomerPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CustomerScreen {
    Home,
    PortalHome,
    Customers,
    Customer,
    Documents,
    Document,
    Upload,
    SupportThreads,
    Duplicates,
    DuplicateReview,
    Identity,
    IdentityReview,
    CustomerIdentity,
    Notes,
    Legal,
    LegalPreselected,
    LegalEnroll,
    Tickets,
    Ticket,
    Booking,
    PortalEnroll,
    PublicForm,
    PublicRoute,
}

pub(super) fn customer_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty() && id.chars().count() <= 200 && !id.chars().any(char::is_control))
        .then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn customer_id_trims_and_rejects_blank_control_or_overlong_text() {
    assert_eq!(customer_id("  c1  "), Some("c1".to_owned()));
    assert_eq!(customer_id(""), None);
    assert_eq!(customer_id("   "), None);
    assert_eq!(customer_id("c\n1"), None);
    assert_eq!(customer_id(&"x".repeat(200)), Some("x".repeat(200)));
    assert_eq!(customer_id(&"x".repeat(201)), None);
}

pub(super) fn customer_home_ports(
    port: &Arc<dyn erpx_customer_product_ui::CustomerPort>,
) -> erpx_customer_product_ui::HomePorts {
    erpx_customer_product_ui::HomePorts {
        legal: port.legal_port(),
        tickets: port.ticket_port(),
        booking: port.booking_port(),
        forms: port.form_port(),
        form_config: None,
        portal_enroll: port.portal_enroll_port(),
    }
}

#[component]
pub(super) fn CustomerUploadView(port: CustomerPort, id: String, on_added: Callback<()>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let doc = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_doc(&want).await }
    });
    let got = doc.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_customer_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(doc))) => rsx! {
                    CusEvidenceUploadView { port: CustomerPort(port.0.clone()), doc: doc.clone(), on_added }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Document not found" } },
            }
        }
    }
}

#[component]
pub(super) fn CustomerSupportThreadsView(port: CustomerPort, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let doc = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_doc(&want).await }
    });
    let got = doc.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_customer_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(doc))) => rsx! {
                    CusThreadsView { port: CustomerPort(port.0.clone()), doc: doc.clone() }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Document not found" } },
            }
        }
    }
}

#[component]
pub(super) fn CusEvidenceUploadView(
    port: CustomerPort,
    doc: erpx_customer_product_ui::Doc,
    on_added: Callback<()>,
) -> Element {
    erpx_customer_product_ui::EvidenceUploadForm(port.0, doc, on_added)
}

#[component]
pub(super) fn CusThreadsView(port: CustomerPort, doc: erpx_customer_product_ui::Doc) -> Element {
    erpx_customer_product_ui::SupportThreads(port.0, doc)
}

#[derive(Clone)]
pub(super) struct CusLegal(pub(super) Arc<dyn erpx_customer_product_ui::LegalPortalPort>);

impl PartialEq for CusLegal {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
pub(super) struct CusTicket(pub(super) Arc<dyn erpx_customer_product_ui::TicketPort>);

impl PartialEq for CusTicket {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
pub(super) struct CusBooking(pub(super) Arc<dyn erpx_customer_product_ui::BookingPort>);

impl PartialEq for CusBooking {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
pub(super) struct CusForm(pub(super) Arc<dyn erpx_customer_product_ui::PublicFormPort>);

impl PartialEq for CusForm {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
pub(super) struct CusEnroll(pub(super) Arc<dyn erpx_customer_product_ui::PortalEnrollPort>);

impl PartialEq for CusEnroll {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
pub(super) fn CusHomeView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::CustomerHome(port.0, slug)
}

#[component]
pub(super) fn CusPortalHomeView(port: CustomerPort, slug: String) -> Element {
    let ports = customer_home_ports(&port.0);
    erpx_customer_product_ui::CustomerHomeWithPorts(port.0, ports, slug)
}

#[component]
pub(super) fn CusListView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::CustomerList(port.0, slug)
}

#[component]
pub(super) fn CusRecordView(port: CustomerPort, slug: String, id: String) -> Element {
    erpx_customer_product_ui::CustomerRecord(port.0, slug, id)
}

#[component]
pub(super) fn CusDocListView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::DocList(port.0, slug)
}

#[component]
pub(super) fn CusDocView(port: CustomerPort, slug: String, id: String) -> Element {
    erpx_customer_product_ui::DocRecord(port.0, slug, id)
}

#[component]
pub(super) fn CusDupView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::CustomerDuplicates(port.0, slug)
}

#[component]
pub(super) fn CusDupReviewView(port: CustomerPort, id: String, on_refresh: Callback<()>) -> Element {
    erpx_customer_product_ui::DupReview(port.0, id, on_refresh)
}

#[component]
pub(super) fn CusIdentityView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::CustomerIdentity(port.0, slug)
}

#[component]
pub(super) fn CusIdentityReviewView(port: CustomerPort, id: String, on_refresh: Callback<()>) -> Element {
    erpx_customer_product_ui::IdentityReview(port.0, id, on_refresh)
}

#[component]
pub(super) fn CusIdentityForView(port: CustomerPort, id: String) -> Element {
    erpx_customer_product_ui::CustomerIdentityFor(port.0, id)
}

#[component]
pub(super) fn CusNotesView(port: CustomerPort, id: String) -> Element {
    erpx_customer_product_ui::CustomerNotes(port.0, id)
}

#[component]
pub(super) fn CusLegalView(legal: CusLegal, slug: String) -> Element {
    erpx_customer_product_ui::LegalPortalHome(legal.0, slug)
}

#[component]
pub(super) fn CusLegalPreView(legal: CusLegal, slug: String, share: Option<String>) -> Element {
    erpx_customer_product_ui::LegalPortalHomePreselected(legal.0, slug, share)
}

#[component]
pub(super) fn CusLegalEnrollView(legal: CusLegal, token: String) -> Element {
    erpx_customer_product_ui::LegalEnrollForm(legal.0, token)
}

#[component]
pub(super) fn CusTicketListView(customer: CustomerPort, tickets: CusTicket, slug: String) -> Element {
    rsx! {
        { erpx_customer_product_ui::TicketList(tickets.0, slug) }
        { erpx_customer_product_ui::TicketCreate(customer.0) }
    }
}

#[component]
pub(super) fn CusTicketView(customer: CustomerPort, tickets: CusTicket, slug: String, id: String) -> Element {
    rsx! {
        { erpx_customer_product_ui::TicketRecord(tickets.0, slug, id) }
        { erpx_customer_product_ui::TicketCreate(customer.0) }
    }
}

#[component]
pub(super) fn CusBookingView(booking: CusBooking, slug: String) -> Element {
    erpx_customer_product_ui::BookingPanel(booking.0, slug, None)
}

#[component]
pub(super) fn CusEnrollView(enroll: CusEnroll, token: String) -> Element {
    erpx_customer_product_ui::PortalEnrollForm(enroll.0, token)
}

#[component]
pub(super) fn CusFormView(forms: CusForm, config: erpx_customer_product_ui::PublicFormConfig) -> Element {
    erpx_customer_product_ui::PublicCustomerForm(forms.0, config)
}

#[component]
pub(super) fn CusPublicRouteView(
    port: CustomerPort,
    slug: String,
    route: erpx_customer_product_ui::PublicRoute,
) -> Element {
    let ports = customer_home_ports(&port.0);
    erpx_customer_product_ui::CustomerPublicRoute(port.0, ports, slug, route)
}

pub(super) fn customer_strip_base(raw: &str) -> &str {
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

pub(super) fn customer_ticket_binding(fragment: &str) -> Option<String> {
    let candidate = fragment.strip_prefix("support-ticket-")?;
    if candidate.is_empty()
        || candidate.trim() != candidate
        || candidate.chars().count() > 200
        || candidate
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    Some(pct_decode(candidate).unwrap_or_else(|| candidate.to_owned()))
}

pub(super) fn customer_public_route(text: &str, slug: &str) -> Option<erpx_customer_product_ui::PublicRoute> {
    let stripped = customer_strip_base(text.trim());
    let cleaned = match stripped.split_once('#') {
        Some((before, fragment))
            if !before.contains('?')
                && customer_ticket_binding(fragment).is_some() =>
        {
            format!(
                "{before}?ticket={}",
                erpx_client::wire::escape(&customer_ticket_binding(fragment)?)
            )
        }
        _ => stripped.to_owned(),
    };
    match erpx_customer_product_ui::PublicRoute::parse(&cleaned) {
        Ok(route) if route.scoped_to(slug) => Some(route),
        _ => None,
    }
}

#[component]
pub(super) fn CustomerPanel(port: CustomerPort, slug: String) -> Element {
    let port = port.0.clone();
    let mut screen = use_signal(|| CustomerScreen::Home);
    let mut customer_text = use_signal(String::new);
    let mut customer_pick = use_signal(|| None::<String>);
    let mut doc_text = use_signal(String::new);
    let mut doc_pick = use_signal(|| None::<String>);
    let mut review_text = use_signal(String::new);
    let mut review_pick = use_signal(|| None::<String>);
    let mut change_text = use_signal(String::new);
    let mut change_pick = use_signal(|| None::<String>);
    let mut ticket_text = use_signal(String::new);
    let mut ticket_pick = use_signal(|| None::<String>);
    let mut token_text = use_signal(String::new);
    let mut share_text = use_signal(String::new);
    let mut route_text = use_signal(String::new);
    let mut form_text = use_signal(String::new);
    let mut form_pick = use_signal(|| None::<String>);
    let mut refresh = use_signal(|| 0u64);
    let on_refresh = Callback::new(move |_: ()| {
        let next = refresh.read().wrapping_add(1);
        refresh.set(next);
    });
    let now = *screen.read();
    let customer_value = customer_text.read().clone();
    let customer = customer_pick.read().clone();
    let doc_value = doc_text.read().clone();
    let doc = doc_pick.read().clone();
    let review_value = review_text.read().clone();
    let review = review_pick.read().clone();
    let change_value = change_text.read().clone();
    let change = change_pick.read().clone();
    let ticket_value = ticket_text.read().clone();
    let ticket = ticket_pick.read().clone();
    let token_value = token_text.read().clone();
    let token = erpx_customer_product_ui::token_ok(token_value.trim())
        .then(|| token_value.trim().to_owned());
    let share_value = share_text.read().clone();
    let share = customer_id(&share_value);
    let route_value = route_text.read().clone();
    let form_value = form_text.read().clone();
    let form = form_pick.read().clone();
    let refresh_now = *refresh.read();
    let notes_stamp = port.scope_stamp();
    let token_ready = erpx_customer_product_ui::token_ok(token_value.trim());
    rsx! {
        section { class: "fx-card", aria_label: "Customer",
            nav { class: "fx-tiles", aria_label: "Customer screens",
                button {
                    class: if now == CustomerScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Home { "true" } else { "false" },
                    aria_label: "Open customer home",
                    onclick: move |_| screen.set(CustomerScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::PortalHome { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::PortalHome { "true" } else { "false" },
                    aria_label: "Open customer portal home",
                    onclick: move |_| screen.set(CustomerScreen::PortalHome),
                    span { class: "fx-tile-label", "Portal home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Customers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Customers { "true" } else { "false" },
                    aria_label: "Open customers",
                    onclick: move |_| screen.set(CustomerScreen::Customers),
                    span { class: "fx-tile-label", "Customers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Customer { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Customer { "true" } else { "false" },
                    aria_label: "Open customer record",
                    onclick: move |_| screen.set(CustomerScreen::Customer),
                    span { class: "fx-tile-label", "Customer record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Documents { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Documents { "true" } else { "false" },
                    aria_label: "Open customer documents",
                    onclick: move |_| screen.set(CustomerScreen::Documents),
                    span { class: "fx-tile-label", "Documents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Document { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Document { "true" } else { "false" },
                    aria_label: "Open customer document",
                    onclick: move |_| screen.set(CustomerScreen::Document),
                    span { class: "fx-tile-label", "Document record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Upload { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Upload { "true" } else { "false" },
                    aria_label: "Open evidence upload",
                    onclick: move |_| screen.set(CustomerScreen::Upload),
                    span { class: "fx-tile-label", "Upload evidence" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::SupportThreads { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::SupportThreads { "true" } else { "false" },
                    aria_label: "Open support threads",
                    onclick: move |_| screen.set(CustomerScreen::SupportThreads),
                    span { class: "fx-tile-label", "Support threads" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Duplicates { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Duplicates { "true" } else { "false" },
                    aria_label: "Open customer duplicates",
                    onclick: move |_| screen.set(CustomerScreen::Duplicates),
                    span { class: "fx-tile-label", "Duplicates" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::DuplicateReview { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::DuplicateReview { "true" } else { "false" },
                    aria_label: "Open duplicate review",
                    onclick: move |_| screen.set(CustomerScreen::DuplicateReview),
                    span { class: "fx-tile-label", "Duplicate review" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Identity { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Identity { "true" } else { "false" },
                    aria_label: "Open customer identity",
                    onclick: move |_| screen.set(CustomerScreen::Identity),
                    span { class: "fx-tile-label", "Identity" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::IdentityReview { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::IdentityReview { "true" } else { "false" },
                    aria_label: "Open identity review",
                    onclick: move |_| screen.set(CustomerScreen::IdentityReview),
                    span { class: "fx-tile-label", "Identity review" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::CustomerIdentity { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::CustomerIdentity { "true" } else { "false" },
                    aria_label: "Open identity for customer",
                    onclick: move |_| screen.set(CustomerScreen::CustomerIdentity),
                    span { class: "fx-tile-label", "Customer identity" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Notes { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Notes { "true" } else { "false" },
                    aria_label: "Open customer notes",
                    onclick: move |_| screen.set(CustomerScreen::Notes),
                    span { class: "fx-tile-label", "Notes" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Legal { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Legal { "true" } else { "false" },
                    aria_label: "Open legal documents",
                    onclick: move |_| screen.set(CustomerScreen::Legal),
                    span { class: "fx-tile-label", "Legal documents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::LegalPreselected { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::LegalPreselected { "true" } else { "false" },
                    aria_label: "Open preselected legal documents",
                    onclick: move |_| screen.set(CustomerScreen::LegalPreselected),
                    span { class: "fx-tile-label", "Legal preselected" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::LegalEnroll { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::LegalEnroll { "true" } else { "false" },
                    aria_label: "Open legal enrollment",
                    onclick: move |_| screen.set(CustomerScreen::LegalEnroll),
                    span { class: "fx-tile-label", "Legal enroll" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Tickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Tickets { "true" } else { "false" },
                    aria_label: "Open support tickets",
                    onclick: move |_| screen.set(CustomerScreen::Tickets),
                    span { class: "fx-tile-label", "Tickets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Ticket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Ticket { "true" } else { "false" },
                    aria_label: "Open support ticket",
                    onclick: move |_| screen.set(CustomerScreen::Ticket),
                    span { class: "fx-tile-label", "Ticket record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::Booking { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Booking { "true" } else { "false" },
                    aria_label: "Open booking",
                    onclick: move |_| screen.set(CustomerScreen::Booking),
                    span { class: "fx-tile-label", "Booking" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::PortalEnroll { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::PortalEnroll { "true" } else { "false" },
                    aria_label: "Open portal enrollment",
                    onclick: move |_| screen.set(CustomerScreen::PortalEnroll),
                    span { class: "fx-tile-label", "Portal enroll" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::PublicForm { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::PublicForm { "true" } else { "false" },
                    aria_label: "Open public contact form",
                    onclick: move |_| screen.set(CustomerScreen::PublicForm),
                    span { class: "fx-tile-label", "Public form" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CustomerScreen::PublicRoute { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::PublicRoute { "true" } else { "false" },
                    aria_label: "Open public customer route",
                    onclick: move |_| screen.set(CustomerScreen::PublicRoute),
                    span { class: "fx-tile-label", "Public route" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                CustomerScreen::Home => rsx! {
                    CusHomeView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::PortalHome => rsx! {
                    CusPortalHomeView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::Customers => rsx! {
                    CusListView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::Customer => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{customer_value}",
                            placeholder: "Customer ID",
                            aria_label: "Customer ID",
                            oninput: move |evt| customer_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&customer_value).is_none(),
                            onclick: move |_| customer_pick.set(customer_id(&customer_text.read())),
                            "Open customer"
                        }
                    }
                    if let Some(id) = &customer {
                        div { key: "customer-record-{id}",
                            CusRecordView { port: CustomerPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a customer ID to open the customer record." }
                    }
                },
                CustomerScreen::Documents => rsx! {
                    CusDocListView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::Document => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_value}",
                            placeholder: "Document ID",
                            aria_label: "Document ID",
                            oninput: move |evt| doc_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&doc_value).is_none(),
                            onclick: move |_| doc_pick.set(customer_id(&doc_text.read())),
                            "Open document"
                        }
                    }
                    if let Some(id) = &doc {
                        div { key: "customer-document-{id}",
                            CusDocView { port: CustomerPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a document ID to open the document record." }
                    }
                },
                CustomerScreen::Upload => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_value}",
                            placeholder: "Document ID",
                            aria_label: "Document ID",
                            oninput: move |evt| doc_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&doc_value).is_none(),
                            onclick: move |_| doc_pick.set(customer_id(&doc_text.read())),
                            "Open document"
                        }
                    }
                    if let Some(id) = &doc {
                        div { key: "customer-upload-{id}-{refresh_now}",
                            CustomerUploadView { port: CustomerPort(port.clone()), id: id.clone(), on_added: on_refresh }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a document ID to upload evidence." }
                    }
                },
                CustomerScreen::SupportThreads => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_value}",
                            placeholder: "Document ID",
                            aria_label: "Document ID",
                            oninput: move |evt| doc_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&doc_value).is_none(),
                            onclick: move |_| doc_pick.set(customer_id(&doc_text.read())),
                            "Open document"
                        }
                    }
                    if let Some(id) = &doc {
                        div { key: "customer-support-threads-{id}",
                            CustomerSupportThreadsView { port: CustomerPort(port.clone()), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a document ID to open support threads." }
                    }
                },
                CustomerScreen::Duplicates => rsx! {
                    CusDupView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::DuplicateReview => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{review_value}",
                            placeholder: "Review ID",
                            aria_label: "Review ID",
                            oninput: move |evt| review_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&review_value).is_none(),
                            onclick: move |_| review_pick.set(customer_id(&review_text.read())),
                            "Open review"
                        }
                    }
                    if let Some(id) = &review {
                        div { key: "customer-duplicate-review-{id}-{refresh_now}",
                            CusDupReviewView { port: CustomerPort(port.clone()), id: id.clone(), on_refresh }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a duplicate review ID to open the review." }
                    }
                },
                CustomerScreen::Identity => rsx! {
                    CusIdentityView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::IdentityReview => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{change_value}",
                            placeholder: "Change ID",
                            aria_label: "Change ID",
                            oninput: move |evt| change_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&change_value).is_none(),
                            onclick: move |_| change_pick.set(customer_id(&change_text.read())),
                            "Open review"
                        }
                    }
                    if let Some(id) = &change {
                        div { key: "customer-identity-review-{id}-{refresh_now}",
                            CusIdentityReviewView { port: CustomerPort(port.clone()), id: id.clone(), on_refresh }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an identity change ID to open the review." }
                    }
                },
                CustomerScreen::CustomerIdentity => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{customer_value}",
                            placeholder: "Customer ID",
                            aria_label: "Customer ID",
                            oninput: move |evt| customer_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&customer_value).is_none(),
                            onclick: move |_| customer_pick.set(customer_id(&customer_text.read())),
                            "Open customer"
                        }
                    }
                    if let Some(id) = &customer {
                        div { key: "customer-identity-for-{id}",
                            CusIdentityForView { port: CustomerPort(port.clone()), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a customer ID to open the customer identity." }
                    }
                },
                CustomerScreen::Notes => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{customer_value}",
                            placeholder: "Customer ID",
                            aria_label: "Customer ID",
                            oninput: move |evt| customer_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&customer_value).is_none(),
                            onclick: move |_| customer_pick.set(customer_id(&customer_text.read())),
                            "Open customer"
                        }
                    }
                    if let Some(id) = &customer {
                        div { key: "customer-notes-{id}-{refresh_now}-{notes_stamp}",
                            CusNotesView { port: CustomerPort(port.clone()), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a customer ID to open the notes." }
                    }
                },
                CustomerScreen::Legal => rsx! {
                    if let Some(legal) = port.legal_port() {
                        CusLegalView { legal: CusLegal(legal), slug: slug.clone() }
                    } else {
                        p { class: "fx-muted", "Legal documents are unavailable for this workspace." }
                    }
                },
                CustomerScreen::LegalPreselected => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{share_value}",
                            placeholder: "Share ID (optional)",
                            aria_label: "Share ID",
                            oninput: move |evt| share_text.set(evt.value()),
                        }
                    }
                    if let Some(legal) = port.legal_port() {
                        div { key: "customer-legal-preselected-{share_value}",
                            CusLegalPreView { legal: CusLegal(legal), slug: slug.clone(), share: share.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Legal documents are unavailable for this workspace." }
                    }
                },
                CustomerScreen::LegalEnroll => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{token_value}",
                            placeholder: "Invitation token",
                            aria_label: "Invitation token",
                            oninput: move |evt| token_text.set(evt.value()),
                        }
                    }
                    if let (Some(legal), Some(enroll_token)) = (port.legal_port(), token.clone()) {
                        div {
                            CusLegalEnrollView { legal: CusLegal(legal), token: enroll_token }
                        }
                    } else if !token_ready {
                        p { class: "fx-muted", "Enter an invitation token to enroll." }
                    } else {
                        p { class: "fx-muted", "Legal enrollment is unavailable for this workspace." }
                    }
                },
                CustomerScreen::Tickets => rsx! {
                    if let Some(tickets) = port.ticket_port() {
                        CusTicketListView { customer: CustomerPort(port.clone()), tickets: CusTicket(tickets), slug: slug.clone() }
                    } else {
                        p { class: "fx-muted", "Support tickets are unavailable for this workspace." }
                    }
                },
                CustomerScreen::Ticket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{ticket_value}",
                            placeholder: "Ticket ID",
                            aria_label: "Ticket ID",
                            oninput: move |evt| ticket_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&ticket_value).is_none(),
                            onclick: move |_| ticket_pick.set(customer_id(&ticket_text.read())),
                            "Open ticket"
                        }
                    }
                    if let (Some(tickets), Some(id)) = (port.ticket_port(), ticket.clone()) {
                        div { key: "customer-ticket-{id}",
                            CusTicketView { customer: CustomerPort(port.clone()), tickets: CusTicket(tickets), slug: slug.clone(), id }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a ticket ID to open the ticket record." }
                    }
                },
                CustomerScreen::Booking => rsx! {
                    if let Some(booking) = port.booking_port() {
                        CusBookingView { booking: CusBooking(booking), slug: slug.clone() }
                    } else {
                        p { class: "fx-muted", "Online booking is unavailable for this workspace." }
                    }
                },
                CustomerScreen::PortalEnroll => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{token_value}",
                            placeholder: "Invitation token",
                            aria_label: "Invitation token",
                            oninput: move |evt| token_text.set(evt.value()),
                        }
                    }
                    if let (Some(enroll), Some(enroll_token)) = (port.portal_enroll_port(), token.clone()) {
                        div {
                            CusEnrollView { enroll: CusEnroll(enroll), token: enroll_token }
                        }
                    } else if !token_ready {
                        p { class: "fx-muted", "Enter an invitation token to enroll." }
                    } else {
                        p { class: "fx-muted", "Portal enrollment is unavailable for this workspace." }
                    }
                },
                CustomerScreen::PublicForm => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{form_value}",
                            placeholder: "Form ID",
                            aria_label: "Form ID",
                            oninput: move |evt| form_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&form_value).is_none(),
                            onclick: move |_| form_pick.set(customer_id(&form_text.read())),
                            "Open form"
                        }
                    }
                    if let (Some(forms), Some(id)) = (port.form_port(), form.clone()) {
                        div { key: "customer-public-form-{id}",
                            CusFormView { forms: CusForm(forms), config: erpx_customer_product_ui::PublicFormConfig::new(String::new(), slug.clone(), id) }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a form ID to open the public form." }
                    }
                },
                CustomerScreen::PublicRoute => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{route_value}",
                            placeholder: "Public route",
                            aria_label: "Public route",
                            oninput: move |evt| route_text.set(evt.value()),
                        }
                    }
                    match customer_public_route(&route_value, &slug) {
                        Some(route) => rsx! {
                            div { key: "customer-public-route-{route_value}",
                                CusPublicRouteView { port: CustomerPort(port.clone()), slug: slug.clone(), route }
                            }
                        },
                        _ => rsx! {
                            { erpx_customer_product_ui::CustomerRouteUnavailable() }
                        },
                    }
                },
            }
        }
    }
}
