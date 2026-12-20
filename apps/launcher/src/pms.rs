use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pms_product_ui::{
    Cashier, DocumentRecord, GuestAccounts, Guests, Housekeeping, HttpPmsPort, Import, Inventory,
    NightAudit, PmsHome, PmsPort, Reports, ReservationRecord, Reservations, RoomList, RoomRecord,
    Settings, StayList, StayRecord, Today,
};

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
    fn all() -> [Screen; 18] {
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

fn id_ok(text: &str, max: usize) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= max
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Room(String),
    Stay(String),
    Reservation(String),
    Document(String),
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
    if !path.starts_with("/pms/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "pms" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "pms" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let max = match parts[3] {
        "room" => ROOM_MAX,
        "stay" => STAY_MAX,
        "reservation" => RES_MAX,
        "document" => DOC_MAX,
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
        _ => Entry::Link(Link::Document(id.to_owned())),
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

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_PMS_ROOM_ID")
        .and_then(|value| clean_id(&value, ROOM_MAX))
    {
        return Some(format!("/pms/{slug}/room/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PMS_STAY_ID")
        .and_then(|value| clean_id(&value, STAY_MAX))
    {
        return Some(format!("/pms/{slug}/stay/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_PMS_RESERVATION_ID")
        .and_then(|value| clean_id(&value, RES_MAX))
    {
        return Some(format!("/pms/{slug}/reservation/{id}"));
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
fn DocumentView(port: Port, slug: String, id: String) -> Element {
    DocumentRecord(port.0, slug, id)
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
    let stand = crate::select::stand("PMS");
    let fallback = crate::select::context("PMS");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
        return rsx! {
            div { class: "pms-root",
                section { class: "pms-card", aria_label: "PMS sign in required",
                    h2 { class: "pms-h2", "Sign in required" }
                    p { class: "pms-muted", "Sign in and choose a company workspace to open PMS." }
                }
            }
        };
    };
    let mut http = HttpPmsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn PmsPort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Room(_)) => Screen::Room,
        Entry::Link(Link::Stay(_)) => Screen::Stay,
        Entry::Link(Link::Reservation(_)) => Screen::Reservation,
        Entry::Link(Link::Document(_)) => Screen::Document,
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
        Entry::Link(Link::Document(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let room_text = use_signal(|| linked_room.clone().unwrap_or_default());
    let room_id = use_signal(|| linked_room.clone());
    let stay_text = use_signal(|| linked_stay.clone().unwrap_or_default());
    let stay_id = use_signal(|| linked_stay.clone());
    let reservation_text = use_signal(|| linked_reservation.clone().unwrap_or_default());
    let reservation_id = use_signal(|| linked_reservation.clone());
    let document_text = use_signal(|| linked_document.clone().unwrap_or_default());
    let document_id = use_signal(|| linked_document.clone());
    let active = *screen.read();
    let open_room = room_id.read().clone();
    let open_stay = stay_id.read().clone();
    let open_reservation = reservation_id.read().clone();
    let open_document = document_id.read().clone();
    let view = Port(port.clone());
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
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Today => rsx! {
            div { key: "{active.key()}",
                TodayView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Rooms => rsx! {
            div { key: "{active.key()}",
                RoomsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Room => rsx! {
            { lookup("Room", "Open room", ROOM_MAX, room_text, room_id) }
            if let Some(id) = &open_room {
                div { key: "pms-room-{id}",
                    RoomView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Stays => rsx! {
            div { key: "{active.key()}",
                StaysView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Stay => rsx! {
            { lookup("Stay", "Open stay", STAY_MAX, stay_text, stay_id) }
            if let Some(id) = &open_stay {
                div { key: "pms-stay-{id}",
                    StayView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Reservations => rsx! {
            div { key: "{active.key()}",
                ReservationsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reservation => rsx! {
            { lookup("Reservation", "Open reservation", RES_MAX, reservation_text, reservation_id) }
            if let Some(id) = &open_reservation {
                div { key: "pms-reservation-{id}",
                    ReservationView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Document => rsx! {
            { lookup("Document", "Open document", DOC_MAX, document_text, document_id) }
            if let Some(id) = &open_document {
                div { key: "pms-document-{id}",
                    DocumentView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Accounts => rsx! {
            div { key: "{active.key()}",
                AccountsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Guests => rsx! {
            div { key: "{active.key()}",
                GuestsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Housekeeping => rsx! {
            div { key: "{active.key()}",
                HousekeepingView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NightAudit => rsx! {
            div { key: "{active.key()}",
                NightAuditView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Cashier => rsx! {
            div { key: "{active.key()}",
                CashierView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Inventory => rsx! {
            div { key: "{active.key()}",
                InventoryView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reports => rsx! {
            div { key: "{active.key()}",
                ReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settings => rsx! {
            div { key: "{active.key()}",
                SettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Import => rsx! {
            div { key: "{active.key()}",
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
        DOC_MAX, Entry, Gate, Link, RES_MAX, ROOM_MAX, STAY_MAX, Screen, clean_id, entry_for, gate,
        id_ok,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 18);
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
            Entry::Link(Link::Document("doc-1".to_owned()))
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
            entry_for(
                "acme",
                Some(format!("/pms/acme/room/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/pms/acme/stay/{}", "x".repeat(129)))
            ),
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
    fn standalone_mount_bootstraps_and_gates_before_any_pms_fetch() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpPmsPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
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
}
