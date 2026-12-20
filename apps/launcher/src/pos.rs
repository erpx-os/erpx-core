use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pos_product_ui::{
    CashTicket, DayCloseList, DayReportRecord, HistoryList, HttpPosPort, InitialStockList,
    InitialStockRecord, KitchenList, PendingTransfers, PosHome, PosPackageNotice, PosPort,
    PosReadiness, PosStartup, ProviderPayments, ReceiptRecord, RoomChargeReviews,
    RoomChargeSubmitPanel, SaleList,
    SaleRecord, SettingsList, ShiftList, ShiftRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn PosPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Sales,
    Ticket,
    SaleRecord,
    Kitchen,
    History,
    Shifts,
    ShiftRecord,
    DayClose,
    Settings,
    DayReport,
    InitialStock,
    InitialStockRecord,
    RoomCharges,
    ProviderPayments,
    Receipt,
    PendingTransfers,
    Readiness,
    Startup,
}

impl Screen {
    fn all() -> [Screen; 19] {
        [
            Screen::Home,
            Screen::Sales,
            Screen::Ticket,
            Screen::SaleRecord,
            Screen::Kitchen,
            Screen::History,
            Screen::Shifts,
            Screen::ShiftRecord,
            Screen::DayClose,
            Screen::Settings,
            Screen::DayReport,
            Screen::InitialStock,
            Screen::InitialStockRecord,
            Screen::RoomCharges,
            Screen::ProviderPayments,
            Screen::Receipt,
            Screen::PendingTransfers,
            Screen::Readiness,
            Screen::Startup,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "pos-home",
            Screen::Sales => "pos-sales",
            Screen::Ticket => "pos-ticket",
            Screen::SaleRecord => "pos-sale-record",
            Screen::Kitchen => "pos-kitchen",
            Screen::History => "pos-history",
            Screen::Shifts => "pos-shifts",
            Screen::ShiftRecord => "pos-shift-record",
            Screen::DayClose => "pos-day-close",
            Screen::Settings => "pos-settings",
            Screen::DayReport => "pos-day-report",
            Screen::InitialStock => "pos-initial-stock",
            Screen::InitialStockRecord => "pos-initial-stock-record",
            Screen::RoomCharges => "pos-room-charges",
            Screen::ProviderPayments => "pos-provider-payments",
            Screen::Receipt => "pos-receipt",
            Screen::PendingTransfers => "pos-pending-transfers",
            Screen::Readiness => "pos-readiness",
            Screen::Startup => "pos-startup",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Sales => "Sales",
            Screen::Ticket => "Ticket",
            Screen::SaleRecord => "Sale record",
            Screen::Kitchen => "Kitchen",
            Screen::History => "History",
            Screen::Shifts => "Shifts",
            Screen::ShiftRecord => "Shift record",
            Screen::DayClose => "Day close",
            Screen::Settings => "Settings",
            Screen::DayReport => "Day report",
            Screen::InitialStock => "Initial stock",
            Screen::InitialStockRecord => "Initial stock record",
            Screen::RoomCharges => "Room charges",
            Screen::ProviderPayments => "Provider payments",
            Screen::Receipt => "Receipt",
            Screen::PendingTransfers => "Pending transfers",
            Screen::Readiness => "Readiness",
            Screen::Startup => "Startup",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= 100
        && !text.contains('/')
        && !text.contains('\\')
        && !text
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Ticket(String),
    Sale(String),
    Shift(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Unavailable,
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if !path.starts_with("/pos/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "pos" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "pos" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "ticket" => Entry::Link(Link::Ticket(id.to_owned())),
        "sale" => Entry::Link(Link::Sale(id.to_owned())),
        "shift" => Entry::Link(Link::Shift(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn raw_route(slug: &str) -> Option<String> {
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
        if let Some(route) = crate::select::setting("ERPX_POS_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Gate {
    Open(erpx_client::Context),
    SignInRequired,
}

fn gate(context: Option<erpx_client::Context>) -> Gate {
    match context {
        Some(context) => Gate::Open(context),
        None => Gate::SignInRequired,
    }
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

fn stamp(context: erpx_client::Context) -> erpx_client::Context {
    let context = context.with_module("pos").with_destination("pos");
    match crate::select::setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => context.with_proof(cookie),
        None => context,
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_POS_TICKET_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/pos/{slug}/ticket/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_POS_SALE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/pos/{slug}/sale/{id}"));
    }
    crate::select::setting("ERPX_POS_SHIFT_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/pos/{slug}/shift/{id}"))
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "pos-root",
            section { class: "pos-card", aria_label: "{title}",
                h2 { class: "pos-h2", "{title}" }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{value}",
                        placeholder: "{title} number or ID",
                        aria_label: "{title} number or ID",
                        oninput: move |evt| text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = text.read().trim().to_owned();
                                if erpx_pos_product_ui::screens::lookup_ready(&query) {
                                    picked.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: !erpx_pos_product_ui::screens::lookup_ready(&value),
                        onclick: move |_| {
                            let query = text.read().trim().to_owned();
                            if erpx_pos_product_ui::screens::lookup_ready(&query) {
                                picked.set(Some(query));
                            }
                        },
                        "{open}"
                    }
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    PosHome(port.0, slug)
}

#[component]
fn SalesView(port: Port, slug: String) -> Element {
    SaleList(port.0, slug)
}

#[component]
fn TicketView(port: Port, id: String) -> Element {
    CashTicket(port.0, id)
}

#[component]
fn SaleRecordView(port: Port, slug: String, id: String) -> Element {
    SaleRecord(port.0, slug, id)
}

#[component]
fn KitchenView(port: Port, slug: String) -> Element {
    KitchenList(port.0, slug)
}

#[component]
fn HistoryView(port: Port, slug: String) -> Element {
    HistoryList(port.0, slug)
}

#[component]
fn ShiftsView(port: Port, slug: String) -> Element {
    ShiftList(port.0, slug)
}

#[component]
fn ShiftRecordView(port: Port, slug: String, id: String) -> Element {
    ShiftRecord(port.0, slug, id)
}

#[component]
fn DayCloseView(port: Port, slug: String) -> Element {
    DayCloseList(port.0, slug)
}

#[component]
fn SettingsView(port: Port, slug: String) -> Element {
    SettingsList(port.0, slug)
}

#[component]
fn DayReportView(port: Port, slug: String, id: String) -> Element {
    DayReportRecord(port.0, slug, id, String::new())
}

#[component]
fn InitialStockView(port: Port, slug: String) -> Element {
    InitialStockList(port.0, slug)
}

#[component]
fn InitialStockRecordView(port: Port, slug: String, id: String) -> Element {
    InitialStockRecord(port.0, slug, id)
}

#[component]
fn RoomChargeReviewsView(port: Port, slug: String) -> Element {
    RoomChargeReviews(port.0, slug)
}

#[component]
fn RoomChargeSubmitView(port: Port, slug: String) -> Element {
    RoomChargeSubmitPanel(port.0, slug)
}

#[component]
fn RoomChargesView(port: Port, slug: String) -> Element {
    rsx! {
        RoomChargeSubmitView { port: port.clone(), slug: slug.clone() }
        RoomChargeReviewsView { port: port.clone(), slug: slug.clone() }
    }
}

#[component]
fn ProviderPaymentsView(port: Port, slug: String) -> Element {
    ProviderPayments(port.0, slug)
}

#[component]
fn ReceiptView(port: Port, slug: String, id: String) -> Element {
    ReceiptRecord(port.0, slug, id)
}

#[component]
fn PendingTransfersView(port: Port, slug: String) -> Element {
    PendingTransfers(port.0, slug)
}

#[component]
fn ReadinessView(port: Port, slug: String) -> Element {
    PosReadiness(port.0, slug)
}

#[component]
fn StartupView(port: Port, slug: String) -> Element {
    PosStartup(port.0, slug)
}

#[component]
fn PackageNoticeView(port: Port, slug: String) -> Element {
    PosPackageNotice(port.0, slug)
}

#[component]
pub fn PosStandalone() -> Element {
    let stand = crate::select::stand("POS");
    let fallback = crate::select::context("POS");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
        return rsx! {
            div { class: "pos-root",
                section { class: "pos-card", aria_label: "Point of sale sign in required",
                    h2 { class: "pos-h2", "Sign in required" }
                    p { class: "pos-muted", "Sign in and choose a company workspace to open Point of sale." }
                }
            }
        };
    };
    let mut http = HttpPosPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(stamp(context));
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn PosPort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Ticket(_)) => Screen::Ticket,
        Entry::Link(Link::Sale(_)) => Screen::SaleRecord,
        Entry::Link(Link::Shift(_)) => Screen::ShiftRecord,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_ticket = match &entry {
        Entry::Link(Link::Ticket(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_sale = match &entry {
        Entry::Link(Link::Sale(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_shift = match &entry {
        Entry::Link(Link::Shift(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let ticket_text = use_signal(|| linked_ticket.clone().unwrap_or_default());
    let ticket_id = use_signal(|| linked_ticket.clone());
    let sale_text = use_signal(|| linked_sale.clone().unwrap_or_default());
    let sale_id = use_signal(|| linked_sale.clone());
    let shift_text = use_signal(|| linked_shift.clone().unwrap_or_default());
    let shift_id = use_signal(|| linked_shift.clone());
    let day_report_text = use_signal(|| String::new());
    let day_report_id = use_signal(|| None::<String>);
    let initial_text = use_signal(|| String::new());
    let initial_id = use_signal(|| None::<String>);
    let receipt_text = use_signal(|| String::new());
    let receipt_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_ticket = ticket_id.read().clone();
    let open_sale = sale_id.read().clone();
    let open_shift = shift_id.read().clone();
    let open_day_report = day_report_id.read().clone();
    let open_initial = initial_id.read().clone();
    let open_receipt = receipt_id.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "pos-root",
                section { class: "pos-card", aria_label: "Point of sale record link unavailable",
                    h2 { class: "pos-h2", "Record link unavailable" }
                    p { class: "pos-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{slug}-pos-home",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Sales => rsx! {
            div { key: "{slug}-pos-sales",
                SalesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Ticket => rsx! {
            { lookup("Cashier ticket", "Open ticket", ticket_text, ticket_id) }
            if let Some(id) = &open_ticket {
                div { key: "pos-ticket-{id}",
                    TicketView { port: view.clone(), id: id.clone() }
                }
            }
        },
        Screen::SaleRecord => rsx! {
            { lookup("Sale record", "Open sale record", sale_text, sale_id) }
            if let Some(id) = &open_sale {
                div { key: "pos-sale-record-{id}",
                    SaleRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Kitchen => rsx! {
            div { key: "{slug}-pos-kitchen",
                KitchenView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::History => rsx! {
            div { key: "{slug}-pos-history",
                HistoryView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Shifts => rsx! {
            div { key: "{slug}-pos-shifts",
                ShiftsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ShiftRecord => rsx! {
            { lookup("Shift record", "Open shift record", shift_text, shift_id) }
            if let Some(id) = &open_shift {
                div { key: "pos-shift-record-{id}",
                    ShiftRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::DayClose => rsx! {
            div { key: "{slug}-pos-day-close",
                DayCloseView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settings => rsx! {
            div { key: "{slug}-pos-settings",
                SettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::DayReport => rsx! {
            { lookup("Day report", "Open day report", day_report_text, day_report_id) }
            if let Some(id) = &open_day_report {
                div { key: "pos-day-report-{id}",
                    DayReportView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::InitialStock => rsx! {
            div { key: "{slug}-pos-initial-stock",
                InitialStockView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::InitialStockRecord => rsx! {
            { lookup("Initial stock record", "Open initial stock record", initial_text, initial_id) }
            if let Some(id) = &open_initial {
                div { key: "pos-initial-stock-record-{id}",
                    InitialStockRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::RoomCharges => rsx! {
            div { key: "{slug}-pos-room-charges",
                RoomChargesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ProviderPayments => rsx! {
            div { key: "{slug}-pos-provider-payments",
                ProviderPaymentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Receipt => rsx! {
            { lookup("Receipt", "Open receipt", receipt_text, receipt_id) }
            if let Some(id) = &open_receipt {
                div { key: "pos-receipt-{id}",
                    ReceiptView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::PendingTransfers => rsx! {
            div { key: "{slug}-pos-pending-transfers",
                PendingTransfersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Readiness => rsx! {
            div { key: "{slug}-pos-readiness",
                ReadinessView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Startup => rsx! {
            div { key: "{slug}-pos-startup",
                StartupView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        PackageNoticeView { port: view.clone(), slug: slug.clone() }
        nav { class: "pos-nav", aria_label: "Point of sale screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "pos-btn" } else { "pos-btn pos-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Gate, Link, Screen, clean_id, entry_for, gate, id_ok, stamp};

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn standalone_context_carries_pos_stamp() {
        let raw = erpx_client::Context::new(
            "acme-co",
            "local-dev",
            7,
            3,
            Some("bkk_1".to_owned()),
            Some("pay-roll".to_owned()),
        )
        .expect("context");
        assert_eq!(raw.module(), None);
        assert_eq!(raw.destination(), None);
        let context = raw.with_module("pos").with_destination("pos");
        assert_eq!(context.module(), Some("pos"));
        assert_eq!(context.destination(), Some("pos"));
    }

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 19);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
        let stamped = stamp(open);
        assert_eq!(stamped.module(), Some("pos"));
        assert_eq!(stamped.destination(), Some("pos"));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_pos_fetch() {
        let source = include_str!("pos.rs");
        let start = source.find("pub fn PosStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpPosPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(stamp(context))"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }

    #[test]
    fn lookup_gate_rejects_blank_and_long_text() {
        assert!(erpx_pos_product_ui::screens::lookup_ready("S-1"));
        assert!(erpx_pos_product_ui::screens::lookup_ready("  S-1  "));
        assert!(!erpx_pos_product_ui::screens::lookup_ready(""));
        assert!(!erpx_pos_product_ui::screens::lookup_ready("   "));
        assert!(!erpx_pos_product_ui::screens::lookup_ready(&"x".repeat(101)));
    }

    #[test]
    fn deep_link_id_gate_rejects_path_unsafe_text() {
        assert!(id_ok("S-1"));
        assert!(id_ok("  S-1  "));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("S 1"));
        assert!(!id_ok("S/1"));
        assert!(!id_ok("S\\1"));
        assert!(!id_ok(&"x".repeat(101)));
        assert_eq!(clean_id("  S-1  ").as_deref(), Some("S-1"));
        assert_eq!(clean_id("S 1"), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/pos/acme/ticket/s-1".to_owned())),
            Entry::Link(Link::Ticket("s-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/sale/s-1".to_owned())),
            Entry::Link(Link::Sale("s-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/shift/sh-1".to_owned())),
            Entry::Link(Link::Shift("sh-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/ticket/s-1?tab=lines".to_owned())),
            Entry::Link(Link::Ticket("s-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/pos/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/pos/other/ticket/s-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/ticket/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/ticket".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pos//acme/ticket/s-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/ticket/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/pos/acme/sale/{}", "x".repeat(101)))
            ),
            Entry::Unavailable
        );
    }
}
