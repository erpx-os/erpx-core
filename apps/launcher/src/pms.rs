use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pms_product_ui::{
    Cashier, DocumentRecordSection, FRONT_NO_LOCATION_TEXT, FrontAccess, FrontCompanyChoice,
    GuestAccounts, Guests, Housekeeping, HttpPmsPort, Import, Inventory, NightAudit, PmsHome,
    PmsPort, PmsRefundRecord, Reports, ReservationRecord, Reservations, RoomList, RoomRecord,
    Settings, StayList, StayRecord, Today, authorized_front_companies, document_record_section_ok,
    front_access_decision, front_company_href, front_remembered_allowed,
};
use erpx_pms_product_ui::port::{SessionFrontChoice, session_front_choice};
use crate::select::{Gate, gate};

#[derive(Clone)]
struct Port(Arc<dyn PmsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Today,
    Rooms,
    Room,
    Stays,
    Stay,
    Reservations,
    Reservation,
    Document,
    Refund,
    Accounts,
    Guests,
    Housekeeping,
    NightAudit,
    Cashier,
    Inventory,
    Reports,
    Settings,
    Import,
}

impl Screen {
    fn all() -> [Screen; 19] {
        [
            Screen::Home,
            Screen::Today,
            Screen::Rooms,
            Screen::Room,
            Screen::Stays,
            Screen::Stay,
            Screen::Reservations,
            Screen::Reservation,
            Screen::Document,
            Screen::Refund,
            Screen::Accounts,
            Screen::Guests,
            Screen::Housekeeping,
            Screen::NightAudit,
            Screen::Cashier,
            Screen::Inventory,
            Screen::Reports,
            Screen::Settings,
            Screen::Import,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "pms-home",
            Screen::Today => "pms-today",
            Screen::Rooms => "pms-rooms",
            Screen::Room => "pms-room",
            Screen::Stays => "pms-stays",
            Screen::Stay => "pms-stay",
            Screen::Reservations => "pms-reservations",
            Screen::Reservation => "pms-reservation",
            Screen::Document => "pms-document",
            Screen::Refund => "pms-refund",
            Screen::Accounts => "pms-accounts",
            Screen::Guests => "pms-guests",
            Screen::Housekeeping => "pms-housekeeping",
            Screen::NightAudit => "pms-night-audit",
            Screen::Cashier => "pms-cashier",
            Screen::Inventory => "pms-inventory",
            Screen::Reports => "pms-reports",
            Screen::Settings => "pms-settings",
            Screen::Import => "pms-import",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Today => "Today",
            Screen::Rooms => "Rooms",
            Screen::Room => "Room",
            Screen::Stays => "Stays",
            Screen::Stay => "Stay",
            Screen::Reservations => "Reservations",
            Screen::Reservation => "Reservation",
            Screen::Document => "Document",
            Screen::Refund => "Refund",
            Screen::Accounts => "Guest accounts",
            Screen::Guests => "Guests",
            Screen::Housekeeping => "Housekeeping",
            Screen::NightAudit => "Night audit",
            Screen::Cashier => "Cashier",
            Screen::Inventory => "Inventory",
            Screen::Reports => "Reports",
            Screen::Settings => "Settings",
            Screen::Import => "Import",
        }
    }
}

const ROOM_MAX: usize = 200;
const STAY_MAX: usize = 128;
const RES_MAX: usize = 128;
const DOC_MAX: usize = 200;
const REFUND_MAX: usize = 128;

fn id_ok(text: &str, max: usize) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= max
        && !text.starts_with('.')
        && !text.ends_with('.')
        && !text.contains("..")
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn clean_id(text: &str, max: usize) -> Option<String> {
    let text = text.trim();
    id_ok(text, max).then(|| text.to_owned())
}

fn stamp(key: &mut String, value: &str) {
    key.push_str(&value.len().to_string());
    key.push(':');
    key.push_str(value);
    key.push('|');
}

fn tenant_key(context: &erpx_client::Context) -> String {
    let mut key = String::new();
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    stamp(&mut key, context.branch().unwrap_or_default());
    stamp(&mut key, context.department().unwrap_or_default());
    key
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Room(String),
    Stay(String),
    Reservation(String),
    Document(String, &'static str),
    Refund(String),
    Shifts,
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
        if let Some(entry) = entry_for_holding_refund(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_record(path, slug) {
            return entry;
        }
        return entry_for_holding_document(path, slug);
    }
    if path == "/front-access" || path == "/front-access/" {
        return Entry::Nav;
    }
    if path.starts_with("/front-access/") {
        return Entry::Unavailable;
    }
    if path.starts_with("/front/") {
        return entry_for_front_rooms(path, slug);
    }
    if !path.starts_with("/pms/") {
        return Entry::Nav;
    }
    if slug.is_empty() {
        return Entry::Unavailable;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "pms" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4
        && parts[0] == ""
        && parts[1] == "pms"
        && parts[2] == slug
        && parts[3] == "shifts"
    {
        return Entry::Link(Link::Shifts);
    }
    if parts.len() == 4
        && parts[0] == ""
        && parts[1] == "pms"
        && parts[2] == slug
        && matches!(parts[3], "document" | "documents")
    {
        return Entry::Link(Link::Document(String::new(), ""));
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "pms"
        && parts[2] == slug
        && matches!(parts[3], "document" | "documents")
    {
        let id = parts[4];
        if id.trim() != id
            || !id_ok(id, DOC_MAX)
            || parts[5].is_empty()
            || !document_record_section_ok(parts[5])
        {
            return Entry::Unavailable;
        }
        let section = if parts[5] == "overview" {
            "overview"
        } else {
            ""
        };
        return Entry::Link(Link::Document(id.to_owned(), section));
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "pms" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let max = match parts[3] {
        "room" => ROOM_MAX,
        "stay" => STAY_MAX,
        "reservation" => RES_MAX,
        "document" | "documents" => DOC_MAX,
        "pms_booking_refund" => REFUND_MAX,
        _ => return Entry::Unavailable,
    };
    let id = parts[4];
    if id.trim() != id || !id_ok(id, max) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "room" => Entry::Link(Link::Room(id.to_owned())),
        "stay" => Entry::Link(Link::Stay(id.to_owned())),
        "reservation" => Entry::Link(Link::Reservation(id.to_owned())),
        "pms_booking_refund" => Entry::Link(Link::Refund(id.to_owned())),
        _ => Entry::Link(Link::Document(id.to_owned(), "")),
    }
}

fn entry_for_holding_refund(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 3
        || parts[1] != "holdings"
        || parts[base + 1] != "records"
        || parts[base + 2] != "pms_booking_refund"
        || parts.len() <= base + 4
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts.len() != base + 5 {
        return Some(Entry::Unavailable);
    }
    let id = parts[base + 3];
    let section = parts[base + 4];
    if id.trim() != id
        || !id_ok(id, REFUND_MAX)
        || section.is_empty()
        || !document_record_section_ok(section)
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::Refund(id.to_owned())))
}

fn entry_for_holding_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || parts[base + 1] != "front-desk"
        || parts[base + 2] != "records"
        || parts[base + 3] != "pms_record"
        || parts.len() <= base + 5
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let id = parts[base + 4];
    let section = parts[base + 5];
    if id.trim() != id
        || !id_ok(id, STAY_MAX)
        || section.is_empty()
        || !document_record_section_ok(section)
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::Stay(id.to_owned())))
}

