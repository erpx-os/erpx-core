use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pos_product_ui::{
    CashTicket, DayCloseList, DayReportRecord, FrontDeskRecord, HistoryList, HttpPosPort,
    InitialStockList,
    InitialStockRecord, KitchenList, PendingTransfers, PosHome, PosPackageNotice, PosPort,
    PosReadiness, PosStartup, ProviderPayments, ReceiptRecord, RoomChargeReviews,
    RoomChargeSubmitPanel, SaleList, SaleRecord, SettingsList, ShiftList, ShiftRecord,
};
use crate::select::{Gate, gate};

#[derive(Clone)]
struct Port(Arc<dyn PosPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    user: Option<String>,
    context: erpx_client::Context,
}

fn port_scope(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> Scope {
    Scope {
        base: base.to_owned(),
        slug: slug.to_owned(),
        headers: headers.to_vec(),
        user: user.map(str::to_owned),
        context: context.clone(),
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
        && text.len() <= 100
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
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
    Receipt(String),
    DayReport(String, String),
    InitialStock(String),
    FrontDesk(String, String, String),
}

fn front_screen(kind: &str) -> Screen {
    match kind {
        "pos_sale" => Screen::SaleRecord,
        "pos_shift" => Screen::ShiftRecord,
        "pos_receipt" => Screen::Receipt,
        "pos_day_report" => Screen::DayReport,
        _ => Screen::InitialStockRecord,
    }
}

fn front_id(front: &Option<(String, String, String)>, kind: &str) -> Option<String> {
    match front {
        Some((seen_kind, seen_id, _)) if seen_kind == kind => Some(seen_id.clone()),
        _ => None,
    }
}

fn front_matches(front: &Option<(String, String, String)>, kind: &str, id: &str) -> Option<String> {
    match front {
        Some((seen_kind, seen_id, section)) if seen_kind == kind && seen_id == id => {
            Some(section.clone())
        }
        _ => None,
    }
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
    if path.starts_with("/holdings/") {
        return day_report_query(entry_for_report(path, slug), &raw);
    }
    if path.starts_with("/front/") {
        return day_report_query(entry_for_front_desk(path, slug), &raw);
    }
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
        "receipt" => Entry::Link(Link::Receipt(id.to_owned())),
        "day-report" => day_report_query(
            Entry::Link(Link::DayReport(id.to_owned(), String::new())),
            &raw,
        ),
        "initial-stock" => Entry::Link(Link::InitialStock(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn day_report_query(entry: Entry, raw: &str) -> Entry {
    let (id, section, kind) = match entry {
        Entry::Link(Link::DayReport(id, section)) => (id, section, None),
        Entry::Link(Link::FrontDesk(kind, id, section)) => (id, section, Some(kind)),
        other => return other,
    };
    let rebuild = |section: String| match &kind {
        Some(kind) => Entry::Link(Link::FrontDesk(kind.clone(), id.clone(), section)),
        None => Entry::Link(Link::DayReport(id.clone(), section)),
    };
    match crate::select::record_section_from_raw(raw, &["overview"]) {
        Ok(Some(queried)) if section.is_empty() => rebuild(queried),
        Ok(Some(queried)) if section == queried => rebuild(section),
        Ok(Some(_)) => Entry::Unavailable,
        Ok(None) => rebuild(section),
        Err(()) => Entry::Unavailable,
    }
}

fn entry_for_report(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let base = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.len() < base + 3
        || parts[1] != "holdings"
        || parts[base] != "pos"
        || parts[base + 1] != "records"
        || parts[base + 2] != "pos_report"
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() == base + 3 || parts.len() > base + 5 {
        return Entry::Unavailable;
    }
    let id = parts[base + 3];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    let section = if parts.len() == base + 5 {
        parts[base + 4]
    } else {
        ""
    };
    if parts.len() == base + 5
        && (section.is_empty() || !erpx_pos_product_ui::screens::pos_report_section_ok(section))
    {
        return Entry::Unavailable;
    }
    Entry::Link(Link::DayReport(id.to_owned(), section.to_owned()))
}

fn entry_for_front_desk(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.get(5) == Some(&"holding") {
        return entry_for_holding(path, slug);
    }
    if parts.get(5) == Some(&"branches") && parts.get(7) == Some(&"reservations") {
        return entry_for_reservations(path, slug);
    }
    if parts.get(9) == Some(&"night-audit") {
        return entry_for_night_audit(path, slug);
    }
    if parts.len() < 11
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "front-desk"
        || parts[10] != "records"
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() != 14 {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[4], parts[6], parts[8], parts[11]] {
        if segment.trim() != segment || !id_ok(segment) {
            return Entry::Unavailable;
        }
    }
    let id = parts[12];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    let legacy_authorized = parts[4] == "pms"
        && parts[13] == "overview"
        && matches!(
            parts[11],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        );
    let owner_kind = if parts[11] == "pos_report" {
        "pos_day_report"
    } else {
        parts[11]
    };
    let pos_authorized = parts[4] == "pos"
        && !parts[13].is_empty()
        && erpx_pos_product_ui::screens::front_desk_record_ok(owner_kind, parts[13]);
    if legacy_authorized {
        Entry::Nav
    } else if pos_authorized {
        Entry::Link(Link::FrontDesk(
            owner_kind.to_owned(),
            id.to_owned(),
            parts[13].to_owned(),
        ))
    } else {
        Entry::Unavailable
    }
}

fn entry_for_night_audit(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 10 {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() != 14
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[10] != "records"
    {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[4], parts[6], parts[8], parts[11]] {
        if segment.trim() != segment || !id_ok(segment) {
            return Entry::Unavailable;
        }
    }
    let id = parts[12];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    let authorized = parts[4] == "pms"
        && parts[13] == "overview"
        && matches!(
            parts[11],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        );
    if authorized {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn entry_for_reservations(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 8 {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[4], parts[6], parts[9]] {
        if segment.trim() != segment || !id_ok(segment) {
            return Entry::Unavailable;
        }
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    let section = parts[11];
    if section.trim() != section || !id_ok(section) {
        return Entry::Unavailable;
    }
    let authorized = parts[4] == "pms"
        && section == "overview"
        && matches!(
            parts[9],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        );
    if authorized {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn entry_for_holding(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 6 {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    if parts[4] == "pos" || parts[4] == "pms" {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Ticket(_) => Screen::Ticket,
                Link::Sale(_) => Screen::SaleRecord,
                Link::Shift(_) => Screen::ShiftRecord,
                Link::Receipt(_) => Screen::Receipt,
                Link::DayReport(..) => Screen::DayReport,
                Link::InitialStock(_) => Screen::InitialStockRecord,
                Link::FrontDesk(kind, ..) => front_screen(kind),
            },
            Some(link.clone()),
        )),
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

fn stamp(context: erpx_client::Context) -> erpx_client::Context {
    let context = context.with_module("pos").with_destination("pos");
    match crate::select::setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => context.with_proof(cookie),
        None => context,
    }
}

fn stamp_user(held_user: Option<&str>, fallback_user: Option<String>) -> Option<String> {
    fn valid(value: &str) -> bool {
        !value.is_empty()
            && value.len() <= 256
            && value.chars().all(|ch| (' '..='~').contains(&ch))
    }
    if let Some(user) = held_user {
        if valid(user) {
            return Some(user.to_owned());
        }
    }
    fallback_user.filter(|value| valid(value))
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_POS_TICKET_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/pos/{slug}/ticket/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_POS_SALE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/pos/{slug}/sale/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_POS_RECEIPT_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/pos/{slug}/receipt/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_POS_DAY_REPORT_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/pos/{slug}/day-report/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_POS_SHIFT_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/pos/{slug}/shift/{id}"));
    }
    crate::select::setting("ERPX_POS_INITIAL_STOCK_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/pos/{slug}/initial-stock/{id}"))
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
fn DayReportView(port: Port, slug: String, id: String, section: String) -> Element {
    DayReportRecord(port.0, slug, id, section)
}

#[component]
fn FrontDeskRecordView(port: Port, slug: String, kind: String, id: String, section: String) -> Element {
    FrontDeskRecord(port.0, slug, kind, id, section)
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
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("POS");
    let fallback = crate::select::context("POS");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let actor_user = stamp_user(
        held_user.as_deref(),
        crate::select::setting("ERPX_POS_USER"),
    );
    let opened = gate(held_context);
    let scoped = match &opened {
        Gate::Open(context) => Some(port_scope(
            &stand.base,
            &stand.slug,
            &stand.headers,
            &stamp(context.clone()),
            actor_user.as_deref(),
        )),
        Gate::SignInRequired => None,
    };
    let mut memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn PosPort>>)
    });
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "pos-root",
                section { class: "pos-card", aria_label: "Point of sale sign in required",
                    h2 { class: "pos-h2", "Sign in required" }
                    p { class: "pos-muted", "Sign in and choose a company workspace to open Point of sale." }
                }
            }
        };
    };
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut http = HttpPosPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(stamp(context));
        if let Some(user_id) = scope.user.clone() {
            http = http.with_context_user(user_id);
        }
        let built: Arc<dyn PosPort> = Arc::new(http);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port = memo.read().clone().1.expect("memoized pos port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Ticket(_)) => Screen::Ticket,
        Entry::Link(Link::Sale(_)) => Screen::SaleRecord,
        Entry::Link(Link::Shift(_)) => Screen::ShiftRecord,
        Entry::Link(Link::Receipt(_)) => Screen::Receipt,
        Entry::Link(Link::DayReport(..)) => Screen::DayReport,
        Entry::Link(Link::InitialStock(_)) => Screen::InitialStockRecord,
        Entry::Link(Link::FrontDesk(kind, ..)) => front_screen(kind),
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
    let linked_receipt = match &entry {
        Entry::Link(Link::Receipt(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_day_report = match &entry {
        Entry::Link(Link::DayReport(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_initial_stock = match &entry {
        Entry::Link(Link::InitialStock(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_front = match &entry {
        Entry::Link(Link::FrontDesk(kind, id, section)) => {
            Some((kind.clone(), id.clone(), section.clone()))
        }
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut ticket_text = use_signal(|| linked_ticket.clone().unwrap_or_default());
    let mut ticket_id = use_signal(|| linked_ticket.clone());
    let mut sale_text = use_signal(|| linked_sale.clone().unwrap_or_default());
    let mut sale_id = use_signal(|| linked_sale.clone());
    let mut shift_text = use_signal(|| linked_shift.clone().unwrap_or_default());
    let mut shift_id = use_signal(|| linked_shift.clone());
    let mut receipt_text = use_signal(|| linked_receipt.clone().unwrap_or_default());
    let mut receipt_id = use_signal(|| linked_receipt.clone());
    let mut day_report_text = use_signal(|| {
        linked_day_report
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut day_report_id = use_signal(|| linked_day_report.clone().map(|(id, _)| id));
    let mut day_report_section = use_signal(|| {
        linked_day_report
            .clone()
            .map(|(_, section)| section)
            .unwrap_or_default()
    });
    let mut initial_text = use_signal(|| linked_initial_stock.clone().unwrap_or_default());
    let mut initial_id = use_signal(|| linked_initial_stock.clone());
    let mut front_link = use_signal(|| linked_front.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let _seen_route = route_tick;
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                front_link.set(None);
                match link {
                    Some(Link::Ticket(id)) => {
                        ticket_text.set(id.clone());
                        ticket_id.set(Some(id));
                    }
                    Some(Link::Sale(id)) => {
                        sale_text.set(id.clone());
                        sale_id.set(Some(id));
                    }
                    Some(Link::Shift(id)) => {
                        shift_text.set(id.clone());
                        shift_id.set(Some(id));
                    }
                    Some(Link::Receipt(id)) => {
                        receipt_text.set(id.clone());
                        receipt_id.set(Some(id));
                    }
                    Some(Link::DayReport(id, section)) => {
                        day_report_text.set(id.clone());
                        day_report_id.set(Some(id));
                        day_report_section.set(section);
                    }
                    Some(Link::InitialStock(id)) => {
                        initial_text.set(id.clone());
                        initial_id.set(Some(id));
                    }
                    Some(Link::FrontDesk(kind, id, section)) => {
                        front_link.set(Some((kind, id, section)));
                    }
                    None => {}
                }
            }
        }
    });
    let active = *screen.read();
    let open_ticket = ticket_id.read().clone();
    let open_sale = sale_id.read().clone();
    let open_shift = shift_id.read().clone();
    let open_day_report = day_report_id.read().clone();
    let open_day_report_section = day_report_section.read().clone();
    let open_initial = initial_id.read().clone();
    let open_receipt = receipt_id.read().clone();
    let open_front = front_link.read().clone();
    let open_sale = open_sale.or_else(|| front_id(&open_front, "pos_sale"));
    let open_shift = open_shift.or_else(|| front_id(&open_front, "pos_shift"));
    let open_receipt = open_receipt.or_else(|| front_id(&open_front, "pos_receipt"));
    let open_initial = open_initial.or_else(|| front_id(&open_front, "pos_initial_stock"));
    let open_day_report = open_day_report.or_else(|| front_id(&open_front, "pos_day_report"));
    let open_day_report_section = match &open_front {
        Some((kind, id, section))
            if kind == "pos_day_report"
                && open_day_report.as_deref() == Some(id.as_str()) =>
        {
            section.clone()
        }
        _ => open_day_report_section,
    };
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
                div { key: "{slug}-pos-ticket-{id}",
                    TicketView { port: view.clone(), id: id.clone() }
                }
            }
        },
        Screen::SaleRecord => rsx! {
            { lookup("Sale record", "Open sale record", sale_text, sale_id) }
            if let Some(id) = &open_sale {
                div { key: "{slug}-pos-sale-record-{id}",
                    if let Some(section) = front_matches(&open_front, "pos_sale", id) {
                        FrontDeskRecordView { port: view.clone(), slug: slug.clone(), kind: "pos_sale".to_owned(), id: id.clone(), section }
                    } else {
                        SaleRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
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
                div { key: "{slug}-pos-shift-record-{id}",
                    if let Some(section) = front_matches(&open_front, "pos_shift", id) {
                        FrontDeskRecordView { port: view.clone(), slug: slug.clone(), kind: "pos_shift".to_owned(), id: id.clone(), section }
                    } else {
                        ShiftRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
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
                div { key: "{slug}-pos-day-report-{id}-{open_day_report_section}",
                    if let Some(section) = front_matches(&open_front, "pos_day_report", id) {
                        FrontDeskRecordView { port: view.clone(), slug: slug.clone(), kind: "pos_day_report".to_owned(), id: id.clone(), section }
                    } else {
                        DayReportView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_day_report_section.clone() }
                    }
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
                div { key: "{slug}-pos-initial-stock-record-{id}",
                    if let Some(section) = front_matches(&open_front, "pos_initial_stock", id) {
                        FrontDeskRecordView { port: view.clone(), slug: slug.clone(), kind: "pos_initial_stock".to_owned(), id: id.clone(), section }
                    } else {
                        InitialStockRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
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
                div { key: "{slug}-pos-receipt-{id}",
                    if let Some(section) = front_matches(&open_front, "pos_receipt", id) {
                        FrontDeskRecordView { port: view.clone(), slug: slug.clone(), kind: "pos_receipt".to_owned(), id: id.clone(), section }
                    } else {
                        ReceiptView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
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
    use super::{
        Entry, Gate, Link, Screen, clean_id, entry_for, follow, gate, id_ok, port_scope, stamp, stamp_user,
    };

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
    fn stamp_user_prefers_live_user_and_falls_back_to_pos_user() {
        assert_eq!(
            stamp_user(Some("live-user"), Some("env-user".to_owned())),
            Some("live-user".to_owned())
        );
        assert_eq!(
            stamp_user(None, Some("env-user".to_owned())),
            Some("env-user".to_owned())
        );
        assert_eq!(
            stamp_user(Some(""), Some("env-user".to_owned())),
            Some("env-user".to_owned())
        );
        assert_eq!(stamp_user(None, None), None);
        assert_eq!(stamp_user(Some("bad\nuser"), Some("env-user".to_owned())), Some("env-user".to_owned()));
        assert_eq!(stamp_user(None, Some("bad\nuser".to_owned())), None);
        assert_eq!(stamp_user(None, Some("a".repeat(257))), None);
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_pos_fetch() {
        let source = include_str!("pos.rs");
        let start = source.find("pub fn PosStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let resolved = mount.find("resolve_context").expect("resolved context");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpPosPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < resolved && resolved < gate_at);
        assert!(boot < gate_at && gate_at < port && port < view);
        assert_eq!(mount.matches("crate::select::use_bound_context(&stand)").count(), 1);
        assert!(mount.contains("crate::select::resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".ok()\n        .flatten()"));
        assert!(!mount.contains("live_context(&stand.base"));
        assert!(!mount.contains("fn live_context"));
        let shared = include_str!("select.rs");
        assert!(shared.contains("fn use_bound_context"));
        assert!(shared.contains("pub(crate) fn company_selector"));
        assert!(shared.contains("bootstrap_denied(&mut inbox)"));
        assert!(shared.contains("with_requested_company"));
        assert!(shared.contains("cached.company != current.company"));
        assert!(shared.contains("(None, None, true)"));
        let bound_at = shared.find("pub(crate) fn use_bound_context").expect("bound");
        let bound = &shared[bound_at..];
        let bound_end = bound.find("#[cfg(target_arch = \"wasm32\")]").expect("bound end");
        let bound_body = &bound[..bound_end];
        assert!(bound_body.contains("live_context(&initial.base, &initial.slug, &initial.headers)"));
        assert!(bound_body.contains("bound_value(&cached.0, &current, &cached.1)"));
        assert!(mount.contains(".with_context(stamp(context))"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }

    #[test]
    fn live_mismatch_or_denied_bootstrap_closes_pos_gate_before_port() {
        let selected = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let revoked =
            crate::select::resolve_context(Some(selected.clone()), Some(selected.clone()), true)
                .ok()
                .flatten();
        assert_eq!(gate(revoked), Gate::SignInRequired);
        for live in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
        ] {
            let mismatched =
                crate::select::resolve_context(Some(live), Some(selected.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(mismatched), Gate::SignInRequired);
        }
        let agreed =
            crate::select::resolve_context(Some(selected.clone()), Some(selected), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(agreed) else {
            panic!("agreeing live context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
    }

    #[test]
    fn contested_stamp_or_version_change_fails_closed_and_sparse_live_fills_from_selected() {
        let selected = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context")
        .with_module("pos")
        .with_destination("pos")
        .with_proof("proof-a".to_owned());
        for contested in [
            selected.clone().with_module("sales"),
            selected.clone().with_destination("sales"),
            selected.clone().with_proof("proof-b".to_owned()),
        ] {
            let resolved =
                crate::select::resolve_context(Some(contested), Some(selected.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(resolved), Gate::SignInRequired);
        }
        let version_changed = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            3,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context")
        .with_module("pos")
        .with_destination("pos")
        .with_proof("proof-a".to_owned());
        let resolved =
            crate::select::resolve_context(Some(version_changed), Some(selected.clone()), false)
                .ok()
                .flatten();
        assert_eq!(gate(resolved), Gate::SignInRequired);
        let sparse_live = erpx_client::Context::new("co-acme", "as-7", 4, 9, None, None)
            .expect("context");
        let resolved =
            crate::select::resolve_context(Some(sparse_live), Some(selected.clone()), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(resolved) else {
            panic!("sparse agreeing live context must fill from the selected context");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 9);
        assert_eq!(open.branch(), Some("main"));
        assert_eq!(open.department(), Some("ops"));
        assert_eq!(open.proof(), Some("proof-a"));
        let stamped = stamp(open);
        assert_eq!(stamped.module(), Some("pos"));
        assert_eq!(stamped.destination(), Some("pos"));
        let fallback_only =
            crate::select::resolve_context(None, Some(selected.clone()), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(fallback_only) else {
            panic!("undenied cached selection must open when no live context answered");
        };
        assert_eq!(open.company(), "co-acme");
        let denied_fallback =
            crate::select::resolve_context(None, Some(selected), true)
                .ok()
                .flatten();
        assert_eq!(gate(denied_fallback), Gate::SignInRequired);
    }

    #[test]
    fn lookup_gate_rejects_blank_and_long_text() {
        assert!(erpx_pos_product_ui::screens::lookup_ready("S-1"));
        assert!(erpx_pos_product_ui::screens::lookup_ready("  S-1  "));
        assert!(!erpx_pos_product_ui::screens::lookup_ready(""));
        assert!(!erpx_pos_product_ui::screens::lookup_ready("   "));
        assert!(!erpx_pos_product_ui::screens::lookup_ready(
            &"x".repeat(101)
        ));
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
        assert_eq!(entry_for("acme", Some("/pos/acme".to_owned())), Entry::Nav);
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
            entry_for("acme", Some(format!("/pos/acme/sale/{}", "x".repeat(101)))),
            Entry::Unavailable
        );
    }

    #[test]
    fn same_window_navigation_follows_the_new_entry() {
        let first = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let second = entry_for("acme", Some("/pos/acme/ticket/t-2".to_owned()));
        assert_eq!(
            follow(&first, &second),
            Some((Screen::Ticket, Some(Link::Ticket("t-2".to_owned()))))
        );
        let next_sale = entry_for("acme", Some("/pos/acme/sale/s-2".to_owned()));
        assert_eq!(
            follow(&first, &next_sale),
            Some((Screen::SaleRecord, Some(Link::Sale("s-2".to_owned()))))
        );
        let next_shift = entry_for("acme", Some("/pos/acme/shift/sh-2".to_owned()));
        assert_eq!(
            follow(&first, &next_shift),
            Some((Screen::ShiftRecord, Some(Link::Shift("sh-2".to_owned()))))
        );
        let root = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(follow(&second, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/pos/other/sale/s-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        assert_eq!(follow(&Entry::Nav, &foreign), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::SaleRecord, Some(Link::Sale("s-1".to_owned()))))
        );
    }

    #[test]
    fn second_window_rejects_first_window_record_links() {
        for route in [
            "/pos/acme/ticket/s-1",
            "/pos/acme/sale/s-1",
            "/pos/acme/shift/sh-1",
            "/pos/acme/receipt/s-1",
            "/pos/acme/day-report/2026-01-01",
            "/pos/acme/initial-stock/i-1",
        ] {
            assert_eq!(
                entry_for("northstar", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/pos/northstar/ticket/s-1?tab=lines".to_owned())
            ),
            Entry::Link(Link::Ticket("s-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/pos/northstar/sale/s-1#lines".to_owned())
            ),
            Entry::Link(Link::Sale("s-1".to_owned()))
        );
        assert_eq!(
            entry_for("northstar", Some("/pos/northstar/shift/sh-1".to_owned())),
            Entry::Link(Link::Shift("sh-1".to_owned()))
        );
    }

    #[test]
    fn receipt_day_report_and_initial_stock_links_open_typed_records() {
        assert_eq!(
            entry_for("acme", Some("/pos/acme/receipt/s-1".to_owned())),
            Entry::Link(Link::Receipt("s-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/day-report/2026-01-01".to_owned())),
            Entry::Link(Link::DayReport("2026-01-01".to_owned(), String::new()))
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/initial-stock/i-1".to_owned())),
            Entry::Link(Link::InitialStock("i-1".to_owned()))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let receipt = entry_for("acme", Some("/pos/acme/receipt/s-1".to_owned()));
        assert_eq!(
            follow(&nav, &receipt),
            Some((Screen::Receipt, Some(Link::Receipt("s-1".to_owned()))))
        );
        let day_report = entry_for("acme", Some("/pos/acme/day-report/2026-01-01".to_owned()));
        assert_eq!(
            follow(&receipt, &day_report),
            Some((
                Screen::DayReport,
                Some(Link::DayReport("2026-01-01".to_owned(), String::new()))
            ))
        );
        let initial = entry_for("acme", Some("/pos/acme/initial-stock/i-1".to_owned()));
        assert_eq!(
            follow(&day_report, &initial),
            Some((
                Screen::InitialStockRecord,
                Some(Link::InitialStock("i-1".to_owned()))
            ))
        );
        assert_eq!(follow(&initial, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&initial, &initial), None);
        for route in [
            "/pos/other/receipt/s-1",
            "/pos/other/day-report/2026-01-01",
            "/pos/other/initial-stock/i-1",
            "/pos/acme/receipt/has space",
            "/pos/acme/day-report/",
            "/pos/acme/initial-stock",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        let foreign = entry_for("acme", Some("/pos/other/receipt/s-1".to_owned()));
        assert_eq!(follow(&receipt, &foreign), None);
        assert_eq!(
            follow(&foreign, &receipt),
            Some((Screen::Receipt, Some(Link::Receipt("s-1".to_owned()))))
        );
    }

    #[test]
    fn pos_report_holdings_links_open_the_overview_section() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/records/pos_report/r-1/overview".to_owned())
            ),
            Entry::Link(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/records/pos_report/r-1".to_owned())
            ),
            Entry::Link(Link::DayReport("r-1".to_owned(), String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/records/pos_report/r-1/overview?tab=lines".to_owned())
            ),
            Entry::Link(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/pos/records/pos_report/r-9/overview#lines".to_owned())
            ),
            Entry::Link(Link::DayReport("r-9".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pos".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/home".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/records/other_kind/r-1/overview".to_owned())
            ),
            Entry::Nav
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let overview = entry_for(
            "acme",
            Some("/holdings/acme/pos/records/pos_report/r-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &overview),
            Some((
                Screen::DayReport,
                Some(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
            ))
        );
        let bare = entry_for(
            "acme",
            Some("/holdings/acme/pos/records/pos_report/r-1".to_owned()),
        );
        assert_eq!(
            follow(&overview, &bare),
            Some((
                Screen::DayReport,
                Some(Link::DayReport("r-1".to_owned(), String::new()))
            ))
        );
        assert_eq!(follow(&overview, &overview), None);
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_report(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("pos_report_section_ok(section)"));
        assert!(production.contains("DayReportRecord(port.0, slug, id, section)"));
        assert!(!production.contains("DayReportRecord(port.0, slug, id, String::new())"));
    }

    #[test]
    fn pos_report_holdings_links_fail_closed_on_wrong_scope_section_or_escape() {
        for route in [
            "/holdings/other/pos/records/pos_report/r-1/overview",
            "/holdings//pos/records/pos_report/r-1/overview",
            "/holdings/acme/pos/records/pos_report",
            "/holdings/acme/pos/records/pos_report/",
            "/holdings/acme/pos/records/pos_report/r-1/",
            "/holdings/acme/pos/records/pos_report/r-1/details",
            "/holdings/acme/pos/records/pos_report/r-1/Overview",
            "/holdings/acme/pos/records/pos_report/r-1/overview/extra",
            "/holdings/acme/pos/records/pos_report/r%2D1/overview",
            "/holdings/acme/pos/records/pos_report/r%2F1/overview",
            "/holdings/acme/pos/records/pos_report/r%5C1/overview",
            "/holdings/acme/pos/records/pos_report/r%201/overview",
            "/holdings/acme/pos/records/pos_report/%2e%2e/overview",
            "/holdings/acme/pos/records/pos_report/..",
            "/holdings/acme/pos/records/pos_report/a..b/overview",
            "/holdings/acme/pos/records/pos_report/caf%C3%A9/overview",
            "/holdings/acme/pos/records/pos_report/café/overview",
            "/holdings/acme/pos/records/pos_report/has space/overview",
            "/holdings/acme/pos/records/pos_report/r-1/over%76iew",
            "/holdings/acme/pos/records/pos_report/r-1/%6fverview",
            "/holdings/ac%6de/pos/records/pos_report/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pos/records/pos_report/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        let overview = entry_for(
            "acme",
            Some("/holdings/acme/pos/records/pos_report/r-1/overview".to_owned()),
        );
        let rejected = entry_for(
            "acme",
            Some("/holdings/acme/pos/records/pos_report/r-1/details".to_owned()),
        );
        assert_eq!(follow(&overview, &rejected), None);
        assert_eq!(
            follow(&rejected, &overview),
            Some((
                Screen::DayReport,
                Some(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert!(!id_ok("%2e%2e"));
        assert!(!id_ok("café"));
        assert!(!id_ok("r%2F1"));
        for route in [
            "/holdings//pos/records/pos_report/r-1/overview",
            "/holdings//pos/records/pos_report/r-1",
            "/holdings//@record/pos/records/pos_report/r-1/overview",
        ] {
            assert_eq!(
                entry_for("", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pos/records/other_kind/r-1/overview".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(entry_for("", Some("/holdings//pos".to_owned())), Entry::Nav);
        let denied = entry_for(
            "",
            Some("/holdings//pos/records/pos_report/r-1/overview".to_owned()),
        );
        assert_eq!(follow(&overview, &denied), None);
        assert_eq!(
            follow(&denied, &overview),
            Some((
                Screen::DayReport,
                Some(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn pos_report_record_pane_section_opens_only_for_the_scoped_holding() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pos/records/pos_report/r-1/overview".to_owned())
            ),
            Entry::Link(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pos/records/pos_report/r-1".to_owned())
            ),
            Entry::Link(Link::DayReport("r-1".to_owned(), String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/pos/records/pos_report/r-1/overview?tab=lines#top"
                        .to_owned()
                )
            ),
            Entry::Link(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/pos/records/pos_report/r-1/overview?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/pos/records/pos_report/r-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &pane),
            Some((
                Screen::DayReport,
                Some(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
            ))
        );
        for route in [
            "/holdings/other/@record/pos/records/pos_report/r-1/overview",
            "/holdings/acme/@record/pos/records/pos_report",
            "/holdings/acme/@record/pos/records/pos_report/",
            "/holdings/acme/@record/pos/records/pos_report/r-1/",
            "/holdings/acme/@record/pos/records/pos_report/r-1/details",
            "/holdings/acme/@record/pos/records/pos_report/r-1/Overview",
            "/holdings/acme/@record/pos/records/pos_report/r-1/overview/extra",
            "/holdings/acme/@record/pos/records/pos_report/r%2F1/overview",
            "/holdings/acme/@record/pos/records/pos_report/r-1/overview?recordSection=history",
            "/holdings/acme/@record/pos/records/pos_report/r-1?section=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/other/records/pos_report/r-1/overview".to_owned())
            ),
            Entry::Nav
        );
        let rejected = entry_for(
            "acme",
            Some("/holdings/acme/@record/pos/records/pos_report/r-1/details".to_owned()),
        );
        assert_eq!(follow(&pane, &rejected), None);
        assert_eq!(
            follow(&rejected, &pane),
            Some((
                Screen::DayReport,
                Some(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
            ))
        );
        let source = include_str!("pos.rs");
        let start = source.find("pub fn PosStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("gate");
        let port_at = mount.find("HttpPosPort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        assert!(gate_at < port_at && port_at < entry_at);
        assert!(mount.contains(
            "DayReportView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_day_report_section.clone() }"
        ));
        assert!(source[..tests_at].contains("Some(&\"@record\")"));
    }

    #[test]
    fn department_front_desk_pos_records_open_and_foreign_scope_fails_closed() {
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_entry/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
        for route in [
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r-1/over%76iew",
            "/front/other/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r-1/overview",
            "/front//co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r-1",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/branches//departments/operations/front-desk/records/pms_record/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        let denied = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/details"
                    .to_owned()
            ),
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(follow(&nav, &denied), None);
        assert_eq!(follow(&denied, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn front_desk_pos_report_link_opens_day_report_overview() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::FrontDesk(
                "pos_day_report".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/overview?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::FrontDesk(
                "pos_day_report".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/overview?tab=lines#top"
                        .to_owned()
                )
            ),
            Entry::Link(Link::FrontDesk(
                "pos_day_report".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/front/northstar/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-9/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::FrontDesk(
                "pos_day_report".to_owned(),
                "r-9".to_owned(),
                "overview".to_owned()
            ))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let linked = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::DayReport,
                Some(Link::FrontDesk(
                    "pos_day_report".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&linked, &linked), None);
        assert_eq!(follow(&linked, &nav), Some((Screen::Home, None)));
        for route in [
            "/front/other/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/details",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/Overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/over%76iew",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r%2F1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pms_record/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        let rejected = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/r-1/details"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&linked, &rejected), None);
        assert_eq!(
            follow(&rejected, &linked),
            Some((
                Screen::DayReport,
                Some(Link::FrontDesk(
                    "pos_day_report".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_front_desk(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("day_report_query(entry_for_front_desk(path, slug), &raw)"));
        assert!(production.contains("front_desk_record_ok(owner_kind, parts[13])"));
        assert!(production.contains("DayReportRecord(port.0, slug, id, section)"));
        assert!(production.contains("FrontDeskRecord(port.0, slug, kind, id, section)"));
        assert!(production.contains("front_matches(&open_front, \"pos_day_report\", id)"));
    }

    #[test]
    fn front_desk_links_open_all_pos_kinds_and_reject_duplicate_or_malformed_sections() {
        for (kind, screen) in [
            ("pos_sale", Screen::SaleRecord),
            ("pos_shift", Screen::ShiftRecord),
            ("pos_receipt", Screen::Receipt),
            ("pos_initial_stock", Screen::InitialStockRecord),
        ] {
            let route = format!(
                "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/{kind}/r-1/overview"
            );
            let linked = entry_for("acme", Some(route));
            assert_eq!(
                linked,
                Entry::Link(Link::FrontDesk(
                    kind.to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                )),
                "{kind}"
            );
            let nav = entry_for("acme", Some("/pos/acme".to_owned()));
            assert_eq!(
                follow(&nav, &linked),
                Some((
                    screen,
                    Some(Link::FrontDesk(
                        kind.to_owned(),
                        "r-1".to_owned(),
                        "overview".to_owned()
                    ))
                )),
                "{kind}"
            );
        }
        for route in [
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/overview?recordSection=overview&section=overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/overview?recordSection=overview&recordSection=overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/overview?recordSection=over%zz",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/details",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_bogus/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/overview?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
    }

    #[test]
    fn back_forward_uses_shared_route_tick_before_gate_without_reset() {
        let source = include_str!("pos.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn PosStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert_eq!(
            mount.matches("crate::select::use_route_tick()").count(),
            1
        );
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        assert!(hook_at < gate_at && gate_at < entry_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        let first = entry_for("acme", Some("/pos/acme/ticket/t-1".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let foreign = entry_for("acme", Some("/pos/other/ticket/t-1".to_owned()));
        assert_eq!(follow(&first, &foreign), None);
        let moved = entry_for("acme", Some("/pos/acme/ticket/t-2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Ticket, Some(Link::Ticket("t-2".to_owned()))))
        );
    }

    #[test]
    fn port_scope_stable_until_user_header_slug_or_context_changes() {
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "co-acme".to_owned(),
        )];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &[], &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope(
                "https://api.example.test",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "beacon",
                &headers,
                &context,
                Some("u-1")
            )
        );
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
    }

    #[test]
    fn standalone_mount_keeps_one_memoized_pos_port_until_scope_changes() {
        let source = include_str!("pos.rs");
        let start = source.find("pub fn PosStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(mount.matches("HttpPosPort::new").count(), 1);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(mount.contains("held_user.as_deref()"));
        assert!(mount.contains("current.0.as_ref() != Some(&scope)"));
        assert!(mount.contains("memoized pos port"));
        let memo_at = mount.find("use_signal({").expect("port memo");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let build_at = mount
            .find("current.0.as_ref() != Some(&scope)")
            .expect("scope check");
        let port_at = mount.find("HttpPosPort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        assert!(memo_at < gate_return_at);
        assert!(gate_return_at < build_at && build_at < port_at);
        assert!(port_at < entry_at);
        assert!(mount.contains(".with_context(stamp(context))"));
        assert!(mount.contains(".with_context_user(user_id)"));
    }

    #[test]
    fn day_report_section_query_binds_overview_and_rejects_conflicts() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/pos/acme/day-report/2026-01-01?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::DayReport(
                "2026-01-01".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/pos/acme/day-report/2026-01-01?section=overview&tab=lines".to_owned())
            ),
            Entry::Link(Link::DayReport(
                "2026-01-01".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/records/pos_report/r-1?record%53ection=over%76iew".to_owned())
            ),
            Entry::Link(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/records/pos_report/r-1/overview?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::DayReport("r-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/pos/acme/day-report/2026-01-01?tab=lines".to_owned())
            ),
            Entry::Link(Link::DayReport("2026-01-01".to_owned(), String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/pos/acme/day-report/2026-01-01#recordSection=history".to_owned())
            ),
            Entry::Link(Link::DayReport("2026-01-01".to_owned(), String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/pos/acme/ticket/s-1?recordSection=history".to_owned())
            ),
            Entry::Link(Link::Ticket("s-1".to_owned()))
        );
        for route in [
            "/pos/acme/day-report/2026-01-01?recordSection=history",
            "/pos/acme/day-report/2026-01-01?recordSection=Overview",
            "/pos/acme/day-report/2026-01-01?recordSection=",
            "/pos/acme/day-report/2026-01-01?recordSection",
            "/pos/acme/day-report/2026-01-01?recordSection=%zz",
            "/pos/acme/day-report/2026-01-01?recordSection=overview&recordSection=overview",
            "/pos/acme/day-report/2026-01-01?recordSection=overview&section=overview",
            "/pos/acme/day-report/2026-01-01?section=overview&record%53ection=overview",
            "/pos/acme/day-report/2026-01-01?record%53ection=history",
            "/holdings/acme/pos/records/pos_report/r-1/overview?recordSection=history",
            "/holdings/acme/pos/records/pos_report/r-1?section=history",
            "/holdings/acme/pos/records/pos_report/r-1?recordSection=overview&recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        let bad = entry_for(
            "acme",
            Some("/pos/acme/day-report/2026-01-01?recordSection=history".to_owned()),
        );
        let good = entry_for(
            "acme",
            Some("/pos/acme/day-report/2026-01-01?recordSection=overview".to_owned()),
        );
        assert_eq!(follow(&good, &bad), None);
        assert_eq!(
            follow(&bad, &good),
            Some((
                Screen::DayReport,
                Some(Link::DayReport(
                    "2026-01-01".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
    }

    #[test]
    fn branch_reservations_pms_owned_links_stay_nav_and_pos_claims_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/reservations".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/branches/main/reservations".to_owned())
            ),
            Entry::Nav
        );
        for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            let route = format!(
                "/front/acme/co-acme/pms/branches/main/reservations/records/{kind}/r-1/overview"
            );
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{kind}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r-1/overview?tab=lines"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pos/branches/main/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/reservations/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r-1",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/has space/overview",
            "/front/other/co-acme/pms/branches/main/reservations/records/pms_record/r-1/overview",
            "/front//co-acme/pms/branches/main/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/reservations/records/pms_record/r-1/overview?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(
                    "/front//co-acme/pms/branches/main/reservations/records/pms_record/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let owned = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&nav, &owned), None);
        let rejected = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/reservations/records/pms_record/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production
            .contains("fn entry_for_reservations(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(7) == Some(&\"reservations\")"));
        assert!(production.contains("\"pms_hotel_record\""));
    }

    #[test]
    fn night_audit_pms_owned_links_stay_nav_and_pos_claims_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/night-audit"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            let route = format!(
                "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/{kind}/r-1/overview"
            );
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{kind}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/overview?tab=lines"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pos/branches/main/departments/operations/night-audit/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/night-audit/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/night-audit/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/night-audit/records/pos_sale/r-1/overview?recordSection=overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/has space/overview",
            "/front/other/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/overview",
            "/front//co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches//departments/operations/night-audit/records/pms_record/r-1/overview",
            "/front/acme/co-acme/erp/branches/main/departments/operations/night-audit/records/pms_record/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(
                    "/front//co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let owned = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&sale, &owned), Some((Screen::Home, None)));
        let rejected = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/night-audit/records/pos_sale/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&sale, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_night_audit(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(9) == Some(&\"night-audit\")"));
        assert!(production.contains("\"pms_hotel_record\""));
    }

    #[test]
    fn holding_scope_link_opens_pos_home_and_fails_closed_on_foreign_scope() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pos/holding".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/holding?tab=sale#top".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/front/northstar/co-acme/pos/holding".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/holding".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pos/holding/sale".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pos".to_owned())),
            Entry::Nav
        );
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let holding = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/holding".to_owned()),
        );
        assert_eq!(follow(&sale, &holding), Some((Screen::Home, None)));
        assert_eq!(follow(&holding, &holding), None);
        for route in [
            "/front/other/co-acme/pos/holding",
            "/front//co-acme/pos/holding",
            "/front/acme//pos/holding",
            "/front/acme/co acme/pos/holding",
            "/front/acme/co%2Facme/pos/holding",
            "/front/acme/../pos/holding",
            "/front/acme/a..b/pos/holding",
            "/front/acme/co-acme/erp/holding",
            "/front/acme/co-acme/POS/holding",
            "/front/acme/co-acme/%70os/holding",
            "/front/acme/co-acme//holding",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/{}/pos/holding",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pos/holding".to_owned())),
            Entry::Unavailable
        );
        let rejected =
            entry_for("acme", Some("/front/other/co-acme/pos/holding".to_owned()));
        assert_eq!(follow(&sale, &rejected), None);
        assert_eq!(follow(&rejected, &holding), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_holding(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(5) == Some(&\"holding\")"));
        assert!(production.contains("HomeView { port: view.clone(), slug: slug.clone() }"));
    }
}