fn entry_for_holding_document(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 5 || parts[1] != "holdings" || parts[3] != "pms" || parts[4] != "documents" {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() == 5 {
        return Entry::Link(Link::Document(String::new(), ""));
    }
    if parts.len() > 7 {
        return Entry::Unavailable;
    }
    let id = parts[5];
    if id.trim() != id || !id_ok(id, DOC_MAX) {
        return Entry::Unavailable;
    }
    if parts.len() == 7
        && (parts[6].is_empty() || !document_record_section_ok(parts[6]))
    {
        return Entry::Unavailable;
    }
    let section = if parts.len() == 7 && parts[6] == "overview" {
        "overview"
    } else {
        ""
    };
    Entry::Link(Link::Document(id.to_owned(), section))
}

fn entry_for_front_rooms(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 11
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "rooms"
        || parts[8] != "records"
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() != 12 {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Entry::Unavailable;
        }
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Entry::Unavailable;
    }
    let authorized = parts[4] == "pms" && parts[11] == "overview" && parts[9] == "pms_record";
    let legacy = parts[4] == "pms"
        && parts[11] == "overview"
        && matches!(
            parts[9],
            "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        );
    if authorized {
        Entry::Link(Link::Stay(id.to_owned()))
    } else if legacy {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn front_session(
    context: &erpx_client::Context,
    work: Option<&erpx_client::WorkContext>,
    slug: &str,
) -> Option<SessionFrontChoice> {
    session_front_choice(work, slug).filter(|session| session.choice.id == context.company())
}

fn front_choices(
    context: &erpx_client::Context,
    work: Option<&erpx_client::WorkContext>,
    slug: &str,
) -> Vec<FrontCompanyChoice> {
    front_session(context, work, slug)
        .map(|session| vec![session.choice])
        .unwrap_or_default()
}

fn front_locations(
    context: &erpx_client::Context,
    work: Option<&erpx_client::WorkContext>,
    slug: &str,
) -> Vec<String> {
    front_session(context, work, slug)
        .map(|session| vec![session.location])
        .unwrap_or_default()
}

fn front_decision(
    choices: Vec<FrontCompanyChoice>,
    company: &str,
    remembered: Option<String>,
    locations: &[String],
    choose: bool,
) -> FrontAccess {
    let scoped = authorized_front_companies(&choices, &[company.to_owned()]);
    let paths: Vec<&str> = locations.iter().map(|path| path.as_str()).collect();
    if scoped.is_empty() || !locations.iter().any(|path| !path.trim().is_empty()) {
        return FrontAccess::Denied;
    }
    if choose {
        return FrontAccess::Picker(scoped);
    }
    if let Some(target) = &remembered {
        if !front_remembered_allowed(target, &scoped, &paths) {
            return FrontAccess::Picker(scoped);
        }
    }
    front_access_decision(scoped, remembered, &paths, choose)
}

fn front_choose(raw: Option<&str>) -> bool {
    let Some(raw) = raw else {
        return false;
    };
    let Some(start) = raw.find('?') else {
        return false;
    };
    if raw[..start].contains('#') {
        return false;
    }
    let query = &raw[start + 1..];
    let query = query.split('#').next().unwrap_or_default();
    let chooses: Vec<&str> = query
        .split('&')
        .filter(|part| part.starts_with("choose="))
        .collect();
    chooses.len() == 1 && chooses[0] == "choose=1"
}

fn front_remembered(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    fn hex(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let high = hex(*bytes.get(index + 1)?)?;
                let low = hex(*bytes.get(index + 2)?)?;
                out.push((high << 4) | low);
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    let text = String::from_utf8(out).ok()?;
    if text.is_empty() || text.chars().any(|ch| ch.is_control() || ch == '\\') {
        return None;
    }
    Some(text)
}

fn remembered_front() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let raw = web_sys::window()?
            .document()?
            .cookie()
            .unwrap_or_default();
        let value = raw
            .split(';')
            .filter_map(|part| part.trim().strip_prefix("erpx_front_device_target="))
            .next()?;
        front_remembered(value)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::select::setting("ERPX_PMS_FRONT_REMEMBERED")
            .as_deref()
            .and_then(front_remembered)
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
                Link::Room(_) => Screen::Room,
                Link::Stay(_) => Screen::Stay,
                Link::Reservation(_) => Screen::Reservation,
                Link::Document(..) => Screen::Document,
                Link::Refund(_) => Screen::Refund,
                Link::Shifts => Screen::Cashier,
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
        if let Some(route) = crate::select::setting("ERPX_PMS_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_PMS_ROOM_ID").and_then(|value| clean_id(&value, ROOM_MAX))
    {
        return Some(format!("/pms/{slug}/room/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_PMS_STAY_ID").and_then(|value| clean_id(&value, STAY_MAX))
    {
        return Some(format!("/pms/{slug}/stay/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PMS_RESERVATION_ID")
        .and_then(|value| clean_id(&value, RES_MAX))
    {
        return Some(format!("/pms/{slug}/reservation/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PMS_REFUND_ID")
        .and_then(|value| clean_id(&value, REFUND_MAX))
    {
        return Some(format!("/pms/{slug}/pms_booking_refund/{id}"));
    }
    crate::select::setting("ERPX_PMS_DOCUMENT_ID")
        .and_then(|value| clean_id(&value, DOC_MAX))
        .map(|id| format!("/pms/{slug}/document/{id}"))
}

fn lookup(
    title: &'static str,
    open: &'static str,
    max: usize,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "pms-root",
            section { class: "pms-card", aria_label: "{title}",
                h2 { class: "pms-h2", "{title}" }
                input {
                    class: "pms-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} number or ID",
                    aria_label: "{title} number or ID",
                    oninput: move |evt| text.set(evt.value()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            if let Some(query) = clean_id(&text.read(), max) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    type: "button",
                    disabled: !id_ok(&value, max),
                    onclick: move |_| {
                        if let Some(query) = clean_id(&text.read(), max) {
                            picked.set(Some(query));
                        }
                    },
                    "{open}"
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    PmsHome(port.0, slug)
}

#[component]
fn TodayView(port: Port, slug: String) -> Element {
    Today(port.0, slug)
}

#[component]
fn RoomsView(port: Port, slug: String) -> Element {
    RoomList(port.0, slug)
}

#[component]
fn RoomView(port: Port, slug: String, id: String) -> Element {
    RoomRecord(port.0, slug, id)
}

#[component]
fn StaysView(port: Port, slug: String) -> Element {
    StayList(port.0, slug)
}

#[component]
fn StayView(port: Port, slug: String, id: String) -> Element {
    StayRecord(port.0, slug, id)
}

#[component]
fn ReservationsView(port: Port, slug: String) -> Element {
    Reservations(port.0, slug)
}

#[component]
fn ReservationView(port: Port, slug: String, id: String) -> Element {
    ReservationRecord(port.0, slug, id)
}

#[component]
fn DocumentView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    DocumentRecordSection(port.0, slug, id, section.to_owned())
}

#[component]
fn RefundView(port: Port, slug: String, id: String) -> Element {
    PmsRefundRecord(port.0, slug, id)
}

#[component]
fn AccountsView(port: Port, slug: String) -> Element {
    GuestAccounts(port.0, slug)
}

#[component]
fn GuestsView(port: Port, slug: String) -> Element {
    Guests(port.0, slug)
}

#[component]
fn HousekeepingView(port: Port, slug: String) -> Element {
    Housekeeping(port.0, slug)
}

#[component]
fn NightAuditView(port: Port, slug: String) -> Element {
    NightAudit(port.0, slug)
}

#[component]
fn CashierView(port: Port, slug: String) -> Element {
    Cashier(port.0, slug)
}

#[component]
fn InventoryView(port: Port, slug: String) -> Element {
    Inventory(port.0, slug)
}

#[component]
fn ReportsView(port: Port, slug: String) -> Element {
    Reports(port.0, slug)
}

#[component]
fn SettingsView(port: Port, slug: String) -> Element {
    Settings(port.0, slug)
}

#[component]
fn ImportView(port: Port, slug: String) -> Element {
    Import(port.0, slug)
}

#[component]
pub fn PmsStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("PMS");
    let fallback = crate::select::context("PMS");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let opened = gate(held_context);
    let scoped = match &opened {
        Gate::Open(context) => Some(port_scope(
            &stand.base,
            &stand.slug,
            &stand.headers,
            context,
            held_user.as_deref(),
        )),
        Gate::SignInRequired => None,
    };
    let mut memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn PmsPort>>)
    });
    let work_memo = use_signal({
        let base = stand.base.clone();
        let slug = stand.slug.clone();
        let headers = stand.headers.clone();
        move || crate::select::live_window_context(&base, &slug, &headers).1
    });
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "pms-root",
                section { class: "pms-card", aria_label: "PMS sign in required",
                    h2 { class: "pms-h2", "Sign in required" }
                    p { class: "pms-muted", "Sign in and choose a company workspace to open PMS." }
                }
            }
        };
    };
    let scope = scoped.expect("open gate carries a port scope");
    let tenant = tenant_key(&context);
    let work = work_memo.read().clone().filter(|_| !denied);
    let front = front_decision(
        front_choices(&context, work.as_ref(), &stand.slug),
        context.company(),
        remembered_front(),
        &front_locations(&context, work.as_ref(), &stand.slug),
        front_choose(raw_route(&stand.slug).as_deref()),
    );
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut http = HttpPmsPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context);
        if let Some(user_id) = scope.user.clone() {
            http = http.with_context_user(user_id);
        }
        if let Some(work) = work.clone() {
            http = http.with_work_context(work);
        }
        let built: Arc<dyn PmsPort> = Arc::new(http);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port = memo.read().clone().1.expect("memoized pms port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Room(_)) => Screen::Room,
        Entry::Link(Link::Stay(_)) => Screen::Stay,
        Entry::Link(Link::Reservation(_)) => Screen::Reservation,
        Entry::Link(Link::Document(..)) => Screen::Document,
        Entry::Link(Link::Refund(_)) => Screen::Refund,
        Entry::Link(Link::Shifts) => Screen::Cashier,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_room = match &entry {
        Entry::Link(Link::Room(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_stay = match &entry {
        Entry::Link(Link::Stay(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_reservation = match &entry {
        Entry::Link(Link::Reservation(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_document = match &entry {
        Entry::Link(Link::Document(id, _)) if !id.is_empty() => Some(id.clone()),
        _ => None,
    };
    let linked_document_section = match &entry {
        Entry::Link(Link::Document(_, section)) => *section,
        _ => "",
    };
    let linked_refund = match &entry {
        Entry::Link(Link::Refund(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut room_text = use_signal(|| linked_room.clone().unwrap_or_default());
    let mut room_id = use_signal(|| linked_room.clone());
    let mut stay_text = use_signal(|| linked_stay.clone().unwrap_or_default());
    let mut stay_id = use_signal(|| linked_stay.clone());
    let mut reservation_text = use_signal(|| linked_reservation.clone().unwrap_or_default());
    let mut reservation_id = use_signal(|| linked_reservation.clone());
    let mut document_text = use_signal(|| linked_document.clone().unwrap_or_default());
    let mut document_id = use_signal(|| linked_document.clone());
    let mut document_section = use_signal(|| linked_document_section);
    let mut refund_text = use_signal(|| linked_refund.clone().unwrap_or_default());
    let mut refund_id = use_signal(|| linked_refund.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let _seen_route = route_tick;
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(Link::Room(id)) => {
                        room_text.set(id.clone());
                        room_id.set(Some(id));
                    }
                    Some(Link::Stay(id)) => {
                        stay_text.set(id.clone());
                        stay_id.set(Some(id));
                    }
                    Some(Link::Reservation(id)) => {
                        reservation_text.set(id.clone());
                        reservation_id.set(Some(id));
                    }
                    Some(Link::Document(id, section)) => {
                        document_text.set(id.clone());
                        document_id.set(if id.is_empty() { None } else { Some(id) });
                        document_section.set(section);
                    }
                    Some(Link::Refund(id)) => {
                        refund_text.set(id.clone());
                        refund_id.set(Some(id));
                    }
                    Some(Link::Shifts) => {}
                    None => {}
                }
            }
        }
    });
    let active = *screen.read();
    let open_room = room_id.read().clone();
    let open_stay = stay_id.read().clone();
    let open_reservation = reservation_id.read().clone();
    let open_document = document_id.read().clone();
    let open_document_section = *document_section.read();
    let open_refund = refund_id.read().clone();
    let view = Port(port.clone());
    match &front {
        FrontAccess::Denied => {
            return rsx! {
                div { class: "pms-root",
                    section { class: "pms-card", aria_label: "PMS location unavailable",
                        h2 { class: "pms-h2", "No location available" }
                        p { class: "pms-muted", role: "status", "{FRONT_NO_LOCATION_TEXT}" }
                    }
                }
            };
        }
        FrontAccess::Picker(companies) => {
            let rows: Vec<(String, String)> = companies
                .iter()
                .map(|choice| (choice.label.clone(), front_company_href(choice)))
                .collect();
            return rsx! {
                div { class: "pms-root",
                    section { class: "pms-card", id: "front-company-list", aria_label: "PMS company",
                        h2 { class: "pms-h2", "Choose a company to begin" }
                        div { class: "pms-rows",
                            for (label, href) in rows {
                                a { key: "{href}", class: "pms-row", href: "{href}",
                                    span { class: "pms-row-title", "{label}" }
                                    span { class: "pms-row-sub", "{href}" }
                                }
                            }
                        }
                    }
                }
            };
        }
        FrontAccess::Redirect(_) => {}
    }
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "pms-root",
                section { class: "pms-card", aria_label: "PMS record link unavailable",
                    h2 { class: "pms-h2", "Record link unavailable" }
                    p { class: "pms-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}-{tenant}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Today => rsx! {
            div { key: "{active.key()}-{tenant}",
                TodayView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Rooms => rsx! {
            div { key: "{active.key()}-{tenant}",
                RoomsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Room => rsx! {
            { lookup("Room", "Open room", ROOM_MAX, room_text, room_id) }
            if let Some(id) = &open_room {
                div { key: "pms-room-{tenant}-{id}",
                    RoomView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Stays => rsx! {
            div { key: "{active.key()}-{tenant}",
                StaysView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Stay => rsx! {
            { lookup("Stay", "Open stay", STAY_MAX, stay_text, stay_id) }
            if let Some(id) = &open_stay {
                div { key: "pms-stay-{tenant}-{id}",
                    StayView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Reservations => rsx! {
            div { key: "{active.key()}-{tenant}",
                ReservationsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reservation => rsx! {
            { lookup("Reservation", "Open reservation", RES_MAX, reservation_text, reservation_id) }
            if let Some(id) = &open_reservation {
                div { key: "pms-reservation-{tenant}-{id}",
                    ReservationView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Document => rsx! {
            { lookup("Document", "Open document", DOC_MAX, document_text, document_id) }
            if let Some(id) = &open_document {
                div { key: "pms-document-{tenant}-{id}",
                    DocumentView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_document_section }
                }
            }
        },
        Screen::Refund => rsx! {
            { lookup("Refund", "Open refund", REFUND_MAX, refund_text, refund_id) }
            if let Some(id) = &open_refund {
                div { key: "pms-refund-{tenant}-{id}",
                    RefundView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Accounts => rsx! {
            div { key: "{active.key()}-{tenant}",
                AccountsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Guests => rsx! {
            div { key: "{active.key()}-{tenant}",
                GuestsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Housekeeping => rsx! {
            div { key: "{active.key()}-{tenant}",
                HousekeepingView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NightAudit => rsx! {
            div { key: "{active.key()}-{tenant}",
                NightAuditView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Cashier => rsx! {
            div { key: "{active.key()}-{tenant}",
                CashierView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Inventory => rsx! {
            div { key: "{active.key()}-{tenant}",
                InventoryView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reports => rsx! {
            div { key: "{active.key()}-{tenant}",
                ReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settings => rsx! {
            div { key: "{active.key()}-{tenant}",
                SettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Import => rsx! {
            div { key: "{active.key()}-{tenant}",
                ImportView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        nav { class: "pms-nav", aria_label: "PMS screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "pms-btn" } else { "pms-btn pms-btn-ghost" },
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
mod screen_tests {
    use super::{
        DOC_MAX, Entry, FRONT_NO_LOCATION_TEXT, FrontAccess, FrontCompanyChoice, Gate, Link,
        REFUND_MAX, RES_MAX, ROOM_MAX, STAY_MAX, Screen, clean_id, entry_for,
        document_record_section_ok, follow, front_choose, front_choices, front_company_href,
        front_decision, front_locations, front_remembered, gate, id_ok, port_scope, tenant_key,
    };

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
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("101", ROOM_MAX));
        assert!(id_ok("  stay-1  ", STAY_MAX));
        assert!(id_ok("res:2026.01_1", RES_MAX));
        assert!(id_ok(&"x".repeat(200), ROOM_MAX));
        assert!(id_ok(&"x".repeat(128), STAY_MAX));
        assert!(!id_ok("", ROOM_MAX));
        assert!(!id_ok("   ", ROOM_MAX));
        assert!(!id_ok("room\n1", ROOM_MAX));
        assert!(!id_ok("room 1", ROOM_MAX));
        assert!(!id_ok("room/1", ROOM_MAX));
        assert!(!id_ok(&"x".repeat(201), ROOM_MAX));
        assert!(!id_ok(&"x".repeat(201), DOC_MAX));
        assert!(!id_ok(&"x".repeat(129), STAY_MAX));
        assert!(!id_ok(&"x".repeat(129), RES_MAX));
        assert_eq!(clean_id("  res-1  ", RES_MAX).as_deref(), Some("res-1"));
        assert_eq!(clean_id("", RES_MAX), None);
        assert_eq!(clean_id("   ", RES_MAX), None);
        assert_eq!(clean_id("res 1", RES_MAX), None);
        assert_eq!(clean_id(&"x".repeat(129), RES_MAX), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/pms/acme/room/101".to_owned())),
            Entry::Link(Link::Room("101".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/stay/stay-1".to_owned())),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/reservation/res-1".to_owned())),
            Entry::Link(Link::Reservation("res-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/document/doc-1".to_owned())),
            Entry::Link(Link::Document("doc-1".to_owned(), ""))
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/stay/stay-1?tab=folio".to_owned())),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/pms/acme".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/pms/other/room/101".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/room/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/stay".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pms//acme/room/101".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/room/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("/pms/acme/room/{}", "x".repeat(201)))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("/pms/acme/stay/{}", "x".repeat(129)))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/pms/acme/reservation/{}", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn direct_room_and_booking_links_reject_slash_and_traversal_ids() {
        for raw in [
            "/pms/acme/room/..",
            "/pms/acme/room/.",
            "/pms/acme/room/a..b",
            "/pms/acme/room/.101",
            "/pms/acme/room/101.",
            "/pms/acme/room/../101",
            "/pms/acme/room/a/b",
            "/pms/acme/room//101",
            "/pms/acme/room/101/",
            "/pms/acme/room/%2e%2e",
            "/pms/acme/room/%2E%2E",
            "/pms/acme/room/a%2fb",
            "/pms/acme/room/..%2f101",
            "/pms/acme/room/..\\101",
            "/pms/acme/reservation/..",
            "/pms/acme/reservation/.",
            "/pms/acme/reservation/a..b",
            "/pms/acme/reservation/../res-1",
            "/pms/acme/reservation/res-1/extra",
            "/pms/acme/reservation/res-1/",
            "/pms/acme/reservation/%2e%2e%2fres-1",
            "/pms/acme/reservation/%2e%2e",
            "/pms/acme/reservation/..\\res-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/pms/acme/reservation/res:2026.01_1".to_owned())
            ),
            Entry::Link(Link::Reservation("res:2026.01_1".to_owned()))
        );
        for id in ["..", ".", "../101", "..\\101", "a/b", "a\\b", "%2e%2e", "a..b"] {
            assert!(!id_ok(id, ROOM_MAX), "{id}");
            assert!(!id_ok(id, RES_MAX), "{id}");
            assert_eq!(clean_id(id, ROOM_MAX), None, "{id}");
            assert_eq!(clean_id(id, RES_MAX), None, "{id}");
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
    }

    #[test]
    fn denied_or_contested_bound_context_never_opens_pms() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, assignment, revision, version, None, None)
                .expect("context")
        };
        let live = ctx("co-acme", "as-7", 4, 2);
        let fallback = ctx("co-acme", "as-7", 4, 2);
        let resolve = |held: Option<erpx_client::Context>,
                       env: Option<erpx_client::Context>,
                       denied: bool| {
            gate(
                crate::select::resolve_context(held, env, denied)
                    .ok()
                    .flatten(),
            )
        };
        for denied in [
            resolve(Some(live.clone()), Some(fallback.clone()), true),
            resolve(None, Some(fallback.clone()), true),
            resolve(Some(live.clone()), None, true),
            resolve(None, None, true),
        ] {
            assert_eq!(denied, Gate::SignInRequired);
        }
        for contested in [
            ctx("co-other", "as-7", 4, 2),
            ctx("co-acme", "as-9", 4, 2),
            ctx("co-acme", "as-7", 5, 2),
            ctx("co-acme", "as-7", 4, 3),
        ] {
            assert_eq!(
                resolve(Some(live.clone()), Some(contested.clone()), false),
                Gate::SignInRequired
            );
            assert_eq!(
                resolve(Some(contested), Some(live.clone()), false),
                Gate::SignInRequired
            );
        }
        assert!(matches!(
            resolve(Some(live.clone()), Some(fallback.clone()), false),
            Gate::Open(_)
        ));
        assert!(matches!(
            resolve(None, Some(fallback), false),
            Gate::Open(_)
        ));
        assert!(matches!(resolve(Some(live), None, false), Gate::Open(_)));
        let sparse = ctx("co-acme", "as-7", 4, 2);
        let stamped = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("bangkok".to_owned()),
            Some("front-desk".to_owned()),
        )
        .expect("stamped");
        let Gate::Open(filled) = resolve(Some(sparse.clone()), Some(stamped), false) else {
            panic!("filled branch and department must open the gate");
        };
        assert_eq!(filled.branch(), Some("bangkok"));
        assert_eq!(filled.department(), Some("front-desk"));
        assert_ne!(tenant_key(&filled), tenant_key(&sparse));
    }

    #[test]
    fn tenant_key_changes_on_any_context_stamp_change() {
        let base = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("base");
        let same = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("same");
        let company =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("company");
        let assignment =
            erpx_client::Context::new("co-acme", "as-9", 4, 2, None, None).expect("assignment");
        let revision =
            erpx_client::Context::new("co-acme", "as-7", 5, 2, None, None).expect("revision");
        let version =
            erpx_client::Context::new("co-acme", "as-7", 4, 3, None, None).expect("version");
        let branch = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("bangkok".to_owned()),
            None,
        )
        .expect("branch");
        let other_branch = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("north".to_owned()),
            None,
        )
        .expect("other branch");
        let department = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            None,
            Some("front-desk".to_owned()),
        )
        .expect("department");
        let scoped = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("bangkok".to_owned()),
            Some("front-desk".to_owned()),
        )
        .expect("scoped");
        let split_a =
            erpx_client::Context::new("co-a:b", "c", 4, 2, None, None).expect("split a");
        let split_b =
            erpx_client::Context::new("co-a", "b:c", 4, 2, None, None).expect("split b");
        assert_eq!(tenant_key(&base), tenant_key(&same));
        assert_ne!(tenant_key(&base), tenant_key(&company));
        assert_ne!(tenant_key(&base), tenant_key(&assignment));
        assert_ne!(tenant_key(&base), tenant_key(&revision));
        assert_ne!(tenant_key(&base), tenant_key(&version));
        assert_ne!(tenant_key(&base), tenant_key(&branch));
        assert_ne!(tenant_key(&branch), tenant_key(&other_branch));
        assert_ne!(tenant_key(&base), tenant_key(&department));
        assert_ne!(tenant_key(&branch), tenant_key(&scoped));
        assert_ne!(tenant_key(&department), tenant_key(&scoped));
        assert_ne!(tenant_key(&split_a), tenant_key(&split_b));
    }

    #[test]
    fn branch_or_department_refresh_remounts_every_screen() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("tenant_key(&context)"));
        assert_eq!(mount.matches("key: \"{active.key()}-{tenant}\"").count(), 14);
        assert!(source.contains("context.branch().unwrap_or_default()"));
        assert!(source.contains("context.department().unwrap_or_default()"));
        assert!(
            !mount.contains("key: \"{active.key()}\","),
            "unscoped screen key must not return"
        );
        for detail in [
            "pms-room-{tenant}-{id}",
            "pms-stay-{tenant}-{id}",
            "pms-reservation-{tenant}-{id}",
            "pms-document-{tenant}-{id}",
            "pms-refund-{tenant}-{id}",
        ] {
            assert!(mount.contains(detail), "{detail} must carry the tenant scope");
        }
        assert!(
            !mount.contains("pms-room-{id}"),
            "unscoped room key must not return"
        );
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_pms_fetch() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert!(
            !mount.contains("crate::select::live_context"),
            "mount-only live snapshot must not return"
        );
        assert!(!source[..start].contains("fn live_context"));
        assert!(!source[..start].contains("fn company_selector"));
        let resolved = mount
            .find("resolve_context(held_context, fallback, denied)")
            .expect("resolved context");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpPmsPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < resolved && resolved < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }

    #[test]
    fn standalone_mounts_inventory_reports_and_settings_behind_the_gate() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in ["InventoryView", "ReportsView", "SettingsView"] {
            let at = mount.find(view).expect("mounted view");
            assert!(gate_at < at, "{view} must mount behind the gate");
        }
        assert_eq!(Screen::Inventory.key(), "pms-inventory");
        assert_eq!(Screen::Reports.key(), "pms-reports");
        assert_eq!(Screen::Settings.key(), "pms-settings");
        assert_eq!(Screen::Inventory.label(), "Inventory");
        assert_eq!(Screen::Reports.label(), "Reports");
        assert_eq!(Screen::Settings.label(), "Settings");
    }

    #[test]
    fn standalone_mounts_import_behind_the_gate() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("ImportView").expect("mounted view");
        assert!(gate_at < at, "ImportView must mount behind the gate");
        assert_eq!(Screen::Import.key(), "pms-import");
        assert_eq!(Screen::Import.label(), "Import");
    }

    #[test]
    fn second_window_opens_its_own_shared_route_and_denies_the_first_windows() {
        assert_eq!(
            entry_for("beacon", Some("/pms/beacon/room/202".to_owned())),
            Entry::Link(Link::Room("202".to_owned()))
        );
        assert_eq!(
            entry_for("beacon", Some("/pms/beacon/stay/stay-9".to_owned())),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for("beacon", Some("/pms/acme/room/101".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/pms/acme/stay/stay-1".to_owned())),
            Entry::Unavailable
        );
        let window_b =
            erpx_client::Context::new("co-beacon", "as-9", 43, 5, None, None).expect("context");
        let Gate::Open(open) = gate(Some(window_b.clone())) else {
            panic!("second window context must open its own gate");
        };
        assert_eq!(open.company(), "co-beacon");
        assert_eq!(open.assignment(), "as-9");
        assert_eq!(open.revision(), 43);
        assert_eq!(open.assignment_version(), 5);
        assert_eq!(
            crate::select::resolve_context(Some(window_b.clone()), Some(window_b), true),
            Err(())
        );
        assert_eq!(gate(None), Gate::SignInRequired);
    }

    #[test]
    fn shared_route_tick_hook_replaces_local_popstate_watch_before_gate() {
        let source = include_str!("pms.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        assert!(hook_at < gate_at && gate_at < entry_at);
        assert_eq!(mount.matches("crate::select::use_route_tick()").count(), 1);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        let first = entry_for("acme", Some("/pms/acme/room/101".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let foreign = entry_for("acme", Some("/pms/other/room/101".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        let moved = entry_for("acme", Some("/pms/acme/room/102".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Room, Some(Link::Room("102".to_owned()))))
        );
        let stay = entry_for("acme", Some("/pms/acme/stay/stay-2".to_owned()));
        assert_eq!(
            follow(&first, &stay),
            Some((Screen::Stay, Some(Link::Stay("stay-2".to_owned()))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&stay, &root), Some((Screen::Home, None)));
    }

    #[test]
    fn legacy_holdings_document_links_open_the_document_screen() {
        for raw in [
            "/holdings/acme/pms/documents/doc-1",
            "/holdings/acme/pms/documents/doc-1?property=prop-1",
            "/holdings/acme/pms/documents/doc-1/overview",
            "/holdings/acme/pms/documents/doc-1/overview?property=prop-1",
            "/pms/acme/documents/doc-1",
        ] {
            let section = if raw.split(['?', '#']).next().is_some_and(|path| {
                path.ends_with("/overview")
            }) {
                "overview"
            } else {
                ""
            };
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Document("doc-1".to_owned(), section)),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/documents".to_owned())),
            Entry::Link(Link::Document(String::new(), ""))
        );
        assert_eq!(
            entry_for("acme", Some(format!("/holdings/acme/pms/documents/{}", "x".repeat(200)))),
            Entry::Link(Link::Document("x".repeat(200), ""))
        );
        assert_eq!(entry_for("acme", Some("/holdings/acme/pms".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/holdings/acme/home".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/holdings/acme/pms/rooms/101".to_owned())), Entry::Nav);
    }

    #[test]
    fn legacy_holdings_document_links_fail_closed_outside_the_workspace() {
        for raw in [
            "/holdings/other/pms/documents/doc-1",
            "/holdings/other/pms/documents",
            "/holdings//pms/documents/doc-1",
            "/holdings/acme/pms/documents/",
            "/holdings/acme/pms/documents/doc-1/bogus",
            "/holdings/acme/pms/documents/doc-1/overview/extra",
            "/holdings/acme/pms/documents/..",
            "/holdings/acme/pms/documents/a..b",
            "/holdings/acme/pms/documents/%2e%2e",
            "/holdings/acme/pms/documents/has space",
            "/holdings/acme/pms/documents/doc-1/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/holdings/acme/pms/documents/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        let detail = entry_for("acme", Some("/holdings/acme/pms/documents/doc-1".to_owned()));
        let other = entry_for("acme", Some("/holdings/acme/pms/documents/doc-2".to_owned()));
        assert_eq!(
            follow(&detail, &other),
            Some((Screen::Document, Some(Link::Document("doc-2".to_owned(), ""))))
        );
        let index = entry_for("acme", Some("/holdings/acme/pms/documents".to_owned()));
        assert_eq!(
            follow(&other, &index),
            Some((Screen::Document, Some(Link::Document(String::new(), ""))))
        );
        let root = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        let foreign = entry_for("beacon", Some("/holdings/acme/pms/documents/doc-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&detail, &foreign), None);
    }

    #[test]
    fn authorized_canonical_root_and_documents_index_open_the_document_screen() {
        assert_eq!(entry_for("acme", Some("/pms/acme".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/pms/acme?tab=home".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/pms/other".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(entry_for("", Some("/pms/".to_owned())), Entry::Unavailable);
        assert_eq!(
            entry_for("", Some("/pms//room/101".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(entry_for("", Some("/".to_owned())), Entry::Nav);
        for raw in [
            "/pms/acme/documents",
            "/pms/acme/document",
            "/pms/acme/documents?property=prop-1",
            "/pms/acme/documents/doc-1/overview",
            "/pms/acme/document/doc-1/overview?property=prop-1",
        ] {
            let expected = if raw.contains("/doc-1/overview") {
                Entry::Link(Link::Document("doc-1".to_owned(), "overview"))
            } else if raw.contains("/doc-1") {
                Entry::Link(Link::Document("doc-1".to_owned(), ""))
            } else {
                Entry::Link(Link::Document(String::new(), ""))
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), expected, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some(format!("/pms/acme/documents/{}", "x".repeat(200)))),
            Entry::Link(Link::Document("x".repeat(200), ""))
        );
        for raw in [
            "/pms/other/documents",
            "/pms/other/documents/doc-1/overview",
            "/pms/acme/documents/",
            "/pms/acme/documents/doc-1/bogus",
            "/pms/acme/documents/doc-1/overview/extra",
            "/pms/acme/documents/..",
            "/pms/acme/documents/has space",
            "/pms/acme/stay",
            "/pms/acme/room/101/overview",
            "/pms/acme/pms_booking_refund/rf-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/pms/acme/documents/{}/overview", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pms/documents/doc-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pms/documents".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/nowhere".to_owned())),
            Entry::Nav
        );
        let index = entry_for("acme", Some("/pms/acme/documents".to_owned()));
        let detail = entry_for("acme", Some("/pms/acme/documents/doc-1/overview".to_owned()));
        assert_eq!(
            follow(&index, &detail),
            Some((Screen::Document, Some(Link::Document("doc-1".to_owned(), "overview"))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        let foreign = entry_for("acme", Some("/pms/other/documents".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&detail, &foreign), None);
        let refund = entry_for("acme", Some("/pms/acme/pms_booking_refund/rf-1".to_owned()));
        assert_eq!(
            refund,
            Entry::Link(Link::Refund("rf-1".to_owned()))
        );
        assert_eq!(
            follow(&detail, &refund),
            Some((Screen::Refund, Some(Link::Refund("rf-1".to_owned()))))
        );
    }

    #[test]
    fn documents_overview_deep_link_carries_validated_section_to_record_view() {
        assert_eq!(
            entry_for("acme", Some("/pms/acme/documents/doc-1/overview".to_owned())),
            Entry::Link(Link::Document("doc-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/document/doc-1/overview".to_owned())),
            Entry::Link(Link::Document("doc-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/documents/doc-1/overview".to_owned())
            ),
            Entry::Link(Link::Document("doc-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/documents/doc-1".to_owned())),
            Entry::Link(Link::Document("doc-1".to_owned(), ""))
        );
        for raw in [
            "/pms/acme/documents/doc-1/bogus",
            "/pms/acme/documents/doc-1/history",
            "/pms/acme/documents/doc-1/documents",
            "/pms/acme/documents/doc-1/postings",
            "/pms/acme/documents/doc-1/Overview",
            "/pms/acme/documents/doc-1/overview ",
            "/pms/acme/documents/doc-1/",
            "/holdings/acme/pms/documents/doc-1/bogus",
            "/holdings/acme/pms/documents/doc-1/history",
            "/holdings/acme/pms/documents/doc-1/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(document_record_section_ok(""));
        assert!(document_record_section_ok("overview"));
        assert!(!document_record_section_ok("history"));
        let source = include_str!("pms.rs");
        assert!(source.contains("DocumentRecordSection(port.0, slug, id, section.to_owned())"));
        assert!(source.contains("!document_record_section_ok(parts[5])"));
        assert!(source.contains("!document_record_section_ok(parts[6])"));
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(mount.contains("document_section.set(section)"));
        assert!(mount.contains("section: open_document_section"));
    }

    #[test]
    fn booking_refund_links_open_typed_record_in_the_matching_workspace() {
        assert_eq!(
            entry_for("acme", Some("/pms/acme/pms_booking_refund/rf-1".to_owned())),
            Entry::Link(Link::Refund("rf-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/pms/acme/pms_booking_refund/rf-1?tab=overview".to_owned())
            ),
            Entry::Link(Link::Refund("rf-1".to_owned()))
        );
        assert_eq!(
            entry_for("beacon", Some("/pms/beacon/pms_booking_refund/rf-9".to_owned())),
            Entry::Link(Link::Refund("rf-9".to_owned()))
        );
        assert_eq!(Screen::Refund.key(), "pms-refund");
        assert_eq!(Screen::Refund.label(), "Refund");
        let detail = entry_for("acme", Some("/pms/acme/pms_booking_refund/rf-1".to_owned()));
        let other = entry_for("acme", Some("/pms/acme/pms_booking_refund/rf-2".to_owned()));
        assert_eq!(
            follow(&detail, &other),
            Some((Screen::Refund, Some(Link::Refund("rf-2".to_owned()))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        let source = include_str!("pms.rs");
        assert!(source.contains("PmsRefundRecord(port.0, slug, id)"));
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(mount.contains("Screen::Refund =>"));
        assert!(mount.contains("pms-refund-{tenant}-{id}"));
    }

    #[test]
    fn booking_refund_links_fail_closed_on_malformed_segment_foreign_holding_and_aliases() {
        for raw in [
            "/pms/other/pms_booking_refund/rf-1",
            "/pms/acme/pms_booking_refund/",
            "/pms/acme/pms_booking_refund",
            "/pms/acme/refund/rf-1",
            "/pms/acme/refunds/rf-1",
            "/pms/acme/booking-refund/rf-1",
            "/pms/acme/booking_refund/rf-1",
            "/pms/acme/pms-booking-refund/rf-1",
            "/pms/acme/PmsBookingRefund/rf-1",
            "/pms/acme/pms_counter_refund/rf-1",
            "/pms/acme/pms_booking_refund/has space",
            "/pms/acme/pms_booking_refund/..",
            "/pms/acme/pms_booking_refund/.",
            "/pms/acme/pms_booking_refund/a..b",
            "/pms/acme/pms_booking_refund/../rf-1",
            "/pms/acme/pms_booking_refund/rf-1/extra",
            "/pms/acme/pms_booking_refund/rf-1/",
            "/pms/acme/pms_booking_refund/rf-1/overview",
            "/pms/acme/pms_booking_refund/%2e%2e",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/pms/acme/pms_booking_refund/{}", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/pms/acme/pms_booking_refund/rf-1".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/pms/records/pms_booking_refund/rf-1",
            "/holdings/acme/record-details/pms_booking_refund/rf-1/overview",
            "/record-details/pms_booking_refund/rf-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert!(id_ok("rf-1", REFUND_MAX));
        assert!(id_ok(&"x".repeat(128), REFUND_MAX));
        assert!(!id_ok(&"x".repeat(129), REFUND_MAX));
        assert_eq!(clean_id("  rf-1  ", REFUND_MAX).as_deref(), Some("rf-1"));
        assert_eq!(clean_id("rf 1", REFUND_MAX), None);
    }

    #[test]
    fn holding_refund_section_link_opens_typed_record_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/overview",
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Refund("rf-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/records/pms_booking_refund/rf-9/overview".to_owned())
            ),
            Entry::Link(Link::Refund("rf-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/records/pms_booking_refund/rf-1/overview?tab=folio".to_owned())
            ),
            Entry::Link(Link::Refund("rf-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/records/pms_booking_refund/rf-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Refund, Some(Link::Refund("rf-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/other/pms/records/pms_booking_refund/rf-1/overview",
            "/holdings/other/@record/pms/records/pms_booking_refund/rf-1/overview",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/bogus",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/history",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/Overview",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/overview ",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/overview/extra",
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf-1/bogus",
            "/holdings/acme/pms/records/pms_booking_refund/has space/overview",
            "/holdings/acme/pms/records/pms_booking_refund/../overview",
            "/holdings/acme/pms/records/pms_booking_refund/a..b/overview",
            "/holdings/acme/pms/records/pms_booking_refund/%2e%2e/overview",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/overview/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/records/pms_booking_refund/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/records/pms_booking_refund/rf-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/records/pms_booking_refund/rf-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/records/pms_booking_refund/rf-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/records/other_kind/rf-1/overview".to_owned())),
            Entry::Nav
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_refund(path, slug)"));
        assert!(source.contains("!document_record_section_ok(section)"));
        assert!(source.contains("PmsRefundRecord(port.0, slug, id)"));
    }

    #[test]
    fn holding_front_desk_record_link_opens_typed_stay_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview",
            "/holdings/acme/@record/pms/front-desk/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Stay("stay-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/front-desk/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview?tab=folio".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/front-desk/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        for raw in [
            "/holdings/other/pms/front-desk/records/pms_record/stay-1/overview",
            "/holdings/other/@record/pms/front-desk/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/history",
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/Overview",
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview ",
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/",
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview/extra",
            "/holdings/acme/@record/pms/front-desk/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/front-desk/records/pms_record/has space/overview",
            "/holdings/acme/pms/front-desk/records/pms_record/../overview",
            "/holdings/acme/pms/front-desk/records/pms_record/a..b/overview",
            "/holdings/acme/pms/front-desk/records/pms_record/%2e%2e/overview",
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/front-desk/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/front-desk/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/front-desk/records/pms_entry/stay-1/overview".to_owned())),
            Entry::Nav
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_record(path, slug)"));
        assert!(source.contains("!document_record_section_ok(section)"));
        assert!(source.contains("StayRecord(port.0, slug, id)"));
    }

    #[test]
    fn front_branch_rooms_record_link_opens_typed_stay_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Stay("stay-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/rooms/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for kind in ["pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/branches/main/rooms/records/{kind}/stay-1/overview"
                    ))
                ),
                Entry::Nav,
                "{kind}"
            );
        }
        for raw in [
            "/front/other/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front//co-acme/pms/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/%70ms/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/overview ",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/rooms/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_document/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/PmsRecord/stay-1/overview",
            "/front/acme//pms/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co%2Facme/pms/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front/acme/a..b/pms/branches/main/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches//rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/has space/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/../rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/../overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pos/branches/main/rooms/records/pos_sale/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/branches/main/rooms/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/rooms/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/front/acme/co-acme/pms/branches/main/rooms",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/rooms/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_rooms(path: &str, slug: &str) -> Entry"));
        assert!(source.contains("entry_for_front_rooms(path, slug)"));
        assert!(source.contains("StayRecord(port.0, slug, id)"));
    }

    #[test]
    fn shifts_link_opens_cashier_in_the_matching_workspace_only() {
        assert_eq!(
            entry_for("acme", Some("/pms/acme/shifts".to_owned())),
            Entry::Link(Link::Shifts)
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/shifts?tab=open".to_owned())),
            Entry::Link(Link::Shifts)
        );
        assert_eq!(
            entry_for("beacon", Some("/pms/beacon/shifts".to_owned())),
            Entry::Link(Link::Shifts)
        );
        let nav = entry_for("acme", Some("/pms/acme".to_owned()));
        let shifts = entry_for("acme", Some("/pms/acme/shifts".to_owned()));
        assert_eq!(
            follow(&nav, &shifts),
            Some((Screen::Cashier, Some(Link::Shifts)))
        );
        assert_eq!(follow(&shifts, &nav), Some((Screen::Home, None)));
        let foreign = entry_for("beacon", Some("/pms/acme/shifts".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&shifts, &foreign), None);
        for raw in [
            "/pms/other/shifts",
            "/pms/acme/shifts/",
            "/pms/acme/shifts/sh-1",
            "/pms/acme/shift/sh-1",
            "/pms/acme/Shifts",
            "/pms//shifts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/pms//shifts".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("Link::Shifts => Screen::Cashier"));
        assert!(source.contains("Entry::Link(Link::Shifts) => Screen::Cashier"));
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(mount.contains("CashierView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn port_scope_is_stable_until_actor_scope_session_or_slug_changes() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, assignment, revision, version, None, None)
                .expect("context")
        };
        let base_ctx = ctx("co-acme", "as-7", 4, 2);
        let headers = vec![("authorization".to_owned(), "token-1".to_owned())];
        let base = port_scope("http://127.0.0.1:4100", "acme", &headers, &base_ctx, Some("u-1"));
        assert_eq!(
            base,
            port_scope("http://127.0.0.1:4100", "acme", &headers, &base_ctx, Some("u-1"))
        );
        assert_ne!(
            base,
            port_scope("http://127.0.0.1:4100", "acme", &headers, &base_ctx, Some("u-2"))
        );
        assert_ne!(
            base,
            port_scope("http://127.0.0.1:4100", "acme", &headers, &base_ctx, None)
        );
        assert_ne!(
            base,
            port_scope(
                "http://127.0.0.1:4100",
                "acme",
                &[("authorization".to_owned(), "token-2".to_owned())],
                &base_ctx,
                Some("u-1")
            )
        );
        assert_ne!(
            base,
            port_scope("http://127.0.0.1:4100", "beacon", &headers, &base_ctx, Some("u-1"))
        );
        assert_ne!(
            base,
            port_scope("http://127.0.0.1:4200", "acme", &headers, &base_ctx, Some("u-1"))
        );
        for changed in [
            ctx("co-other", "as-7", 4, 2),
            ctx("co-acme", "as-9", 4, 2),
            ctx("co-acme", "as-7", 5, 2),
            ctx("co-acme", "as-7", 4, 3),
        ] {
            assert_ne!(
                base,
                port_scope("http://127.0.0.1:4100", "acme", &headers, &changed, Some("u-1"))
            );
        }
        let stamped = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("bangkok".to_owned()),
            Some("front-desk".to_owned()),
        )
        .expect("stamped");
        assert_ne!(
            base,
            port_scope("http://127.0.0.1:4100", "acme", &headers, &stamped, Some("u-1"))
        );
        assert_eq!(tenant_key(&base_ctx), tenant_key(&base.context));
    }

    #[test]
    fn standalone_port_is_memoized_behind_the_gate_and_rebuilt_only_on_scope_change() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(mount.matches("HttpPmsPort::new").count(), 1);
        assert_eq!(mount.matches("use_route_tick()").count(), 1);
        let memo_at = mount.find("use_signal({").expect("port memo");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let scope_at = mount
            .find("current.0.as_ref() != Some(&scope) || current.1.is_none()")
            .expect("scope check");
        let port_at = mount.find("HttpPmsPort::new").expect("port");
        let view_at = mount.find("HomeView").expect("view");
        assert!(memo_at < gate_return_at && gate_return_at < scope_at);
        assert!(scope_at < port_at && port_at < view_at);
        assert!(mount.contains("let port = memo.read().clone().1.expect(\"memoized pms port\");"));
        assert!(mount.contains("port: view.clone()"));
        assert!(mount.contains("tenant_key(&context)"));
        let body_at = mount.find("let body = match active").expect("body");
        assert!(
            !mount[body_at..].contains("headers"),
            "session header values must stay out of rendered keys"
        );
        assert!(
            !mount[body_at..].contains("scope.user"),
            "actor id must stay out of rendered keys"
        );
    }

    #[test]
    fn front_decision_scopes_choices_to_the_bound_company() {
        let choice = |id: &str, slug: &str| FrontCompanyChoice {
            id: id.to_owned(),
            label: slug.to_owned(),
            holding: "acme".to_owned(),
            slug: slug.to_owned(),
        };
        let choices = vec![choice("co-north", "north"), choice("co-south", "south")];
        let locations = vec!["branches/main".to_owned()];
        assert_eq!(
            front_decision(
                choices.clone(),
                "co-north",
                Some("/acme/north/branches/main/".to_owned()),
                &locations,
                false
            ),
            FrontAccess::Redirect("/acme/north/branches/main/".to_owned())
        );
        assert_eq!(
            front_decision(
                choices.clone(),
                "co-north",
                Some("/acme/south/branches/main/".to_owned()),
                &locations,
                false
            ),
            FrontAccess::Picker(vec![choice("co-north", "north")])
        );
        assert_eq!(
            front_decision(
                choices.clone(),
                "co-north",
                Some("/acme/north/branches/other/".to_owned()),
                &locations,
                false
            ),
            FrontAccess::Picker(vec![choice("co-north", "north")])
        );
        assert_eq!(
            front_decision(
                choices.clone(),
                "co-north",
                Some("/acme/north/branches/main/".to_owned()),
                &locations,
                true
            ),
            FrontAccess::Picker(vec![choice("co-north", "north")])
        );
        assert_eq!(
            front_decision(choices.clone(), "co-other", None, &locations, false),
            FrontAccess::Denied
        );
        assert_eq!(
            front_decision(Vec::new(), "co-north", None, &locations, false),
            FrontAccess::Denied
        );
        assert_eq!(
            front_decision(choices.clone(), "co-north", None, &[], false),
            FrontAccess::Denied
        );
        assert_eq!(
            front_decision(
                choices.clone(),
                "co-north",
                Some("/acme/north/branches/main/".to_owned()),
                &[],
                false
            ),
            FrontAccess::Denied
        );
        assert_eq!(
            front_decision(
                choices,
                "co-south",
                Some("/acme/north/branches/main/".to_owned()),
                &locations,
                false
            ),
            FrontAccess::Picker(vec![choice("co-south", "south")])
        );
    }

    #[test]
    fn front_choices_and_locations_come_only_from_the_session_workspace() {
        let work = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            None,
            Some("main".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("co-north".to_owned()),
            Some("north".to_owned()),
            Some("North".to_owned()),
        );
        let context = erpx_client::Context::new(
            "co-north",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            None,
        )
        .expect("session context");
        let choices = front_choices(&context, Some(&work), "acme");
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].id, "co-north");
        assert_eq!(choices[0].label, "North");
        assert_eq!(choices[0].holding, "acme");
        assert_eq!(choices[0].slug, "north");
        assert_eq!(
            front_locations(&context, Some(&work), "acme"),
            vec!["branches/main".to_owned()]
        );
        assert!(front_choices(&context, Some(&work), "").is_empty());
        assert!(front_locations(&context, Some(&work), "").is_empty());
        assert!(front_choices(&context, None, "acme").is_empty());
        assert!(front_locations(&context, None, "acme").is_empty());
        let foreign = erpx_client::Context::new(
            "co-south",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            None,
        )
        .expect("foreign context");
        assert!(front_choices(&foreign, Some(&work), "acme").is_empty());
        assert!(front_locations(&foreign, Some(&work), "acme").is_empty());
        let plain =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("plain context");
        assert!(front_locations(&plain, None, "acme").is_empty());
        assert_eq!(
            FRONT_NO_LOCATION_TEXT,
            "No available locations for this account. Contact your company administrator."
        );
    }

    #[test]
    fn front_choose_reads_only_the_exact_query_flag() {
        assert!(front_choose(Some("/pms/acme?choose=1")));
        assert!(front_choose(Some("/pms/acme?tab=home&choose=1#top")));
        assert!(!front_choose(Some("/pms/acme?choose=0")));
        assert!(!front_choose(Some("/pms/acme?xchoose=1")));
        assert!(!front_choose(Some("/pms/acme?choose=10")));
        assert!(!front_choose(Some("/pms/acme")));
        assert!(!front_choose(Some("/pms/acme#?choose=1")));
        assert!(!front_choose(Some("/pms/acme#top?choose=1")));
        assert!(!front_choose(Some("/pms/acme?tab=home#choose=1")));
        assert!(!front_choose(None));
    }

    #[test]
    fn front_access_alias_is_the_supported_entry_and_its_subpaths_fail_closed() {
        for slug in ["acme", "beacon", ""] {
            for raw in [
                "/front-access",
                "/front-access/",
                "/front-access?choose=1",
                "/front-access?choose=0",
                "/front-access#top",
            ] {
                assert_eq!(
                    entry_for(slug, Some(raw.to_owned())),
                    Entry::Nav,
                    "{slug} {raw}"
                );
            }
            for raw in [
                "/front-access/bogus",
                "/front-access/room/101",
                "/front-access//",
                "/front-access/login",
            ] {
                assert_eq!(
                    entry_for(slug, Some(raw.to_owned())),
                    Entry::Unavailable,
                    "{slug} {raw}"
                );
            }
        }
        assert!(front_choose(Some("/front-access?choose=1")));
        assert!(!front_choose(Some("/front-access?choose=1&choose=1")));
        assert!(!front_choose(Some("/front-access?choose=1&choose=0")));
        assert!(!front_choose(Some("/front-access?choose=0&choose=1")));
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        let alias = entry_for("acme", Some("/front-access?choose=1".to_owned()));
        assert_eq!(follow(&root, &alias), None);
        let bogus = entry_for("acme", Some("/front-access/bogus".to_owned()));
        assert_eq!(follow(&alias, &bogus), None);
        let choice = |id: &str, slug: &str| FrontCompanyChoice {
            id: id.to_owned(),
            label: slug.to_owned(),
            holding: "acme".to_owned(),
            slug: slug.to_owned(),
        };
        let choices = vec![choice("co-north", "north"), choice("co-south", "south")];
        let locations = vec!["branches/main".to_owned()];
        assert_eq!(
            front_decision(
                choices.clone(),
                "co-south",
                Some("/acme/north/branches/main/".to_owned()),
                &locations,
                false
            ),
            FrontAccess::Picker(vec![choice("co-south", "south")])
        );
        assert_eq!(
            front_decision(choices, "", None, &locations, false),
            FrontAccess::Denied
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("path == \"/front-access\""));
        assert!(source.contains("path.starts_with(\"/front-access/\")"));
    }

    #[test]
    fn front_remembered_decodes_the_encoded_cookie_value_fail_closed() {
        assert_eq!(
            front_remembered("%2Facme%2Fnorth%2Fbranches%2Fmain%2F").as_deref(),
            Some("/acme/north/branches/main/")
        );
        assert_eq!(
            front_remembered("%2facme%2fnorth%2fbranches%2fmain%2f").as_deref(),
            Some("/acme/north/branches/main/")
        );
        assert_eq!(
            front_remembered("/acme/north/branches/main/").as_deref(),
            Some("/acme/north/branches/main/")
        );
        assert_eq!(front_remembered("%2Facme%2"), None);
        assert_eq!(front_remembered("%zz"), None);
        assert_eq!(front_remembered("%FF"), None);
        assert_eq!(front_remembered("%00"), None);
        assert_eq!(front_remembered(""), None);
        assert_eq!(front_remembered("   "), None);
        let choice = FrontCompanyChoice {
            id: "co-north".to_owned(),
            label: "north".to_owned(),
            holding: "acme".to_owned(),
            slug: "north".to_owned(),
        };
        let locations = vec!["branches/main".to_owned()];
        assert_eq!(
            front_decision(
                vec![choice.clone()],
                "co-north",
                front_remembered("%2Facme%2Fnorth%2Fbranches%2Fmain%2F"),
                &locations,
                false
            ),
            FrontAccess::Redirect("/acme/north/branches/main/".to_owned())
        );
        let plain =
            erpx_client::Context::new("co-north", "as-7", 4, 2, None, None).expect("plain context");
        assert_eq!(
            front_decision(
                front_choices(&plain, None, "acme"),
                plain.company(),
                front_remembered("%2Facme%2Fnorth%2Fbranches%2Fmain%2F"),
                &front_locations(&plain, None, "acme"),
                false
            ),
            FrontAccess::Denied
        );
    }

    #[test]
    fn front_remembered_redirects_through_the_session_company_slug() {
        let work = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            None,
            Some("main".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("co-north".to_owned()),
            Some("north".to_owned()),
            Some("North".to_owned()),
        );
        let context = erpx_client::Context::new(
            "co-north",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            None,
        )
        .expect("session context");
        let choices = front_choices(&context, Some(&work), "acme");
        assert_eq!(choices.len(), 1);
        assert_eq!(front_company_href(&choices[0]), "/acme/north");
        let locations = front_locations(&context, Some(&work), "acme");
        assert_eq!(
            front_decision(
                choices.clone(),
                context.company(),
                front_remembered("%2Facme%2Fnorth%2Fbranches%2Fmain%2F"),
                &locations,
                false
            ),
            FrontAccess::Redirect("/acme/north/branches/main/".to_owned())
        );
        assert_eq!(
            front_decision(
                choices.clone(),
                context.company(),
                Some("/acme/north/branches/main/".to_owned()),
                &locations,
                true
            ),
            FrontAccess::Picker(vec![FrontCompanyChoice {
                id: "co-north".to_owned(),
                label: "North".to_owned(),
                holding: "acme".to_owned(),
                slug: "north".to_owned(),
            }])
        );
        let picker = front_decision(
            choices,
            context.company(),
            Some("/acme/acme/branches/main/".to_owned()),
            &locations,
            false,
        );
        assert_eq!(
            picker,
            FrontAccess::Picker(vec![FrontCompanyChoice {
                id: "co-north".to_owned(),
                label: "North".to_owned(),
                holding: "acme".to_owned(),
                slug: "north".to_owned(),
            }])
        );
        match &picker {
            FrontAccess::Picker(companies) => {
                assert_eq!(front_company_href(&companies[0]), "/acme/north");
            }
            other => panic!("expected picker, got {other:?}"),
        }
    }

    #[test]
    fn standalone_entry_route_consults_the_scoped_front_decision_before_the_port() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let front_at = mount.find("front_decision(").expect("front decision");
        let port_at = mount.find("HttpPmsPort::new").expect("port");
        let denied_at = mount.find("FrontAccess::Denied").expect("denied front");
        assert!(gate_at < front_at && front_at < port_at && port_at < denied_at);
        assert_eq!(mount.matches("front_decision(").count(), 1);
        assert!(mount.contains("front_choices(&context, work.as_ref(), &stand.slug)"));
        assert!(mount.contains("remembered_front()"));
        assert!(mount.contains("front_locations(&context, work.as_ref(), &stand.slug)"));
        assert!(mount.contains("live_window_context(&base, &slug, &headers)"));
        assert!(mount.contains("with_work_context(work)"));
        assert!(mount.contains("FRONT_NO_LOCATION_TEXT"));
        let picker_at = mount.find("FrontAccess::Picker").expect("picker front");
        assert!(port_at < denied_at && denied_at < picker_at);
        assert!(mount.contains("front_company_href(choice)"));
        assert!(mount.contains("FrontAccess::Redirect(_)"));
        let production = &source[..tests_at];
        assert!(production.contains("fn front_remembered(raw: &str) -> Option<String>"));
        assert!(production.contains("front_remembered(value)"));
        assert!(production.contains("front_access_decision(scoped, remembered, &paths, choose)"));
        assert!(production.contains("authorized_front_companies(&choices, &[company.to_owned()])"));
        assert!(production.contains("session_front_choice(work, slug)"));
        assert!(production.contains("session.choice.id == context.company()"));
        assert!(!production.contains("holding: slug.to_owned()"));
    }
}
