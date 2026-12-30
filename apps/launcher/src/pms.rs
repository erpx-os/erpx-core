use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pms_product_ui::{
    Cashier, ChooseWorkRole, DocumentRecordSection, FRONT_NO_LOCATION_TEXT, FrontAccess,
    FrontCompanyChoice, FrontNotifications, GuestAccounts, Guests, Housekeeping, HttpPmsPort,
    Import, Inventory, NightAudit, PmsError, PmsHome, PmsPort, PmsRefundRecord, Reports,
    ReservationRecord, Reservations, RoomList, RoomRecord, Settings, StayList, StayRecord, Today,
    WorkRoleChoices, WorkRoleOption, authorized_front_companies, document_record_section_ok,
    front_access_decision, front_company_href, front_remembered_allowed,
};
use crate::role_choice::{
    HttpRolePort, RoleEntry, RoleError, RoleList, RolePort, RoleWrap, role_query,
    selected_still_valid, visible_options,
};
use erpx_pms_product_ui::port::{SessionFrontChoice, session_front_choice};
use erpx_pms_product_ui::screens::{
    Documents, EntryRecord, FrontAccess as FrontAccessScreen, FrontAccessLogin,
    FrontDeskRecordSection, GuestAccountRecord, GuestAccountRecordKindSection,
    History, HistoryReceiptRecordSection,
    HotelSetupRecordSection, HousekeepingRecordSection, ReservationsRecordSection,
    RoomsRecordSection, SettingsRecordSection, SnapshotEntryRecordSection,
};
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
    Hotel,
    Reservations,
    Reservation,
    Documents,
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
    Notifications,
    History,
    RoleChoice,
    FrontLogin,
}

impl Screen {
    fn all() -> [Screen; 21] {
        [
            Screen::Home,
            Screen::Today,
            Screen::Rooms,
            Screen::Room,
            Screen::Stays,
            Screen::Stay,
            Screen::Hotel,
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
            Screen::Notifications,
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
            Screen::Hotel => "pms-hotel",
            Screen::Reservations => "pms-reservations",
            Screen::Reservation => "pms-reservation",
            Screen::Documents => "pms-documents",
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
            Screen::Notifications => "pms-notifications",
            Screen::History => "pms-history",
            Screen::RoleChoice => "pms-role-choice",
            Screen::FrontLogin => "pms-front-login",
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
            Screen::Hotel => "Hotel",
            Screen::Reservations => "Reservations",
            Screen::Reservation => "Reservation",
            Screen::Documents => "Documents",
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
            Screen::Notifications => "Notifications",
            Screen::History => "History",
            Screen::RoleChoice => "Work role",
            Screen::FrontLogin => "Front sign in",
        }
    }
}

const ROOM_MAX: usize = 200;
const STAY_MAX: usize = 128;
const RES_MAX: usize = 128;
const DOC_MAX: usize = 200;
const REFUND_MAX: usize = 128;
const HOTEL_MAX: usize = 128;
const SNAPSHOT_MAX: usize = 128;
const CONTROL_MAX: usize = 128;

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

fn pct(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let pair = text.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(pair, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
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
    Rooms,
    Stay(String),
    Stays,
    Hotel(String),
    Reservation(String),
    Documents,
    Document(String, &'static str),
    Refund(String),
    Shifts,
    Notifications(String, String),
    Today,
    Reservations,
    Housekeeping,
    HousekeepingEntry(String),
    HousekeepingTask(String),
    Entry(String),
    Account(String),
    Accounts,
    Guests,
    AccountHotelSources(String),
    AccountRecord(String, String),
    FrontLogin(Option<String>, Option<String>),
    RoomsRecord(String, String),
    ReservationsRecord(String, String),
    FrontDeskRecord(String, String),
    SnapshotEntry(String, String),
    NightAudit(String),
    NightEntry(String),
    Import,
    Reports,
    Minibar,
    Settings,
    SettingsRecord(String),
    History,
    HistoryReceipt(String),
    RoleChoice(RoleEntry),
    Launch(RoleEntry),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Unavailable,
}

fn role_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    if role.next.split('/').nth(2) != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RoleChoice(role))
}

fn launch_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    let path = role.next.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    if slug.is_empty()
        || !matches!(parts.get(1).copied(), Some("pms" | "front" | "holdings"))
        || parts.get(2) != Some(&slug)
    {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Launch(role))
}

fn continued_entry(slug: &str, entry: Entry, company: &str) -> Entry {
    match entry {
        Entry::Link(Link::Launch(role)) if role.company == company => {
            entry_for(slug, Some(role.next.clone()))
        }
        Entry::Link(Link::Launch(role)) => Entry::Link(Link::RoleChoice(RoleEntry {
            company: role.company,
            next: role.next,
            changed: true,
        })),
        other => other,
    }
}

fn front_asset_claim(path: &str) -> bool {
    let seg = |index: usize| -> Option<String> {
        let raw = path.split('/').nth(index)?;
        Some(
            pct(raw)
                .unwrap_or_else(|| raw.to_owned())
                .trim()
                .to_ascii_lowercase(),
        )
    };
    if seg(1).as_deref() == Some("front-access")
        && matches!(seg(2).as_deref(), Some("icon" | "manifest.webmanifest"))
    {
        return true;
    }
    seg(1).as_deref() == Some("front")
        && matches!(
            seg(5).as_deref(),
            Some("icon" | "logo" | "apple-icon.png" | "manifest.webmanifest")
        )
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let head = raw.split('#').next().unwrap_or_default();
    let query = head.split_once('?').map(|(_, query)| query);
    if path == "/choose-work-role" || path.starts_with("/choose-work-role/") {
        if path != "/choose-work-role" {
            return Entry::Unavailable;
        }
        return role_entry_for(slug, query);
    }
    if path == "/launch" {
        return launch_entry_for(slug, query);
    }
    if path.starts_with("/launch/") {
        return Entry::Unavailable;
    }
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 4 && parts[3] == "choose-work-role" {
            if parts.get(2) != Some(&slug) || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry_for(slug, query);
        }
        if let Some(entry) = entry_for_holding_refund(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_snapshot_entry(path, slug, query) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_counter_refund(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_control_sources(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_reports(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_cashier(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_housekeeping(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_housekeeping_record(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_rooms(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_settings(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_setup(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_hospitality(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_import(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_night_audit(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_dashboard(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_guests_sources(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_approvals_entry(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_guest_accounts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_record(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_rooms_record(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_reservations_record(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_hotel(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_minibar(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_presenter_pms(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_front_desk_hotel_sources(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_front_desk_record(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_front_desk(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_holding_record_slot(path, slug) {
            return entry;
        }
        return entry_for_holding_document(path, slug);
    }
    if front_asset_claim(path) {
        return Entry::Unavailable;
    }
    if path == "/front-access" || path == "/front-access/" {
        return Entry::Nav;
    }
    if path.starts_with("/front-access/") {
        return Entry::Unavailable;
    }
    if path.starts_with("/front/") {
        if let Some(entry) = entry_for_front_cashier(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_today(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_department_today(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_bare_today(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_today(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_department_housekeeping(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_department_housekeeping(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_housekeeping(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_housekeeping_records(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_history(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_department_history(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_department_history(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_history(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_history(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_shifts_receipts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_shifts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_department_shifts_receipts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_department_shifts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_sale_receipts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_sale_receipts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_department_front_desk(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_department_front_desk(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_front_desk(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_front_desk(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_bare_front_desk(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_department_night_audit(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_department_night_audit(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_night_audit(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_department_guest_accounts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_guest_accounts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_department_guest_accounts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_guest_accounts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_guest_accounts(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_night_audit(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_night_audit(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_notifications(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_reservations(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_department(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_branch_department_kitchen(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_holding_kitchen(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_kitchen(path, slug) {
            return entry;
        }
        if let Some(entry) = entry_for_front_scoped_kitchen(path, slug) {
            return entry;
        }
        return entry_for_front_rooms(path, slug);
    }
    if let Some((next, reason)) = login_params(&raw) {
        return Entry::Link(Link::FrontLogin(next, reason));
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
        return Entry::Link(Link::Documents);
    }
    if parts.len() == 4
        && parts[0] == ""
        && parts[1] == "pms"
        && parts[2] == slug
        && parts[3] == "settings"
    {
        return Entry::Link(Link::Settings);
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
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || parts[base + 1] != "records"
        || parts[base + 2] != "pms_booking_refund"
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts.len() > base + 5 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 3]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, REFUND_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 5 {
        let Some(section) = pct(parts[base + 4]) else {
            return Some(Entry::Unavailable);
        };
        if section.is_empty() || !document_record_section_ok(&section) {
            return Some(Entry::Unavailable);
        }
    }
    Some(Entry::Link(Link::Refund(id)))
}

fn entry_for_holding_snapshot_entry(path: &str, slug: &str, query: Option<&str>) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || parts[base + 1] != "records"
        || parts[base + 2] != "pms_snapshot_entry"
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts.len() > base + 5 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 3]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, SNAPSHOT_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 5 {
        let Some(section) = pct(parts[base + 4]) else {
            return Some(Entry::Unavailable);
        };
        if section.is_empty() || !document_record_section_ok(&section) {
            return Some(Entry::Unavailable);
        }
    }
    let document_id = query
        .map(|query| {
            query
                .split('&')
                .filter_map(|part| part.strip_prefix("documentId="))
                .filter_map(front_remembered)
                .filter(|value| id_ok(value, DOC_MAX))
                .last()
        })
        .flatten()
        .unwrap_or_default();
    Some(Entry::Link(Link::SnapshotEntry(id, document_id)))
}

fn entry_for_holding_counter_refund(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || parts[base + 1] != "records"
        || parts[base + 2] != "pms_counter_refund"
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts.len() > base + 5 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 3]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, REFUND_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 5 {
        let Some(section) = pct(parts[base + 4]) else {
            return Some(Entry::Unavailable);
        };
        if section.is_empty() || !document_record_section_ok(&section) {
            return Some(Entry::Unavailable);
        }
    }
    Some(Entry::Link(Link::Refund(id)))
}

fn entry_for_holding_control_sources(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || parts[base + 1] != "records"
        || parts[base + 2] != "pms_control_sources"
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts.len() > base + 5 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 3]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, CONTROL_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 5 {
        let Some(section) = pct(parts[base + 4]) else {
            return Some(Entry::Unavailable);
        };
        if section.is_empty() || !document_record_section_ok(&section) {
            return Some(Entry::Unavailable);
        }
    }
    Some(Entry::Nav)
}

fn entry_for_holding_reports(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("reports".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 2 {
        return Some(if base == 3 {
            Entry::Link(Link::Reports)
        } else {
            Entry::Nav
        });
    }
    if parts[base + 2] != "records" {
        return Some(Entry::Unavailable);
    }
    if parts.len() <= base + 5
        || !matches!(
            parts[base + 3],
            "pms_record" | "pms_entry" | "pms_hotel_sources"
        )
    {
        return None;
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id
        || !id_ok(&id, STAY_MAX)
        || section.is_empty()
        || !document_record_section_ok(&section)
        || (parts[base + 3] == "pms_hotel_sources" && section != "overview")
    {
        return Some(Entry::Unavailable);
    }
    Some(if parts[base + 3] == "pms_entry" {
        Entry::Link(Link::Entry(id))
    } else if parts[base + 3] == "pms_hotel_sources" {
        Entry::Link(Link::Reports)
    } else {
        Entry::Link(Link::Stay(id))
    })
}

fn entry_for_holding_cashier(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("cashier".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 2 {
        return Some(if base == 3 {
            Entry::Link(Link::Shifts)
        } else {
            Entry::Nav
        });
    }
    if parts[base + 2] != "records" {
        return Some(Entry::Unavailable);
    }
    if parts.len() <= base + 5 || !matches!(parts[base + 3], "pms_record" | "pms_entry") {
        return None;
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(if parts[base + 3] == "pms_entry" {
        Entry::Link(Link::Entry(id))
    } else {
        Entry::Link(Link::Stay(id))
    })
}

fn entry_for_holding_housekeeping(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() != base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("housekeeping".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    Some(if base == 3 {
        Entry::Link(Link::Housekeeping)
    } else {
        Entry::Nav
    })
}

fn entry_for_holding_housekeeping_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("housekeeping".to_owned())
        || parts[base + 2] != "records"
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts[base + 3] == "pms_hotel_record" {
        return None;
    }
    if parts.len() != base + 6 || !matches!(parts[base + 3], "pms_entry" | "pms_record") {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(if parts[base + 3] == "pms_record" {
        Link::HousekeepingTask(id)
    } else {
        Link::HousekeepingEntry(id)
    }))
}

fn entry_for_holding_rooms(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() != base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("rooms".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    Some(if base == 3 {
        Entry::Link(Link::Rooms)
    } else {
        Entry::Nav
    })
}

fn entry_for_holding_settings(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("settings".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 2 {
        return Some(Entry::Link(Link::Settings));
    }
    if parts[base + 2] != "records" {
        return Some(Entry::Unavailable);
    }
    if parts.len() <= base + 5
        || !matches!(
            parts[base + 3],
            "pms_record" | "pms_entry" | "pms_hotel_sources"
        )
    {
        return None;
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(if parts[base + 3] == "pms_entry" {
        Entry::Link(Link::Settings)
    } else if parts[base + 3] == "pms_hotel_sources" {
        Entry::Link(Link::SettingsRecord(id))
    } else {
        Entry::Link(Link::Stay(id))
    })
}

fn entry_for_holding_setup(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 5
        || parts[1] != "holdings"
        || parts[3] != "pms"
        || pct(parts[4]) != Some("setup".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 5 {
        return Some(Entry::Link(Link::Settings));
    }
    if parts.len() != 9
        || parts[5] != "records"
        || !matches!(parts[6], "pms_entry" | "pms_hotel_record" | "pms_record")
    {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[7]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[8]) else {
        return Some(Entry::Unavailable);
    };
    let max = if parts[6] == "pms_hotel_record" {
        HOTEL_MAX
    } else {
        STAY_MAX
    };
    if id.trim() != id || !id_ok(&id, max) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(if parts[6] == "pms_hotel_record" {
        Link::Hotel(id)
    } else {
        Link::Settings
    }))
}

fn entry_for_holding_hospitality(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4
        || parts[1] != "holdings"
        || pct(parts[3]) != Some("hospitality".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 4 {
        return Some(Entry::Nav);
    }
    if parts.len() == 5 && pct(parts[4]) == Some("setup".to_owned()) {
        return Some(Entry::Link(Link::Settings));
    }
    if parts.len() != 9
        || pct(parts[4]) != Some("setup".to_owned())
        || parts[5] != "records"
        || !matches!(parts[6], "pms_entry" | "pms_hotel_record" | "pms_record")
    {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[7]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[8]) else {
        return Some(Entry::Unavailable);
    };
    let max = if parts[6] == "pms_hotel_record" {
        HOTEL_MAX
    } else {
        STAY_MAX
    };
    if id.trim() != id || !id_ok(&id, max) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(if parts[6] == "pms_hotel_record" {
        Link::Hotel(id)
    } else {
        Link::Settings
    }))
}

fn entry_for_holding_import(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("import".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 2 {
        return Some(if base == 3 {
            Entry::Link(Link::Import)
        } else {
            Entry::Nav
        });
    }
    if parts[base + 2] != "records" {
        return Some(Entry::Unavailable);
    }
    if parts.len() <= base + 5
        || !matches!(
            parts[base + 3],
            "pms_entry" | "pms_record" | "pms_hotel_sources" | "pms_hotel_record"
        )
    {
        return None;
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::Import))
}

fn entry_for_holding_night_audit(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("night-audit".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 2 {
        return None;
    }
    if parts[base + 2] != "records" {
        return Some(Entry::Unavailable);
    }
    if parts.len() <= base + 5
        || !matches!(
            parts[base + 3],
            "pms_record" | "pms_entry" | "pms_hotel_record"
        )
    {
        return None;
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    let hotel = parts[base + 3] == "pms_hotel_record";
    let max = if hotel { HOTEL_MAX } else { STAY_MAX };
    if id.trim() != id || !id_ok(&id, max) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(match parts[base + 3] {
        "pms_hotel_record" => Link::Hotel(id),
        "pms_record" => Link::Stay(id),
        _ => Link::NightEntry(id),
    }))
}

fn entry_for_holding_dashboard(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("dashboard".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 2 {
        return None;
    }
    if parts[base + 2] != "records" {
        return Some(Entry::Unavailable);
    }
    if parts.len() <= base + 5 || !matches!(parts[base + 3], "pms_entry" | "pms_record") {
        return None;
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(if parts[base + 3] == "pms_record" {
        Entry::Link(Link::Stay(id))
    } else {
        Entry::Nav
    })
}

fn entry_for_holding_guests_sources(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("guests".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 2 {
        return Some(if base == 3 {
            Entry::Link(Link::Guests)
        } else {
            Entry::Nav
        });
    }
    if parts[base + 2] != "records" {
        return Some(Entry::Unavailable);
    }
    if parts.len() <= base + 5
        || !matches!(parts[base + 3], "pms_hotel_sources" | "pms_entry")
    {
        return None;
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(if parts[base + 3] == "pms_entry" {
        Entry::Link(Link::Entry(id))
    } else {
        Entry::Nav
    })
}

fn entry_for_holding_approvals_entry(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("approvals".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 2 {
        return Some(if base == 3 {
            Entry::Link(Link::Accounts)
        } else {
            Entry::Nav
        });
    }
    if parts[base + 2] != "records" {
        return Some(Entry::Unavailable);
    }
    if parts.len() <= base + 5 || parts[base + 3] != "pms_entry" {
        return None;
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::Entry(id)))
}

fn entry_for_holding_guest_accounts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("guest-accounts".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == base + 2 {
        return Some(if base == 3 {
            Entry::Link(Link::Accounts)
        } else {
            Entry::Nav
        });
    }
    if parts[base + 2] != "records" {
        return Some(Entry::Unavailable);
    }
    if parts.len() <= base + 5
        || !matches!(parts[base + 3], "pms_record" | "pms_hotel_sources")
    {
        return None;
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(if parts[base + 3] == "pms_hotel_sources" {
        Link::AccountHotelSources(id)
    } else {
        Link::Account(id)
    }))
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
        || parts[base + 2] != "records"
        || parts[base + 3] != "pms_record"
        || parts.len() <= base + 5
    {
        return None;
    }
    let Some(area) = pct(parts[base + 1]) else {
        return None;
    };
    if !matches!(area.as_str(), "front-desk" | "reports" | "approvals") {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    let section = section.as_str();
    if id.trim() != id
        || !id_ok(&id, STAY_MAX)
        || section.is_empty()
        || !document_record_section_ok(section)
        || (area == "approvals" && section != "overview")
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(if area == "front-desk" {
        Link::FrontDeskRecord(parts[base + 3].to_owned(), id)
    } else {
        Link::Stay(id)
    }))
}

fn entry_for_holding_rooms_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("rooms".to_owned())
        || parts[base + 2] != "records"
        || !matches!(parts[base + 3], "pms_record" | "pms_entry")
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::RoomsRecord(
        parts[base + 3].to_owned(),
        id,
    )))
}

fn entry_for_holding_reservations_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("reservations".to_owned())
        || parts[base + 2] != "records"
        || !matches!(
            parts[base + 3],
            "pms_entry" | "pms_record" | "pms_hotel_sources" | "pms_hotel_record"
        )
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::ReservationsRecord(
        parts[base + 3].to_owned(),
        id,
    )))
}

fn entry_for_holding_hotel(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || parts[base + 2] != "records"
        || parts[base + 3] != "pms_hotel_record"
        || parts.len() <= base + 5
    {
        return None;
    }
    let Some(area) = pct(parts[base + 1]) else {
        return Some(Entry::Unavailable);
    };
    if !matches!(area.as_str(), "guests" | "rooms" | "approvals" | "dashboard" | "reports" | "guest-accounts" | "front-desk" | "housekeeping" | "cashier") {
        return if area == "minibar" {
            None
        } else {
            Some(Entry::Unavailable)
        };
    }
    if slug.is_empty() || parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(found) = pct(parts[2]) else {
        return Some(Entry::Unavailable);
    };
    if found != slug {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id
        || !id_ok(&id, HOTEL_MAX)
        || section.is_empty()
        || !document_record_section_ok(&section)
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::Hotel(id)))
}

fn entry_for_holding_minibar(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        _ => return None,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("minibar".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.get(base + 2) == Some(&"records") {
        if parts.len() != base + 6 {
            return Some(Entry::Unavailable);
        }
        let Some(id) = pct(parts[base + 4]) else {
            return Some(Entry::Unavailable);
        };
        let Some(section) = pct(parts[base + 5]) else {
            return Some(Entry::Unavailable);
        };
        let valid = id.trim() == id && section == "overview";
        return Some(match parts[base + 3] {
            "pms_record" if valid && id_ok(&id, STAY_MAX) => Entry::Link(Link::Stay(id)),
            "pms_hotel_record" if valid && id_ok(&id, HOTEL_MAX) => Entry::Link(Link::Hotel(id)),
            "pms_entry" | "pms_hotel_sources" if valid && id_ok(&id, STAY_MAX) => Entry::Nav,
            _ => Entry::Unavailable,
        });
    }
    if parts.len() != base + 2 {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::Minibar))
}

fn entry_for_holding_presenter_pms(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 5
        || parts[1] != "holdings"
        || parts[3] != "_presenters"
        || parts[4] != "pms"
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Nav)
}

fn entry_for_holding_front_desk_hotel_sources(path: &str, _slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() <= base + 5
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("front-desk".to_owned())
        || parts[base + 2] != "records"
        || parts[base + 3] != "pms_hotel_sources"
    {
        return None;
    }
    Some(Entry::Unavailable)
}

fn entry_for_holding_front_desk_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("front-desk".to_owned())
        || parts[base + 2] != "records"
    {
        return None;
    }
    if parts.len() < base + 6 && parts[base + 3] != "pms_entry" {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != base + 6 {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[base + 4]) else {
        return Some(Entry::Unavailable);
    };
    let Some(section) = pct(parts[base + 5]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) || section != "overview" {
        return Some(Entry::Unavailable);
    }
    Some(match parts[base + 3] {
        "pms_entry" | "pms_record" => Entry::Link(Link::FrontDeskRecord(
            parts[base + 3].to_owned(),
            id,
        )),
        _ => Entry::Unavailable,
    })
}

fn entry_for_holding_front_desk(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return None,
    };
    if parts.len() != base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("front-desk".to_owned())
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    Some(if base == 3 {
        Entry::Link(Link::Stays)
    } else {
        Entry::Nav
    })
}

fn entry_for_holding_record_slot(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.get(1) != Some(&"holdings") || parts.get(3) != Some(&"@record") {
        return None;
    }
    if parts.get(4) == Some(&"pms") && parts.get(5) == Some(&"documents") {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Nav)
}

fn entry_for_holding_document(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let base = match parts.get(3) {
        Some(&"pms") => 3,
        Some(&"@record") if parts.get(4) == Some(&"pms") => 4,
        _ => return Entry::Nav,
    };
    if parts.len() < base + 2
        || parts[1] != "holdings"
        || pct(parts[base + 1]) != Some("documents".to_owned())
    {
        return Entry::Nav;
    }
    if parts.len() == base + 2 {
        if base == 4 {
            return Entry::Nav;
        }
        if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Documents);
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) {
        return Entry::Unavailable;
    }
    if parts.len() > base + 4 {
        return Entry::Unavailable;
    }
    let Some(id) = pct(parts[base + 2]) else {
        return Entry::Unavailable;
    };
    if id.trim() != id || !id_ok(&id, DOC_MAX) {
        return Entry::Unavailable;
    }
    let mut section = "";
    if parts.len() == base + 4 {
        let Some(decoded) = pct(parts[base + 3]) else {
            return Entry::Unavailable;
        };
        if decoded.is_empty() || !document_record_section_ok(&decoded) {
            return Entry::Unavailable;
        }
        section = if decoded == "overview" {
            "overview"
        } else {
            ""
        };
    }
    Entry::Link(Link::Document(id, section))
}

fn entry_for_front_notifications(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[1] != "front" || parts[parts.len() - 1] != "notifications" {
        return None;
    }
    let location = match parts.len() {
        6 => String::new(),
        7 if parts[5] == "holding" => "holding".to_owned(),
        8 if parts[5] == "branches" => format!("branches/{}", parts[6]),
        8 if parts[5] == "departments" => format!("departments/{}", parts[6]),
        10 if parts[5] == "branches" && parts[7] == "departments" => {
            format!("branches/{}/departments/{}", parts[6], parts[8])
        }
        _ => return Some(Entry::Unavailable),
    };
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if !location.is_empty() {
        for segment in location.split('/') {
            if !matches!(segment, "holding" | "branches" | "departments")
                && (segment.trim() != segment || !id_ok(segment, STAY_MAX))
            {
                return Some(Entry::Unavailable);
            }
        }
    }
    Some(Entry::Link(Link::Notifications(
        parts[3].to_owned(),
        location,
    )))
}

fn entry_for_front_cashier(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[1] != "front" {
        return None;
    }
    let Some(at) = parts
        .iter()
        .enumerate()
        .skip(5)
        .map(|(index, _part)| index)
        .find(|index| {
            parts[*index] == "cashier"
                && (*index + 1 == parts.len() || parts[*index + 1] == "records")
                && match *index {
                    5 => true,
                    6 => parts[5] == "holding",
                    7 => parts[5] == "branches" || parts[5] == "departments",
                    9 => parts[5] == "branches" && parts[7] == "departments",
                    _ => false,
                }
        })
    else {
        return None;
    };
    let segments: Vec<&str> = match at {
        5 => Vec::new(),
        6 => Vec::new(),
        7 => vec![parts[6]],
        9 => vec![parts[6], parts[8]],
        _ => return Some(Entry::Unavailable),
    };
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in std::iter::once(parts[3]).chain(segments.iter().copied()) {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if at + 1 == parts.len() {
        return Some(Entry::Link(Link::Shifts));
    }
    if at == 5 || parts.len() != at + 5 || parts[at + 1] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[at + 3];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[at + 4] == "overview" && parts[at + 2] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[at + 4] == "overview" && parts[at + 2] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[at + 4] == "overview"
        && matches!(parts[at + 2], "pms_entry" | "pms_hotel_sources")
    {
        Some(if at == 6 {
            Entry::Link(Link::Shifts)
        } else {
            Entry::Nav
        })
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_department_shifts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "departments"
        || parts[7] != "shifts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() != 8 {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::Shifts))
}

fn entry_for_front_department(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 7 || parts[1] != "front" || parts[5] != "departments" {
        return None;
    }
    if parts.len() > 7
        && matches!(
            parts[7],
            "cashier"
                | "front-desk"
                | "guest-accounts"
                | "history"
                | "housekeeping"
                | "kitchen"
                | "night-audit"
                | "notifications"
                | "reservations"
                | "rooms"
                | "sale"
                | "shifts"
                | "today"
        )
    {
        return None;
    }
    if parts.len() != 7 {
        return Some(Entry::Unavailable);
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        let Some(segment) = pct(segment) else {
            return Some(Entry::Unavailable);
        };
        if segment.trim() != segment || !id_ok(&segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    Some(Entry::Nav)
}

fn entry_for_front_rooms(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[1] != "front" {
        return Entry::Nav;
    }
    if parts.len() >= 7 && parts[5] == "holding" && parts[6] == "sale" {
        return Entry::Unavailable;
    }
    let Some(at) = parts
        .iter()
        .enumerate()
        .skip(5)
        .map(|(index, _part)| index)
        .find(|index| {
            parts[*index] == "rooms"
                && (*index + 1 == parts.len() || parts[*index + 1] == "records")
                && match *index {
                    5 => true,
                    6 => parts[5] == "holding",
                    7 => parts[5] == "branches" || parts[5] == "departments",
                    9 => parts[5] == "branches" && parts[7] == "departments",
                    _ => false,
                }
        })
    else {
        return Entry::Nav;
    };
    let segments: Vec<&str> = match at {
        5 => Vec::new(),
        6 => Vec::new(),
        7 => vec![parts[6]],
        9 => vec![parts[6], parts[8]],
        _ => return Entry::Unavailable,
    };
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Entry::Unavailable;
    }
    for segment in std::iter::once(parts[3]).chain(segments.iter().copied()) {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Entry::Unavailable;
        }
    }
    if at + 1 == parts.len() {
        return Entry::Link(Link::Rooms);
    }
    if at == 5 || parts.len() != at + 5 || parts[at + 1] != "records" {
        return Entry::Unavailable;
    }
    let id = parts[at + 3];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Entry::Unavailable;
    }
    let department = (at == 7 && parts[5] == "departments") || at == 9;
    if department
        && parts[at + 4] == "overview"
        && matches!(
            parts[at + 2],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
    {
        return Entry::Link(Link::RoomsRecord(
            parts[at + 2].to_owned(),
            id.to_owned(),
        ));
    }
    if parts[at + 4] == "overview" && parts[at + 2] == "pms_record" {
        Entry::Link(Link::Stay(id.to_owned()))
    } else if parts[at + 4] == "overview" && parts[at + 2] == "pms_hotel_record" {
        Entry::Link(Link::Hotel(id.to_owned()))
    } else if parts[at + 4] == "overview"
        && matches!(parts[at + 2], "pms_entry" | "pms_hotel_sources")
    {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn entry_for_front_kitchen(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 6
        || parts[1] != "front"
        || parts[5] != "kitchen"
    {
        return None;
    }
    if parts[4] != "pms" && parts[4] != "pos" {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    let Some(company) = pct(parts[3]) else {
        return Some(Entry::Unavailable);
    };
    if company.trim() != company || !id_ok(&company, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_scoped_kitchen(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 8
        || parts[1] != "front"
        || !matches!(parts[5], "branches" | "departments")
        || parts[7] != "kitchen"
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        let Some(segment) = pct(segment) else {
            return Some(Entry::Unavailable);
        };
        if segment.trim() != segment || !id_ok(&segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    Some(Entry::Nav)
}

fn entry_for_front_holding_kitchen(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 7
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "kitchen"
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    let Some(company) = pct(parts[3]) else {
        return Some(Entry::Unavailable);
    };
    if company.trim() != company || !id_ok(&company, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_branch_department_kitchen(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 10
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "kitchen"
    {
        return None;
    }
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6], parts[8]] {
        let Some(segment) = pct(segment) else {
            return Some(Entry::Unavailable);
        };
        if segment.trim() != segment || !id_ok(&segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_reservations(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[1] != "front" {
        return None;
    }
    let Some(reserved) = parts
        .iter()
        .enumerate()
        .skip(5)
        .map(|(index, _part)| index)
        .find(|index| {
            pct(parts[*index]) == Some("reservations".to_owned())
                && (*index + 1 == parts.len()
                    || parts
                        .get(index + 1)
                        .is_some_and(|next| pct(next) == Some("records".to_owned())))
        })
    else {
        return None;
    };
    let segments: Vec<&str> = match reserved {
        5 => Vec::new(),
        6 if parts[5] == "holding" => Vec::new(),
        7 if parts[5] == "branches" || parts[5] == "departments" => vec![parts[6]],
        9 if parts[5] == "branches" && parts[7] == "departments" => vec![parts[6], parts[8]],
        _ => return Some(Entry::Unavailable),
    };
    if slug.is_empty() || pct(parts[2]) != Some(slug.to_owned()) || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in std::iter::once(parts[3]).chain(segments.iter().copied()) {
        let Some(segment) = pct(segment) else {
            return Some(Entry::Unavailable);
        };
        if segment.trim() != segment || !id_ok(&segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if reserved + 1 == parts.len() {
        return Some(Entry::Link(Link::Reservations));
    }
    if parts.len() != reserved + 5 {
        return Some(Entry::Unavailable);
    }
    let Some(section) = pct(parts[reserved + 4]) else {
        return Some(Entry::Unavailable);
    };
    if section != "overview" {
        return Some(Entry::Unavailable);
    }
    let Some(id) = pct(parts[reserved + 3]) else {
        return Some(Entry::Unavailable);
    };
    if id.trim() != id || !id_ok(&id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    match parts[reserved + 2] {
        "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record" => {
            Some(Entry::Link(Link::ReservationsRecord(
                parts[reserved + 2].to_owned(),
                id,
            )))
        }
        _ => Some(Entry::Unavailable),
    }
}

fn entry_for_front_today(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "today"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(if parts[4] == "pms" {
            Entry::Link(Link::Today)
        } else {
            Entry::Unavailable
        });
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    let authorized = parts[4] == "pms" && parts[11] == "overview" && parts[9] == "pms_record";
    let hotel = parts[4] == "pms" && parts[11] == "overview" && parts[9] == "pms_hotel_record";
    let entry = parts[4] == "pms" && parts[11] == "overview" && parts[9] == "pms_entry";
    let legacy = parts[4] == "pms" && parts[11] == "overview" && parts[9] == "pms_hotel_sources";
    if authorized {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if hotel {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if entry {
        Some(Entry::Link(Link::Entry(id.to_owned())))
    } else if legacy {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_department_today(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "departments"
        || parts[7] != "today"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(Entry::Link(Link::Today));
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[11] == "overview" && parts[9] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_entry" {
        Some(Entry::Link(Link::Entry(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_sources" {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_bare_today(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[1] != "front" || parts[5] != "today" {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 6 {
        return Some(Entry::Link(Link::Today));
    }
    if parts.len() != 10 || parts[6] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[8];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[9] == "overview" && parts[7] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[9] == "overview" && parts[7] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[9] == "overview" && parts[7] == "pms_entry" {
        Some(Entry::Link(Link::Entry(id.to_owned())))
    } else if parts[9] == "overview" && parts[7] == "pms_hotel_sources" {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_holding_today(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 7
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "today"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 7 {
        return Some(Entry::Link(Link::Today));
    }
    if parts.len() != 11 || parts[7] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[9];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[10] == "overview" && parts[8] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[10] == "overview" && parts[8] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[10] == "overview" && parts[8] == "pms_entry" {
        Some(Entry::Link(Link::Entry(id.to_owned())))
    } else if parts[10] == "overview" && parts[8] == "pms_hotel_sources" {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_department_housekeeping(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "departments"
        || parts[7] != "housekeeping"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(Entry::Link(Link::Housekeeping));
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[11] == "overview" && parts[9] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[11] == "overview"
        && matches!(parts[9], "pms_entry" | "pms_hotel_sources")
    {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_branch_department_housekeeping(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 10
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "housekeeping"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6], parts[8]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 10 {
        return Some(Entry::Link(Link::Housekeeping));
    }
    if parts.len() != 14 || parts[10] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[12];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[13] == "overview" && parts[11] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[13] == "overview" && parts[11] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[13] == "overview"
        && matches!(parts[11], "pms_entry" | "pms_hotel_sources")
    {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_housekeeping(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[1] != "front" || parts[5] != "housekeeping" {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 6 {
        return Some(Entry::Link(Link::Housekeeping));
    }
    if parts.len() != 10 || parts[6] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[8];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[9] == "overview" && parts[7] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[9] == "overview" && parts[7] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[9] == "overview" && matches!(parts[7], "pms_entry" | "pms_hotel_sources") {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_holding_housekeeping_records(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "housekeeping"
        || parts[7] != "records"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != 11 {
        return Some(Entry::Unavailable);
    }
    let id = parts[9];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[10] == "overview" && parts[8] == "pms_record" {
        Some(Entry::Link(Link::HousekeepingTask(id.to_owned())))
    } else if parts[10] == "overview" && parts[8] == "pms_entry" {
        Some(Entry::Link(Link::HousekeepingEntry(id.to_owned())))
    } else if parts[10] == "overview" && parts[8] == "pms_hotel_sources" {
        Some(Entry::Link(Link::Housekeeping))
    } else if parts[10] == "overview" && parts[8] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_branch_history(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "history"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 && parts[4] == "pms" {
        Some(Entry::Link(Link::History))
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_branch_department_history(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 10
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "history"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6], parts[8]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 10 {
        return Some(Entry::Nav);
    }
    if parts.len() == 13
        && parts[10] == "receipts"
        && parts[11].trim() == parts[11]
        && id_ok(parts[11], STAY_MAX)
        && parts[12] == "overview"
    {
        return Some(Entry::Link(Link::HistoryReceipt(parts[11].to_owned())));
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_department_history(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "departments"
        || parts[7] != "history"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(Entry::Nav);
    }
    if parts.len() == 11
        && parts[8] == "receipts"
        && parts[9].trim() == parts[9]
        && id_ok(parts[9], STAY_MAX)
        && parts[10] == "overview"
    {
        return Some(Entry::Link(Link::HistoryReceipt(parts[9].to_owned())));
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_history(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[1] != "front" || parts[5] != "history" {
        return None;
    }
    if slug.is_empty() || parts[2] != slug {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 6 && parts[4] == "pms" {
        Some(Entry::Link(Link::History))
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_holding_history(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 7
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "history"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 7 && parts[4] == "pms" {
        Some(Entry::Link(Link::History))
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_holding_shifts_receipts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "shifts"
        || parts[7] != "receipts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != 10
        || parts[8].trim() != parts[8]
        || !id_ok(parts[8], STAY_MAX)
        || parts[9] != "overview"
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_holding_shifts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 7
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "shifts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != 7 {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_branch_department_shifts_receipts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 11
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "shifts"
        || parts[10] != "receipts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6], parts[8]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() != 13
        || parts[11].trim() != parts[11]
        || !id_ok(parts[11], STAY_MAX)
        || parts[12] != "overview"
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_branch_sale_receipts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 9
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "sale"
        || parts[8] != "receipts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() != 11
        || parts[9].trim() != parts[9]
        || !id_ok(parts[9], STAY_MAX)
        || parts[10] != "overview"
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_holding_sale_receipts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "sale"
        || parts[7] != "receipts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != 10
        || parts[8].trim() != parts[8]
        || !id_ok(parts[8], STAY_MAX)
        || parts[9] != "overview"
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Unavailable)
}

fn entry_for_front_department_front_desk(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "departments"
        || parts[7] != "front-desk"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(Entry::Link(Link::Stays));
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[11] == "overview" && matches!(parts[9], "pms_record" | "pms_entry") {
        Some(Entry::Link(Link::FrontDeskRecord(
            parts[9].to_owned(),
            id.to_owned(),
        )))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_sources" {
        Some(Entry::Unavailable)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_branch_department_front_desk(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 10
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "front-desk"
    {
        return None;
    }
    if parts.len() == 14
        && parts[4] == "pos"
        && parts[10] == "records"
        && parts[13] == "overview"
        && matches!(
            parts[11],
            "pos_sale" | "pos_shift" | "pos_receipt" | "pos_day_report" | "pos_report"
                | "pos_initial_stock"
        )
        && !slug.is_empty()
        && parts[2] == slug
        && [parts[3], parts[6], parts[8], parts[12]].iter().all(|segment| {
            let segment = *segment;
            segment.trim() == segment && id_ok(segment, STAY_MAX)
        })
    {
        return Some(Entry::Nav);
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6], parts[8]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 10 {
        return Some(Entry::Link(Link::Stays));
    }
    if parts.len() != 14 || parts[10] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[12];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[13] == "overview" && matches!(parts[11], "pms_record" | "pms_entry") {
        Some(Entry::Link(Link::FrontDeskRecord(
            parts[11].to_owned(),
            id.to_owned(),
        )))
    } else if parts[13] == "overview" && parts[11] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[13] == "overview" && parts[11] == "pms_hotel_sources" {
        Some(Entry::Unavailable)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_branch_front_desk(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "front-desk"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(Entry::Link(Link::Stays));
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[11] == "overview" && matches!(parts[9], "pms_record" | "pms_entry") {
        Some(Entry::Link(Link::FrontDeskRecord(
            parts[9].to_owned(),
            id.to_owned(),
        )))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_sources" {
        Some(Entry::Unavailable)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_holding_front_desk(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 7
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "front-desk"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 7 {
        return Some(Entry::Link(Link::Stays));
    }
    if parts.len() != 11 || parts[7] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[9];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[10] == "overview" && matches!(parts[8], "pms_record" | "pms_entry") {
        Some(Entry::Link(Link::FrontDeskRecord(
            parts[8].to_owned(),
            id.to_owned(),
        )))
    } else if parts[10] == "overview" && parts[8] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[10] == "overview" && parts[8] == "pms_hotel_sources" {
        Some(Entry::Unavailable)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_bare_front_desk(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[1] != "front" || parts[5] != "front-desk" {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 6 {
        Some(Entry::Link(Link::Stays))
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_branch_department_night_audit(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 10
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "night-audit"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6], parts[8]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 10 {
        return Some(Entry::Link(Link::NightAudit(format!(
            "branches/{}/departments/{}",
            parts[6], parts[8]
        ))));
    }
    if parts.len() != 14 || parts[10] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[12];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[13] == "overview" && parts[11] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[13] == "overview" && parts[11] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[13] == "overview"
        && matches!(parts[11], "pms_entry" | "pms_hotel_sources")
    {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_department_night_audit(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "departments"
        || parts[7] != "night-audit"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(Entry::Link(Link::NightAudit(String::new())));
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[11] == "overview" && parts[9] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[11] == "overview"
        && matches!(parts[9], "pms_entry" | "pms_hotel_sources")
    {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_branch_night_audit(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "night-audit"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(Entry::Link(Link::NightAudit(format!("branches/{}", parts[6]))));
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[11] == "overview" && parts[9] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[11] == "overview"
        && matches!(parts[9], "pms_entry" | "pms_hotel_sources")
    {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_branch_guest_accounts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "guest-accounts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(Entry::Link(Link::Accounts));
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[11] == "overview" && parts[9] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_sources" {
        Some(Entry::Link(Link::AccountHotelSources(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_entry" {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_branch_department_guest_accounts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 10
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "guest-accounts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6], parts[8]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 10 {
        return Some(Entry::Link(Link::Accounts));
    }
    if parts.len() != 14 || parts[10] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[12];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[13] == "overview" && parts[11] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[13] == "overview" && parts[11] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[13] == "overview" && parts[11] == "pms_hotel_sources" {
        Some(Entry::Link(Link::AccountHotelSources(id.to_owned())))
    } else if parts[13] == "overview" && parts[11] == "pms_entry" {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_department_guest_accounts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 8
        || parts[1] != "front"
        || parts[5] != "departments"
        || parts[7] != "guest-accounts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment, STAY_MAX) {
            return Some(Entry::Unavailable);
        }
    }
    if parts.len() == 8 {
        return Some(Entry::Link(Link::Accounts));
    }
    if parts.len() != 12 || parts[8] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[10];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[11] == "overview" && parts[9] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_hotel_sources" {
        Some(Entry::Link(Link::AccountHotelSources(id.to_owned())))
    } else if parts[11] == "overview" && parts[9] == "pms_entry" {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_holding_night_audit(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 7
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "night-audit"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 7 {
        return Some(Entry::Link(Link::NightAudit(String::new())));
    }
    if parts.len() != 11 || parts[7] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[9];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[10] == "overview" && parts[8] == "pms_record" {
        Some(Entry::Link(Link::Stay(id.to_owned())))
    } else if parts[10] == "overview" && parts[8] == "pms_hotel_record" {
        Some(Entry::Link(Link::Hotel(id.to_owned())))
    } else if parts[10] == "overview"
        && matches!(parts[8], "pms_entry" | "pms_hotel_sources")
    {
        Some(Entry::Nav)
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_holding_guest_accounts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 7
        || parts[1] != "front"
        || parts[5] != "holding"
        || parts[6] != "guest-accounts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 7 {
        return Some(Entry::Link(Link::Accounts));
    }
    if parts.len() != 11 || parts[7] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[9];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[10] == "overview"
        && matches!(
            parts[8],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
    {
        Some(Entry::Link(Link::AccountRecord(
            parts[8].to_owned(),
            id.to_owned(),
        )))
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_guest_accounts(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6
        || parts[1] != "front"
        || parts[5] != "guest-accounts"
    {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 6 {
        return Some(Entry::Link(Link::Accounts));
    }
    if parts.len() != 10 || parts[6] != "records" {
        return Some(Entry::Unavailable);
    }
    let id = parts[8];
    if id.trim() != id || !id_ok(id, STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts[9] == "overview"
        && matches!(
            parts[7],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        )
    {
        Some(Entry::Link(Link::AccountRecord(
            parts[7].to_owned(),
            id.to_owned(),
        )))
    } else {
        Some(Entry::Unavailable)
    }
}

fn entry_for_front_night_audit(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[1] != "front" || parts[5] != "night-audit" {
        return None;
    }
    if slug.is_empty() || parts[2] != slug || parts[4] != "pms" {
        return Some(Entry::Unavailable);
    }
    if parts[3].trim() != parts[3] || !id_ok(parts[3], STAY_MAX) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 6 {
        return Some(Entry::Link(Link::NightAudit(String::new())));
    }
    Some(Entry::Unavailable)
}

fn work_in_scope(context: &erpx_client::Context, work: &erpx_client::WorkContext) -> bool {
    context.branch().is_none() || work.branch_slug() == context.branch()
}

fn front_session(
    context: &erpx_client::Context,
    work: Option<&erpx_client::WorkContext>,
    slug: &str,
) -> Option<SessionFrontChoice> {
    let work = work.filter(|work| work_in_scope(context, work))?;
    session_front_choice(Some(work), slug).filter(|session| session.choice.id == context.company())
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

fn holding_front_choice(
    context: &erpx_client::Context,
    work: Option<&erpx_client::WorkContext>,
    holding: &str,
) -> Option<FrontCompanyChoice> {
    let work = work.filter(|work| work_in_scope(context, work))?;
    if !work.valid() || !erpx_client::slug(holding) || work.branch_slug().is_some() {
        return None;
    }
    if work.lease_expired(erpx_client::now_ms()) {
        return None;
    }
    let id = work.company_id()?.trim();
    if id.is_empty() || id.chars().count() > 256 || id.chars().any(char::is_control) {
        return None;
    }
    if id != context.company() {
        return None;
    }
    let company_slug = work.company_slug()?;
    if !erpx_client::slug(company_slug) {
        return None;
    }
    let label = work
        .company_name()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| company_slug.to_owned());
    Some(FrontCompanyChoice {
        id: id.to_owned(),
        label,
        holding: holding.to_owned(),
        slug: company_slug.to_owned(),
    })
}

fn front_branch_ok(raw: Option<&str>, slug: &str, locations: &[String]) -> bool {
    let Some(raw) = raw else {
        return true;
    };
    if slug.is_empty() {
        return true;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let (kind, raw) = if parts.get(1) == Some(&"front") {
        if parts.len() < 7 || pct(parts[2]) != Some(slug.to_owned()) || parts[4] != "pms" {
            return true;
        }
        match parts[5] {
            "branches" => ("branches", parts[6]),
            "departments" => ("departments", parts[6]),
            _ => return true,
        }
    } else if parts.len() >= 5 && pct(parts[1]) == Some(slug.to_owned()) {
        match parts[3] {
            "branches" => ("branches", parts[4]),
            "departments" => ("departments", parts[4]),
            _ => return true,
        }
    } else {
        return true;
    };
    let Some(segment) = pct(raw) else {
        return true;
    };
    if segment.trim() != segment || !id_ok(&segment, STAY_MAX) {
        return true;
    }
    let prefix = format!("{kind}/{segment}");
    locations
        .iter()
        .any(|location| location == &prefix || location.starts_with(&format!("{prefix}/")))
}

fn night_location_ok(linked: &Option<String>, session: &[String]) -> bool {
    match linked {
        Some(location) if !location.is_empty() => {
            session.iter().any(|authorized| authorized == location)
        }
        _ => true,
    }
}

fn notification_locations(linked: &Option<(String, String)>, session: &[String]) -> Vec<String> {
    match linked {
        Some((_, location)) if !location.is_empty() => {
            if session.iter().any(|authorized| authorized == location) {
                vec![location.clone()]
            } else {
                Vec::new()
            }
        }
        _ => session.to_vec(),
    }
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

fn login_params(raw: &str) -> Option<(Option<String>, Option<String>)> {
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path != "/login" {
        return None;
    }
    let head = raw.split('#').next().unwrap_or_default();
    let query = head.split_once('?').map(|(_, query)| query).unwrap_or_default();
    let param = |key: &str| {
        query.split('&').find_map(|part| {
            part.strip_prefix(&format!("{key}="))
                .and_then(front_remembered)
        })
    };
    Some((param("next"), param("reason")))
}

fn front_base_entry(raw: Option<&str>, slug: &str) -> bool {
    let Some(raw) = raw else {
        return false;
    };
    if slug.is_empty() {
        return false;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let ok = |part: &str| {
        pct(part).is_some_and(|value| value.trim() == value && id_ok(&value, STAY_MAX))
    };
    let tail = |rest: &[&str]| match rest {
        [] => true,
        ["holding"] => true,
        ["branches", branch] => ok(branch),
        ["departments", department] => ok(department),
        ["branches", branch, "departments", department] => ok(branch) && ok(department),
        _ => false,
    };
    if parts.get(1) == Some(&"front") {
        return parts.len() >= 5
            && pct(parts[2]) == Some(slug.to_owned())
            && ok(parts[3])
            && parts[4] == "pms"
            && tail(&parts[5..]);
    }
    if parts.len() >= 3 {
        let rest = &parts[3..];
        let rest = if rest.last() == Some(&"") {
            &rest[..rest.len() - 1]
        } else {
            rest
        };
        return pct(parts[1]) == Some(slug.to_owned()) && ok(parts[2]) && tail(rest);
    }
    false
}

fn first_work_screen(permissions: &[String]) -> Option<Screen> {
    let has = |permission: &str| permissions.iter().any(|held| held == permission);
    if has("pms.read") {
        Some(Screen::Home)
    } else if has("pms.reservations") {
        Some(Screen::Reservations)
    } else if has("pms.frontdesk") {
        Some(Screen::Home)
    } else if has("pms.housekeeping") || has("pms.maintenance") {
        Some(Screen::Rooms)
    } else if has("pms.inspect") {
        Some(Screen::Housekeeping)
    } else if has("pms.cashier") {
        Some(Screen::Accounts)
    } else if has("pms.audit") {
        Some(Screen::NightAudit)
    } else {
        None
    }
}

fn base_first_screen(
    raw: Option<&str>,
    slug: &str,
    front: &FrontAccess,
    work: Option<&erpx_client::WorkContext>,
) -> Option<Screen> {
    if !matches!(front, FrontAccess::Redirect(_)) || !front_base_entry(raw, slug) {
        return None;
    }
    first_work_screen(work?.permissions())
}

fn front_access_entry(raw: Option<&str>) -> bool {
    let Some(raw) = raw else {
        return false;
    };
    matches!(
        raw.split(['?', '#']).next().unwrap_or_default(),
        "/front-access" | "/front-access/"
    )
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
        let raw = crate::document_cookies(&web_sys::window()?.document()?);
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
                Link::Rooms => Screen::Rooms,
                Link::Stay(_) => Screen::Stay,
                Link::Stays => Screen::Stays,
                Link::Hotel(_) => Screen::Hotel,
                Link::Reservation(_) => Screen::Reservation,
                Link::Documents => Screen::Documents,
                Link::Document(..) => Screen::Document,
                Link::Refund(_) => Screen::Refund,
                Link::Shifts => Screen::Cashier,
                Link::Notifications(..) => Screen::Notifications,
                Link::Today => Screen::Today,
                Link::Reservations => Screen::Reservations,
                Link::Housekeeping => Screen::Housekeeping,
                Link::HousekeepingEntry(_) => Screen::Housekeeping,
                Link::HousekeepingTask(_) => Screen::Housekeeping,
                Link::Entry(_) => Screen::Accounts,
                Link::Account(_) => Screen::Accounts,
                Link::Accounts => Screen::Accounts,
                Link::Guests => Screen::Guests,
                Link::AccountHotelSources(_) => Screen::Accounts,
                Link::AccountRecord(..) => Screen::Accounts,
                Link::FrontLogin(..) => Screen::FrontLogin,
                Link::RoomsRecord(..) => Screen::Room,
                Link::ReservationsRecord(..) => Screen::Reservations,
                Link::FrontDeskRecord(..) => Screen::Stay,
                Link::SnapshotEntry(..) => Screen::Document,
                Link::NightAudit(_) => Screen::NightAudit,
                Link::NightEntry(..) => Screen::NightAudit,
                Link::Import => Screen::Import,
                Link::Reports => Screen::Reports,
                Link::Minibar => Screen::Inventory,
                Link::Settings => Screen::Settings,
                Link::SettingsRecord(_) => Screen::Settings,
                Link::History => Screen::History,
                Link::HistoryReceipt(_) => Screen::History,
                Link::RoleChoice(_) => Screen::RoleChoice,
                Link::Launch(_) => Screen::RoleChoice,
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
fn HotelView(port: Port, slug: String, id: String) -> Element {
    HotelSetupRecordSection(port.0, slug, id, "overview".to_owned())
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
fn DocumentsView(port: Port, slug: String) -> Element {
    Documents(port.0, slug)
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
fn EntryView(port: Port, slug: String, id: String) -> Element {
    EntryRecord(port.0, slug, id)
}

#[component]
fn AccountView(port: Port, slug: String, id: String) -> Element {
    GuestAccountRecord(port.0, slug, id)
}

#[component]
fn AccountRecordView(port: Port, slug: String, kind: String, id: String) -> Element {
    GuestAccountRecordKindSection(port.0, slug, id, kind, "overview".to_owned())
}

#[component]
fn AccountHotelSourcesView(port: Port, slug: String, id: String) -> Element {
    GuestAccountRecordKindSection(
        port.0,
        slug,
        id,
        "pms_hotel_sources".to_owned(),
        "overview".to_owned(),
    )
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
fn HousekeepingEntryView(port: Port, slug: String, id: String) -> Element {
    HousekeepingRecordSection(port.0, slug, id, "pms_entry".to_owned(), "overview".to_owned())
}

#[component]
fn HousekeepingTaskView(port: Port, slug: String, id: String) -> Element {
    HousekeepingRecordSection(port.0, slug, id, "pms_record".to_owned(), "overview".to_owned())
}

#[component]
fn RoomsRecordView(port: Port, slug: String, kind: String, id: String) -> Element {
    RoomsRecordSection(port.0, slug, id, kind, "overview".to_owned())
}

#[component]
fn ReservationsRecordView(port: Port, slug: String, kind: String, id: String) -> Element {
    ReservationsRecordSection(port.0, slug, id, kind, "overview".to_owned())
}

#[component]
fn FrontDeskRecordView(port: Port, slug: String, kind: String, id: String) -> Element {
    FrontDeskRecordSection(port.0, slug, id, kind, "overview".to_owned())
}

#[component]
fn SnapshotEntryView(port: Port, slug: String, id: String, document_id: String) -> Element {
    SnapshotEntryRecordSection(port.0, slug, id, document_id, "overview".to_owned())
}

#[component]
fn NightAuditView(port: Port, slug: String, id: String) -> Element {
    if id.is_empty() {
        NightAudit(port.0, slug)
    } else {
        EntryRecord(port.0, slug, id)
    }
}

#[component]
fn CashierView(port: Port, slug: String) -> Element {
    Cashier(port.0, slug)
}

#[component]
fn HistoryView(port: Port, slug: String) -> Element {
    History(port.0, slug)
}

#[component]
fn HistoryReceiptView(port: Port, slug: String, id: String) -> Element {
    HistoryReceiptRecordSection(port.0, slug, "pms".to_owned(), id, "overview".to_owned())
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
fn SettingsRecordView(port: Port, slug: String, id: String) -> Element {
    SettingsRecordSection(
        port.0,
        slug,
        id,
        "pms_hotel_sources".to_owned(),
        "overview".to_owned(),
    )
}

#[component]
fn ImportView(port: Port, slug: String) -> Element {
    Import(port.0, slug)
}

fn work_role_error(error: &RoleError) -> PmsError {
    match error {
        RoleError::Unauthenticated(_) => PmsError::Unauthorized,
        RoleError::Conflict(message) => PmsError::Conflict(message.clone()),
        RoleError::Transport(message) => PmsError::Unavailable(message.clone()),
        RoleError::Malformed(message) => PmsError::Invalid(message.clone()),
        RoleError::Http {
            status,
            code,
            message,
        } => match status {
            401 => PmsError::Unauthorized,
            403 => PmsError::Forbidden,
            404 => PmsError::NotFound,
            409 => PmsError::Conflict(message.clone()),
            _ => PmsError::Unavailable(format!("http {status} {code}: {message}")),
        },
    }
}

fn work_role_result(
    result: &Result<RoleList, RoleError>,
    company: &str,
    next: &str,
) -> Result<WorkRoleChoices, PmsError> {
    match result {
        Ok(list) => {
            let selected = selected_still_valid(list, company);
            Ok(WorkRoleChoices {
                company_id: company.to_owned(),
                company_name: company.to_owned(),
                revision: list.revision,
                selected_id: selected.then(|| list.selected.clone()).flatten(),
                target: selected.then(|| next.to_owned()),
                options: visible_options(list, company)
                    .into_iter()
                    .map(|option| WorkRoleOption {
                        assignment_id: option.id,
                        assignment_version: option.version,
                        label: option.label,
                        purchase_purpose: "new-work".to_owned(),
                        source_record: false,
                    })
                    .collect(),
            })
        }
        Err(error) => Err(work_role_error(error)),
    }
}

fn role_choice_key(slug: &str, context: &erpx_client::Context, role: &RoleEntry) -> String {
    format!(
        "{}-{}-{}-{}-{}-{}",
        Screen::RoleChoice.key(),
        tenant_key(context),
        slug,
        role.company,
        role.next,
        role.changed
    )
}

#[component]
fn RoleChoiceView(port: RoleWrap, slug: String, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let mut epoch = use_signal(|| 0u64);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let retry = matches!(&got, Some(Err(error)) if !matches!(error, RoleError::Http { status: 403 | 404, .. }));
    let mapped = got.as_ref().map(|result| work_role_result(result, &company, &next));
    let apps_href = if slug.is_empty() {
        String::new()
    } else {
        format!("/apps/{slug}")
    };
    rsx! {
        div { class: "pms-root",
            { ChooseWorkRole(true, changed, true, "pms".to_owned(), company.clone(), next.clone(), apps_href, "PMS".to_owned(), false, mapped) }
            if retry {
                button {
                    class: "pms-btn pms-btn-ghost",
                    type: "button",
                    onclick: move |_| {
                        let current = *epoch.read();
                        epoch.set(current.wrapping_add(1));
                    },
                    "Check again"
                }
            }
        }
    }
}

#[component]
fn NotificationsView(
    port: Port,
    holding: String,
    company: String,
    choices: Vec<FrontCompanyChoice>,
    locations: Vec<String>,
) -> Element {
    FrontNotifications(port.0, "pms".to_owned(), holding, company, choices, locations, None)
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
    let mut role_memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn RolePort>>)
    });
    let work_memo = use_signal({
        let base = stand.base.clone();
        let slug = stand.slug.clone();
        let headers = stand.headers.clone();
        move || crate::select::live_window_context(&base, &slug, &headers).1
    });
    let gate_context = match &opened {
        Gate::Open(context) => Some(context.clone()),
        Gate::SignInRequired => None,
    };
    let holding_locations_memo = use_signal({
        let base = stand.base.clone();
        let slug = stand.slug.clone();
        let headers = stand.headers.clone();
        move || match (&gate_context, work_memo.read().clone()) {
            (Some(context), Some(work)) => crate::select::live_window_locations(
                &base, &slug, &headers, context, &work, denied,
            ),
            _ => Vec::new(),
        }
    });
    let Gate::Open(context) = opened else {
        let raw = raw_route(&stand.slug);
        let login = raw.as_deref().and_then(login_params).or_else(|| {
            front_access_entry(raw.as_deref())
                .then(|| (Some("/front-access".to_owned()), None))
        });
        if let Some((next, reason)) = login {
            let login_port: Arc<dyn PmsPort> = Arc::new(HttpPmsPort::new(
                stand.base.clone(),
                stand.slug.clone(),
                stand.headers.clone(),
                erpx_ui::live_transport(),
            ));
            return rsx! {
                div { class: "pms-root",
                    { FrontAccessLogin(login_port, "pms".to_owned(), next, reason) }
                }
            };
        }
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
    let work = work_memo
        .read()
        .clone()
        .filter(|work| !denied && work_in_scope(&context, work));
    let choices = front_choices(&context, work.as_ref(), &stand.slug);
    let locations = front_locations(&context, work.as_ref(), &stand.slug);
    let choices = if choices.is_empty() {
        holding_front_choice(&context, work.as_ref(), &stand.slug)
            .map(|choice| vec![choice])
            .unwrap_or_default()
    } else {
        choices
    };
    let locations = if locations.is_empty()
        && holding_front_choice(&context, work.as_ref(), &stand.slug).is_some()
    {
        holding_locations_memo.read().clone()
    } else {
        locations
    };
    let front = front_decision(
        choices.clone(),
        context.company(),
        remembered_front(),
        &locations,
        front_choose(raw_route(&stand.slug).as_deref()),
    );
    let front = if !front_branch_ok(raw_route(&stand.slug).as_deref(), &stand.slug, &locations)
    {
        let scoped = authorized_front_companies(&choices, &[context.company().to_owned()]);
        if scoped.is_empty() {
            FrontAccess::Denied
        } else {
            FrontAccess::Picker(scoped)
        }
    } else {
        front
    };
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
    let role_current = role_memo.read().clone();
    if role_current.0.as_ref() != Some(&scope) || role_current.1.is_none() {
        let built: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            scope.context.company().to_owned(),
            erpx_ui::live_transport(),
        ));
        role_memo.set((Some(scope.clone()), Some(built)));
    }
    let role_port: Arc<dyn RolePort> =
        role_memo.read().clone().1.expect("memoized role port");
    let entry = continued_entry(
        &stand.slug,
        entry_for(&stand.slug, raw_route(&stand.slug)),
        scope.context.company(),
    );
    let slug = stand.slug;
    let mut linked_screen = match &entry {
        Entry::Link(Link::Room(_)) => Screen::Room,
        Entry::Link(Link::Rooms) => Screen::Rooms,
        Entry::Link(Link::Stay(_)) => Screen::Stay,
        Entry::Link(Link::Stays) => Screen::Stays,
        Entry::Link(Link::Hotel(_)) => Screen::Hotel,
        Entry::Link(Link::Reservation(_)) => Screen::Reservation,
        Entry::Link(Link::Documents) => Screen::Documents,
        Entry::Link(Link::Document(..)) => Screen::Document,
        Entry::Link(Link::Refund(_)) => Screen::Refund,
        Entry::Link(Link::Shifts) => Screen::Cashier,
        Entry::Link(Link::Notifications(..)) => Screen::Notifications,
        Entry::Link(Link::Today) => Screen::Today,
        Entry::Link(Link::Reservations) => Screen::Reservations,
        Entry::Link(Link::Housekeeping) => Screen::Housekeeping,
        Entry::Link(Link::HousekeepingEntry(_)) => Screen::Housekeeping,
        Entry::Link(Link::HousekeepingTask(_)) => Screen::Housekeeping,
        Entry::Link(Link::Entry(_)) => Screen::Accounts,
        Entry::Link(Link::Account(_)) => Screen::Accounts,
        Entry::Link(Link::Accounts) => Screen::Accounts,
        Entry::Link(Link::Guests) => Screen::Guests,
        Entry::Link(Link::AccountHotelSources(_)) => Screen::Accounts,
        Entry::Link(Link::AccountRecord(..)) => Screen::Accounts,
        Entry::Link(Link::FrontLogin(..)) => Screen::FrontLogin,
        Entry::Link(Link::RoomsRecord(..)) => Screen::Room,
        Entry::Link(Link::ReservationsRecord(..)) => Screen::Reservations,
        Entry::Link(Link::FrontDeskRecord(..)) => Screen::Stay,
        Entry::Link(Link::SnapshotEntry(..)) => Screen::Document,
        Entry::Link(Link::NightAudit(_)) => Screen::NightAudit,
        Entry::Link(Link::NightEntry(..)) => Screen::NightAudit,
        Entry::Link(Link::Import) => Screen::Import,
        Entry::Link(Link::Reports) => Screen::Reports,
        Entry::Link(Link::Minibar) => Screen::Inventory,
        Entry::Link(Link::Settings) => Screen::Settings,
        Entry::Link(Link::SettingsRecord(_)) => Screen::Settings,
        Entry::Link(Link::History) => Screen::History,
        Entry::Link(Link::HistoryReceipt(_)) => Screen::History,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Link(Link::Launch(_)) => Screen::RoleChoice,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    if matches!(entry, Entry::Nav) {
        if let Some(first) =
            base_first_screen(raw_route(&slug).as_deref(), &slug, &front, work.as_ref())
        {
            linked_screen = first;
        }
    }
    let linked_room = match &entry {
        Entry::Link(Link::Room(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_stay = match &entry {
        Entry::Link(Link::Stay(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_hotel = match &entry {
        Entry::Link(Link::Hotel(id)) => Some(id.clone()),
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
    let linked_notifications = match &entry {
        Entry::Link(Link::Notifications(company, location)) => {
            Some((company.clone(), location.clone()))
        }
        _ => None,
    };
    let linked_role = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let linked_login = match &entry {
        Entry::Link(Link::FrontLogin(next, reason)) => Some((next.clone(), reason.clone())),
        _ => None,
    };
    let linked_night_entry = match &entry {
        Entry::Link(Link::NightEntry(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_night_location = match &entry {
        Entry::Link(Link::NightAudit(location)) => Some(location.clone()),
        _ => None,
    };
    let linked_history_receipt = match &entry {
        Entry::Link(Link::HistoryReceipt(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_housekeeping_entry = match &entry {
        Entry::Link(Link::HousekeepingEntry(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_housekeeping_task = match &entry {
        Entry::Link(Link::HousekeepingTask(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_settings_record = match &entry {
        Entry::Link(Link::SettingsRecord(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_entry = match &entry {
        Entry::Link(Link::Entry(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_account = match &entry {
        Entry::Link(Link::Account(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_account_hotel_sources = match &entry {
        Entry::Link(Link::AccountHotelSources(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_account_record = match &entry {
        Entry::Link(Link::AccountRecord(kind, id)) => Some((kind.clone(), id.clone())),
        _ => None,
    };
    let linked_rooms_record = match &entry {
        Entry::Link(Link::RoomsRecord(kind, id)) => Some((kind.clone(), id.clone())),
        _ => None,
    };
    let linked_reservations_record = match &entry {
        Entry::Link(Link::ReservationsRecord(kind, id)) => Some((kind.clone(), id.clone())),
        _ => None,
    };
    let linked_front_desk_record = match &entry {
        Entry::Link(Link::FrontDeskRecord(kind, id)) => Some((kind.clone(), id.clone())),
        _ => None,
    };
    let linked_snapshot_entry = match &entry {
        Entry::Link(Link::SnapshotEntry(id, document)) => Some((id.clone(), document.clone())),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut room_text = use_signal(|| linked_room.clone().unwrap_or_default());
    let mut room_id = use_signal(|| linked_room.clone());
    let mut stay_text = use_signal(|| linked_stay.clone().unwrap_or_default());
    let mut stay_id = use_signal(|| linked_stay.clone());
    let mut hotel_text = use_signal(|| linked_hotel.clone().unwrap_or_default());
    let mut hotel_id = use_signal(|| linked_hotel.clone());
    let mut reservation_text = use_signal(|| linked_reservation.clone().unwrap_or_default());
    let mut reservation_id = use_signal(|| linked_reservation.clone());
    let mut document_text = use_signal(|| linked_document.clone().unwrap_or_default());
    let mut document_id = use_signal(|| linked_document.clone());
    let mut document_section = use_signal(|| linked_document_section);
    let mut refund_text = use_signal(|| linked_refund.clone().unwrap_or_default());
    let mut refund_id = use_signal(|| linked_refund.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let mut seen_tenant = use_signal(|| format!("{tenant}\u{1f}{slug}"));
    let _seen_route = route_tick;
    let tenant_now = format!("{tenant}\u{1f}{slug}");
    let stale_tenant = seen_tenant.read().clone() != tenant_now;
    if stale_tenant {
        seen_tenant.set(tenant_now);
        seen_entry.set(entry.clone());
        screen.set(linked_screen);
        room_text.set(linked_room.clone().unwrap_or_default());
        room_id.set(linked_room.clone());
        stay_text.set(linked_stay.clone().unwrap_or_default());
        stay_id.set(linked_stay.clone());
        hotel_text.set(linked_hotel.clone().unwrap_or_default());
        hotel_id.set(linked_hotel.clone());
        reservation_text.set(linked_reservation.clone().unwrap_or_default());
        reservation_id.set(linked_reservation.clone());
        document_text.set(linked_document.clone().unwrap_or_default());
        document_id.set(linked_document.clone());
        document_section.set(linked_document_section);
        refund_text.set(linked_refund.clone().unwrap_or_default());
        refund_id.set(linked_refund.clone());
    } else if *seen_entry.read() != entry {
        let prev = seen_entry.read().clone();
        seen_entry.set(entry.clone());
        if let Some((target, link)) = follow(&prev, &entry) {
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
                Some(Link::Hotel(id)) => {
                    hotel_text.set(id.clone());
                    hotel_id.set(Some(id));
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
                Some(Link::Rooms) => {}
                Some(Link::Stays) => {}
                Some(Link::Documents) => {}
                Some(Link::Shifts) => {}
                Some(Link::Notifications(..)) => {}
                Some(Link::Today) => {}
                Some(Link::Reservations) => {}
                Some(Link::Housekeeping) => {}
                Some(Link::HousekeepingEntry(_)) => {}
                Some(Link::HousekeepingTask(_)) => {}
                Some(Link::Entry(_)) => {}
                Some(Link::Account(_)) => {}
                Some(Link::Accounts) => {}
                Some(Link::Guests) => {}
                Some(Link::AccountHotelSources(_)) => {}
                Some(Link::AccountRecord(..)) => {}
                Some(Link::FrontLogin(..)) => {}
                Some(Link::RoomsRecord(..)) => {}
                Some(Link::ReservationsRecord(..)) => {}
                Some(Link::FrontDeskRecord(..)) => {}
                Some(Link::SnapshotEntry(..)) => {}
                Some(Link::NightAudit(_)) => {}
                Some(Link::NightEntry(..)) => {}
                Some(Link::Import) => {}
                Some(Link::Reports) => {}
                Some(Link::Minibar) => {}
                Some(Link::Settings) => {}
                Some(Link::SettingsRecord(_)) => {}
                Some(Link::History) => {}
                Some(Link::HistoryReceipt(_)) => {}
                Some(Link::RoleChoice(_)) => {}
                Some(Link::Launch(_)) => {}
                None => {}
            }
            if matches!(entry, Entry::Nav) {
                if let Some(first) =
                    base_first_screen(raw_route(&slug).as_deref(), &slug, &front, work.as_ref())
                {
                    screen.set(first);
                }
            }
        }
    }
    let active = *screen.read();
    let open_room = room_id.read().clone();
    let open_stay = stay_id.read().clone();
    let open_hotel = hotel_id.read().clone();
    let open_reservation = reservation_id.read().clone();
    let open_document = document_id.read().clone();
    let open_document_section = *document_section.read();
    let open_refund = refund_id.read().clone();
    let notifications_company = match &linked_notifications {
        Some((company, _)) => company.clone(),
        None => choices
            .first()
            .map(|choice| choice.slug.clone())
            .unwrap_or_default(),
    };
    let notifications_locations = notification_locations(&linked_notifications, &locations);
    let view = Port(port.clone());
    if front_access_entry(raw_route(&slug).as_deref()) {
        let scoped = authorized_front_companies(&choices, &[scope.context.company().to_owned()]);
        return rsx! {
            div { class: "pms-root",
                { FrontAccessScreen(scoped, remembered_front(), locations.clone(), front_choose(raw_route(&slug).as_deref()), None) }
            }
        };
    }
    match &front {
        FrontAccess::Denied if active != Screen::RoleChoice && active != Screen::FrontLogin => {
            return rsx! {
                div { class: "pms-root",
                    section { class: "pms-card", aria_label: "PMS location unavailable",
                        h2 { class: "pms-h2", "No location available" }
                        p { class: "pms-muted", role: "status", "{FRONT_NO_LOCATION_TEXT}" }
                    }
                }
            };
        }
        FrontAccess::Picker(companies) if active != Screen::RoleChoice && active != Screen::FrontLogin => {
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
        _ => {}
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
            if let Some((kind, id)) = &linked_rooms_record {
                div { key: "pms-rooms-record-{tenant}-{id}",
                    RoomsRecordView { port: view.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                }
            }
            if linked_rooms_record.is_none() {
                { lookup("Room", "Open room", ROOM_MAX, room_text, room_id) }
            }
            if linked_rooms_record.is_none() {
                if let Some(id) = &open_room {
                    div { key: "pms-room-{tenant}-{id}",
                        RoomView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            }
        },
        Screen::Stays => rsx! {
            div { key: "{active.key()}-{tenant}",
                StaysView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Stay => rsx! {
            if let Some((kind, id)) = &linked_front_desk_record {
                div { key: "pms-front-desk-record-{tenant}-{id}",
                    FrontDeskRecordView { port: view.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                }
            }
            if linked_front_desk_record.is_none() {
                { lookup("Stay", "Open stay", STAY_MAX, stay_text, stay_id) }
            }
            if linked_front_desk_record.is_none() {
                if let Some(id) = &open_stay {
                    div { key: "pms-stay-{tenant}-{id}",
                        StayView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            }
        },
        Screen::Hotel => rsx! {
            { lookup("Hotel", "Open hotel", HOTEL_MAX, hotel_text, hotel_id) }
            if let Some(id) = &open_hotel {
                div { key: "pms-hotel-{tenant}-{id}",
                    HotelView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Reservations => rsx! {
            if let Some((kind, id)) = &linked_reservations_record {
                div { key: "pms-reservations-record-{tenant}-{id}",
                    ReservationsRecordView { port: view.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                }
            }
            if linked_reservations_record.is_none() {
                div { key: "{active.key()}-{tenant}",
                    ReservationsView { port: view.clone(), slug: slug.clone() }
                }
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
        Screen::Documents => rsx! {
            div { key: "{active.key()}-{tenant}",
                DocumentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Document => rsx! {
            if let Some((id, document)) = &linked_snapshot_entry {
                div { key: "pms-snapshot-entry-{tenant}-{id}-{document}",
                    SnapshotEntryView { port: view.clone(), slug: slug.clone(), id: id.clone(), document_id: document.clone() }
                }
            }
            if linked_snapshot_entry.is_none() {
                { lookup("Document", "Open document", DOC_MAX, document_text, document_id) }
            }
            if linked_snapshot_entry.is_none() {
                if let Some(id) = &open_document {
                    div { key: "pms-document-{tenant}-{id}",
                        DocumentView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_document_section }
                    }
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
            if let Some(id) = &linked_account {
                div { key: "pms-guest-account-{tenant}-{id}",
                    AccountView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
            if let Some(id) = &linked_account_hotel_sources {
                div { key: "pms-guest-account-hotel-sources-{tenant}-{id}",
                    AccountHotelSourcesView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
            if let Some(id) = &linked_entry {
                div { key: "pms-entry-{tenant}-{id}",
                    EntryView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
            if let Some((kind, id)) = &linked_account_record {
                div { key: "pms-guest-account-record-{tenant}-{kind}-{id}",
                    AccountRecordView { port: view.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                }
            }
            if linked_account.is_none()
                && linked_entry.is_none()
                && linked_account_hotel_sources.is_none()
                && linked_account_record.is_none()
            {
                div { key: "{active.key()}-{tenant}",
                    AccountsView { port: view.clone(), slug: slug.clone() }
                }
            }
        },
        Screen::Guests => rsx! {
            div { key: "{active.key()}-{tenant}",
                GuestsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Housekeeping => rsx! {
            if let Some(id) = &linked_housekeeping_task {
                div { key: "pms-housekeeping-task-{tenant}-{id}",
                    HousekeepingTaskView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
            if let Some(id) = &linked_housekeeping_entry {
                div { key: "pms-housekeeping-entry-{tenant}-{id}",
                    HousekeepingEntryView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
            if linked_housekeeping_entry.is_none() && linked_housekeeping_task.is_none() {
                div { key: "{active.key()}-{tenant}",
                    HousekeepingView { port: view.clone(), slug: slug.clone() }
                }
            }
        },
        Screen::NightAudit => rsx! {
            if night_location_ok(&linked_night_location, &locations) {
                div { key: "{active.key()}-{tenant}",
                    NightAuditView { port: view.clone(), slug: slug.clone(), id: linked_night_entry.clone().unwrap_or_default() }
                }
            }
            if !night_location_ok(&linked_night_location, &locations) {
                div { class: "pms-root",
                    section { class: "pms-card", aria_label: "PMS record link unavailable",
                        h2 { class: "pms-h2", "Record link unavailable" }
                        p { class: "pms-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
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
            if let Some(id) = &linked_settings_record {
                div { key: "pms-settings-record-{tenant}-{id}",
                    SettingsRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
            if linked_settings_record.is_none() {
                div { key: "{active.key()}-{tenant}",
                    SettingsView { port: view.clone(), slug: slug.clone() }
                }
            }
        },
        Screen::Import => rsx! {
            div { key: "{active.key()}-{tenant}",
                ImportView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::History => rsx! {
            if let Some(id) = &linked_history_receipt {
                div { key: "pms-history-receipt-{tenant}-{id}",
                    HistoryReceiptView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
            if linked_history_receipt.is_none() {
                div { key: "{active.key()}-{tenant}",
                    HistoryView { port: view.clone(), slug: slug.clone() }
                }
            }
        },
        Screen::Notifications => rsx! {
            div { key: "{active.key()}-{tenant}",
                NotificationsView {
                    port: view.clone(),
                    holding: slug.clone(),
                    company: notifications_company.clone(),
                    choices: choices.clone(),
                    locations: notifications_locations.clone(),
                }
            }
        },
        Screen::FrontLogin => rsx! {
            div { key: "{active.key()}-{tenant}",
                { FrontAccessLogin(view.0.clone(), "pms".to_owned(), linked_login.as_ref().and_then(|(next, _)| next.clone()), linked_login.as_ref().and_then(|(_, reason)| reason.clone())) }
            }
        },
        Screen::RoleChoice => rsx! {
            match &linked_role {
                Some(role) if role.company == scope.context.company() => rsx! {
                    div { key: "{role_choice_key(&slug, &scope.context, role)}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), slug: slug.clone(), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}-{tenant}",
                        section { class: "pms-card", aria_label: "PMS work role link unavailable",
                            h2 { class: "pms-h2", "Work role link unavailable" }
                            p { class: "pms-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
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
        CONTROL_MAX, DOC_MAX, Entry, FRONT_NO_LOCATION_TEXT, FrontAccess, FrontCompanyChoice, FrontNotifications,
        Gate, HOTEL_MAX, Link, PmsError, REFUND_MAX, RES_MAX, ROOM_MAX, SNAPSHOT_MAX, STAY_MAX, Screen,
        base_first_screen, clean_id, continued_entry, entry_for, document_record_section_ok, first_work_screen,
        follow, front_access_entry, front_base_entry, front_branch_ok, front_choose, front_choices, login_params,
        front_company_href, front_decision, front_locations, front_remembered, gate,
        holding_front_choice, id_ok,
        night_location_ok, notification_locations, port_scope, role_choice_key, tenant_key,
        work_role_error,
        work_role_result,
    };
    use erpx_pms_product_ui::front_notifications_decision;

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 21);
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
        assert_eq!(mount.matches("key: \"{active.key()}-{tenant}\"").count(), 18);
        assert!(source.contains("context.branch().unwrap_or_default()"));
        assert!(source.contains("context.department().unwrap_or_default()"));
        assert!(
            !mount.contains("key: \"{active.key()}\","),
            "unscoped screen key must not return"
        );
        for detail in [
            "pms-room-{tenant}-{id}",
            "pms-stay-{tenant}-{id}",
            "pms-hotel-{tenant}-{id}",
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
    fn workspace_switch_clears_lookup_detail_and_keeps_only_url_linked_record() {
        let acme = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("acme");
        let other =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("other");
        assert_ne!(tenant_key(&acme), tenant_key(&other));
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let mut seen_tenant = use_signal(|| format!(\"{tenant}\\u{1f}{slug}\"));"));
        assert!(mount.contains("let stale_tenant = seen_tenant.read().clone() != tenant_now;"));
        assert!(mount.contains("seen_tenant.set(tenant_now)"));
        assert!(mount.contains("stay_id.set(linked_stay.clone())"));
        assert!(mount.contains("room_id.set(linked_room.clone())"));
        assert!(mount.contains("document_id.set(linked_document.clone())"));
        assert!(mount.contains("refund_id.set(linked_refund.clone())"));
        let reset_at = mount.find("if stale_tenant {").expect("scope reset");
        let follow_at = mount.find("follow(&prev, &entry)").expect("follow");
        let active_at = mount.find("let active = *screen.read();").expect("active");
        assert!(reset_at < follow_at && reset_at < active_at);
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
    fn back_forward_same_route_id_change_syncs_before_render_and_rekeys_reservation_and_room() {
        let res1 = entry_for("acme", Some("/pms/acme/reservation/res-1".to_owned()));
        let res2 = entry_for("acme", Some("/pms/acme/reservation/res-2".to_owned()));
        let room1 = entry_for("acme", Some("/pms/acme/room/101".to_owned()));
        let room2 = entry_for("acme", Some("/pms/acme/room/102".to_owned()));
        assert_eq!(
            follow(&res1, &res2),
            Some((Screen::Reservation, Some(Link::Reservation("res-2".to_owned()))))
        );
        assert_eq!(
            follow(&res2, &res1),
            Some((Screen::Reservation, Some(Link::Reservation("res-1".to_owned()))))
        );
        assert_eq!(
            follow(&room1, &room2),
            Some((Screen::Room, Some(Link::Room("102".to_owned()))))
        );
        assert_eq!(follow(&res2, &res2), None);
        let foreign = entry_for("acme", Some("/pms/other/reservation/res-2".to_owned()));
        assert_eq!(follow(&res2, &foreign), None);
        let source = include_str!("pms.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let sync_at = mount
            .find("seen_entry.set(entry.clone())")
            .expect("in-render route sync");
        let active_at = mount.find("let active = *screen.read();").expect("active screen");
        assert!(gate_at < sync_at && sync_at < active_at);
        assert!(!mount.contains("use_effect"));
        for key in ["pms-room-{tenant}-{id}", "pms-reservation-{tenant}-{id}"] {
            let key_at = mount.find(key).expect("id-scoped detail key");
            assert!(active_at < key_at, "{key} must rekey detail after the sync");
        }
    }

    #[test]
    fn legacy_holdings_document_links_open_the_document_screen() {
        for (raw, section) in [
            ("/holdings/acme/pms/documents/doc-1", ""),
            ("/holdings/acme/pms/documents/doc-1?property=prop-1", ""),
            ("/holdings/acme/pms/documents/doc-1/overview", "overview"),
            (
                "/holdings/acme/pms/documents/doc-1/overview?property=prop-1",
                "overview",
            ),
            ("/holdings/%61cme/pms/documents/doc-1", ""),
            ("/holdings/acme/pms/documents/doc%2D1/overview", "overview"),
            ("/holdings/acme/pms/documents/doc-1/%6fverview", "overview"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Document("doc-1".to_owned(), section)),
                "{raw}"
            );
        }
        for raw in ["/pms/acme/documents/doc-1"] {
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
            Entry::Link(Link::Documents)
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
            Some((
                Screen::Document,
                Some(Link::Document("doc-2".to_owned(), ""))
            ))
        );
        assert_eq!(follow(&detail, &detail), None);
        let index = entry_for("acme", Some("/holdings/acme/pms/documents".to_owned()));
        assert_eq!(
            follow(&other, &index),
            Some((Screen::Documents, Some(Link::Documents)))
        );
        let root = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        let foreign = entry_for("beacon", Some("/holdings/acme/pms/documents/doc-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&detail, &foreign), None);
    }

    #[test]
    fn canonical_holdings_minibar_link_opens_the_inventory_screen() {
        for raw in [
            "/holdings/acme/pms/minibar",
            "/holdings/acme/pms/minibar?property=prop-1",
            "/holdings/%61cme/pms/minibar",
            "/holdings/acme/pms/%6dinibar",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Minibar),
                "{raw}"
            );
        }
        let nav = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        let minibar = entry_for("acme", Some("/holdings/acme/pms/minibar".to_owned()));
        assert_eq!(
            follow(&nav, &minibar),
            Some((Screen::Inventory, Some(Link::Minibar)))
        );
        assert_eq!(follow(&minibar, &minibar), None);
        assert_eq!(
            follow(&minibar, &entry_for("acme", Some("/holdings/acme/pms/minibar".to_owned()))),
            None
        );
    }

    #[test]
    fn canonical_holdings_minibar_link_fails_closed_outside_the_workspace() {
        for raw in [
            "/holdings/other/pms/minibar",
            "/holdings//pms/minibar",
            "/holdings/acme/pms/minibar/",
            "/holdings/acme/pms/minibar/bogus",
            "/holdings/acme/pms/minibar/overview",
            "/holdings/acme%2fother/pms/minibar",
            "/holdings/acme%zz/pms/minibar",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let minibar = entry_for("acme", Some("/holdings/acme/pms/minibar".to_owned()));
        let foreign = entry_for("beacon", Some("/holdings/acme/pms/minibar".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&minibar, &foreign), None);
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/minibarx".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/rooms/101".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/minibar".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pms/minibar/extra".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/holdings/acme/@record/pms/minibar/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/%6dinibar/records/pms_hotel_record/hotel-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
    }

    #[test]
    fn canonical_holdings_minibar_record_links_resolve_like_front_records() {
        for (raw, expected) in [
            (
                "/holdings/acme/pms/minibar/records/pms_record/stay-1/overview",
                Entry::Link(Link::Stay("stay-1".to_owned())),
            ),
            (
                "/holdings/acme/pms/minibar/records/pms_hotel_record/hotel-1/overview",
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
            ),
            (
                "/holdings/acme/pms/%6dinibar/records/pms_hotel_record/hotel-1/overview",
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
            ),
            (
                "/holdings/acme/pms/minibar/records/pms_entry/entry-1/overview",
                Entry::Nav,
            ),
            (
                "/holdings/acme/pms/minibar/records/pms_hotel_sources/src-1/overview",
                Entry::Nav,
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), expected, "{raw}");
        }
        for raw in [
            "/holdings/acme/pms/minibar/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/minibar/records/pms_record/stay-1",
            "/holdings/acme/pms/minibar/records/pms_record/stay-1/overview/extra",
            "/holdings/acme/pms/minibar/records/pms_bogus/stay-1/overview",
            "/holdings/acme/pms/minibar/records/pms_record/../overview",
            "/holdings/acme/pms/minibar/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/acme/pms/%6dinibar/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/other/pms/%6dinibar/records/pms_hotel_record/hotel-1/overview",
            "/holdings/other/pms/minibar/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/minibar/records",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let nav = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        let stay = entry_for(
            "acme",
            Some("/holdings/acme/pms/minibar/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        let minibar = entry_for("acme", Some("/holdings/acme/pms/minibar".to_owned()));
        let hotel = entry_for(
            "acme",
            Some("/holdings/acme/pms/minibar/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&minibar, &hotel),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
    }

    #[test]
    fn canonical_holdings_dashboard_entry_links_validate_before_nav() {
        for raw in [
            "/holdings/acme/pms/dashboard/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/dashboard/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/%64ashboard/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/dashboard/records/pms_entry/entry%2D1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        for raw in [
            "/holdings/acme/pms/dashboard/records/pms_entry/entry-1/bogus",
            "/holdings/acme/pms/dashboard/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/pms/dashboard/bogus",
            "/holdings/acme/pms/dashboard/records/pms_entry/../overview",
            "/holdings/acme/pms/dashboard/records/pms_entry/has space/overview",
            "/holdings/acme/pms/dashboard/records/pms_entry/%2e%2e/overview",
            "/holdings/other/pms/dashboard/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/dashboard/records/pms_entry/entry-1/bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/dashboard/records/pms_entry/entry-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/dashboard".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/dashboard/records/pms_entry/entry-1".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/holdings/acme/pms/dashboard/records/pms_record/stay-1/overview",
            "/holdings/acme/@record/pms/dashboard/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/%64ashboard/records/pms_record/stay-1/overview",
            "/holdings/%61cme/pms/dashboard/records/pms_record/stay%2D1/overview",
            "/holdings/acme/pms/dashboard/records/pms_record/stay-1/%6fverview",
            "/holdings/acme/pms/dashboard/records/pms_record/stay-1/overview?tab=folio",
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
                Some("/holdings/beacon/pms/dashboard/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/dashboard/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let stay = entry_for(
            "acme",
            Some("/holdings/acme/pms/dashboard/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        for raw in [
            "/holdings/acme/pms/dashboard/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/dashboard/records/pms_record/stay-1/history",
            "/holdings/acme/pms/dashboard/records/pms_record/stay-1/Overview",
            "/holdings/acme/pms/dashboard/records/pms_record/stay-1/overview ",
            "/holdings/acme/pms/dashboard/records/pms_record/stay-1/%62ogus",
            "/holdings/acme/pms/dashboard/records/pms_record/stay-1/overview/extra",
            "/holdings/acme/pms/dashboard/records/pms_record/../overview",
            "/holdings/acme/pms/dashboard/records/pms_record/a..b/overview",
            "/holdings/acme/pms/dashboard/records/pms_record/has space/overview",
            "/holdings/acme/pms/dashboard/records/pms_record/%2e%2e/overview",
            "/holdings/acme/pms/dashboard/records/pms_record/stay%zz/overview",
            "/holdings/other/pms/dashboard/records/pms_record/stay-1/overview",
            "/holdings/other/@record/pms/dashboard/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/acme/pms/dashboard/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/dashboard/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/dashboard/records/pms_record/stay-1".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn canonical_holdings_guests_sources_links_validate_before_nav() {
        for raw in [
            "/holdings/acme/pms/guests/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/@record/pms/guests/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/%67uests/records/pms_hotel_sources/src-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/overview".to_owned())),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        for raw in [
            "/holdings/acme/pms/guests/records/pms_hotel_sources/src-1/bogus",
            "/holdings/acme/pms/guests/records/pms_hotel_sources/src-1/overview/extra",
            "/holdings/acme/pms/guests/bogus",
            "/holdings/acme/pms/guests/records/pms_hotel_sources/../overview",
            "/holdings/acme/pms/guests/records/pms_hotel_sources/has space/overview",
            "/holdings/acme/pms/guests/records/pms_hotel_sources/%2e%2e/overview",
            "/holdings/other/pms/guests/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/@record/pms/guests/records/pms_hotel_sources/src-1/bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/guests/records/pms_hotel_sources/src-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guests".to_owned())),
            Entry::Link(Link::Guests)
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/holdings/acme/pms/guests".to_owned()))
            ),
            Some((Screen::Guests, Some(Link::Guests)))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/guests".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guests/records/pms_hotel_sources/src-1".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn canonical_holdings_minibar_record_links_decode_ids_like_sibling_records() {
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/minibar/records/pms_record/stay%2D1/overview".to_owned())),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/minibar/records/pms_record/stay-1/%6Fverview".to_owned())),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/minibar/records/pms_hotel_record/hotel%2D1/overview".to_owned())),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/minibar/records/pms_record/%2e%2e/overview".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn canonical_document_and_refund_paths_resolve_to_legacy_screens_not_record_drawer() {
        for (raw, section) in [
            ("/holdings/acme/pms/documents/doc-1", ""),
            ("/holdings/acme/pms/documents/doc-1/overview", "overview"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Document("doc-1".to_owned(), section)),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pms/documents/doc-1".to_owned())
            ),
            Entry::Link(Link::Document("doc-1".to_owned(), ""))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pms/documents/doc-1/overview".to_owned())
            ),
            Entry::Link(Link::Document("doc-1".to_owned(), "overview"))
        );
        for raw in [
            "/holdings/acme/pms/records/pms_booking_refund/rf-1",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Refund("rf-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf-1",
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Refund("rf-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/pms/documents/doc-1/bogus",
            "/holdings/acme/@record/pms/documents/doc-1/bogus",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/bogus",
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf-1/bogus",
            "/holdings/other/pms/documents/doc-1",
            "/holdings/other/pms/records/pms_booking_refund/rf-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let nav = entry_for("acme", None);
        let canonical = entry_for("acme", Some("/holdings/acme/pms/documents/doc-1".to_owned()));
        assert_eq!(
            follow(&nav, &canonical),
            Some((
                Screen::Document,
                Some(Link::Document("doc-1".to_owned(), ""))
            ))
        );
        let document = entry_for(
            "acme",
            Some("/holdings/acme/@record/pms/documents/doc-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&canonical, &document),
            Some((
                Screen::Document,
                Some(Link::Document("doc-1".to_owned(), "overview"))
            ))
        );
        let refund = entry_for(
            "acme",
            Some("/holdings/acme/@record/pms/records/pms_booking_refund/rf-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&document, &refund),
            Some((Screen::Refund, Some(Link::Refund("rf-1".to_owned()))))
        );
        assert_eq!(
            follow(
                &refund,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/pms/records/pms_booking_refund/rf-1/overview".to_owned())
                )
            ),
            None
        );
        assert_eq!(follow(&refund, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn record_slot_document_links_open_typed_document_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/@record/pms/documents/doc-1",
            "/holdings/acme/@record/pms/documents/doc-1?property=prop-1",
            "/holdings/%61cme/@record/pms/documents/doc-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Document("doc-1".to_owned(), "")),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pms/documents/doc-1/overview".to_owned())
            ),
            Entry::Link(Link::Document("doc-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pms/documents/doc%2D1/%6fverview".to_owned())
            ),
            Entry::Link(Link::Document("doc-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/@record/pms/documents/doc-9/overview".to_owned())
            ),
            Entry::Link(Link::Document("doc-9".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/documents".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/holdings/other/@record/pms/documents/doc-1",
            "/holdings/other/@record/pms/documents/doc-1/overview",
            "/holdings/acme/@record/pms/documents/doc-1/bogus",
            "/holdings/acme/@record/pms/documents/doc-1/history",
            "/holdings/acme/@record/pms/documents/doc-1/Overview",
            "/holdings/acme/@record/pms/documents/doc-1/overview ",
            "/holdings/acme/@record/pms/documents/doc-1/",
            "/holdings/acme/@record/pms/documents/doc-1/overview/extra",
            "/holdings/acme/@record/pms/documents/..",
            "/holdings/acme/@record/pms/documents/a..b/overview",
            "/holdings/acme/@record/pms/documents/%2e%2e/overview",
            "/holdings/acme/@record/pms/documents/has space/overview",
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
                    "/holdings/acme/@record/pms/documents/{}/overview",
                    "x".repeat(200)
                ))
            ),
            Entry::Link(Link::Document("x".repeat(200), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/@record/pms/documents/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pms/documents/doc-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//@record/pms/documents/doc-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/acme/@record/pms/documents/doc-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/@record/pms/documents/doc-1/overview".to_owned()),
        );
        let other = entry_for(
            "acme",
            Some("/holdings/acme/@record/pms/documents/doc-2/overview".to_owned()),
        );
        assert_eq!(
            follow(&detail, &other),
            Some((
                Screen::Document,
                Some(Link::Document("doc-2".to_owned(), "overview"))
            ))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        let foreign = entry_for(
            "beacon",
            Some("/holdings/acme/@record/pms/documents/doc-1/overview".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&detail, &foreign), None);
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_document(path, slug)"));
        assert!(source.contains("Some(&\"@record\") if parts.get(4) == Some(&\"pms\") => 4"));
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
                Entry::Link(Link::Documents)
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
        assert!(source.contains("!document_record_section_ok(&decoded)"));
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
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Refund("rf-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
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
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/records/pms_booking_refund/rf-1/overview".to_owned())
            ),
            Entry::Link(Link::Refund("rf-1".to_owned()))
        );
        for raw in [
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf-1/overview",
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf-1",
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
        for raw in [
            "/holdings/acme/pms/records/pms_booking_refund/rf%2D1/overview",
            "/holdings/acme/pms/records/pms_booking_refund/rf-1/%6Fverview",
            "/holdings/%61cme/pms/records/pms_booking_refund/rf-1/overview",
            "/holdings/acme/pms/records/pms_booking_refund/rf%2D1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Link(Link::Refund("rf-1".to_owned())), "{raw}");
        }
        for raw in [
            "/holdings/%61cme/@record/pms/records/pms_booking_refund/rf%2D1/%6Fverview",
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf%2D1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Refund("rf-1".to_owned())),
                "{raw}"
            );
        }
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/@record/pms/records/pms_booking_refund/rf-1/overview".to_owned()),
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
            "/holdings/%6Fther/pms/records/pms_booking_refund/rf-1/overview",
            "/holdings/%zz/pms/records/pms_booking_refund/rf-1/overview",
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf-1/%62ogus",
            "/holdings/acme/@record/pms/records/pms_booking_refund/rf-1/%zz",
            "/holdings/acme/pms/records/pms_booking_refund/rf%2F1/overview",
            "/holdings/acme/pms/records/pms_booking_refund/rf%zz/overview",
            "/holdings/acme/pms/records/pms_booking_refund/rf%2/overview",
            "/holdings/acme/pms/records/pms_booking_refund/has%20space/overview",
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
            Entry::Link(Link::Refund("rf-1".to_owned()))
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
        let start = source.find("fn entry_for_holding_refund").expect("refund entry");
        let end = source.find("fn entry_for_holding_snapshot_entry").expect("snapshot entry");
        let refund_entry = &source[start..end];
        assert!(refund_entry.contains("pct(parts[2])"));
        assert!(refund_entry.contains("pct(parts[base + 3])"));
        assert!(refund_entry.contains("pct(parts[base + 4])"));
        assert!(refund_entry.contains("!id_ok(&id, REFUND_MAX)"));
        assert!(refund_entry.contains("document_record_section_ok(&section)"));
    }

    #[test]
    fn holding_counter_refund_canonical_link_opens_refund_after_scope_decoding_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/records/pms_counter_refund/rf-1",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/overview",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/overview?tab=folio",
            "/holdings/acme/pms/records/pms_counter_refund/rf%2D1/overview",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/%6Fverview",
            "/holdings/%61cme/pms/records/pms_counter_refund/rf-1/overview",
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
                Some("/holdings/beacon/pms/records/pms_counter_refund/rf-9/overview".to_owned())
            ),
            Entry::Link(Link::Refund("rf-9".to_owned()))
        );
        for raw in [
            "/holdings/acme/@record/pms/records/pms_counter_refund/rf-1/overview",
            "/holdings/acme/@record/pms/records/pms_counter_refund/rf-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Refund("rf-1".to_owned())),
                "{raw}"
            );
        }
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview".to_owned()),
        );
        let canonical = entry_for(
            "acme",
            Some("/holdings/acme/pms/records/pms_counter_refund/rf-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&detail, &canonical),
            Some((Screen::Refund, Some(Link::Refund("rf-1".to_owned()))))
        );
        for raw in [
            "/holdings/other/@record/pms/records/pms_control_sources/prop-1/overview",
            "/holdings/other/pms/records/pms_counter_refund/rf-1/overview",
            "/holdings/%6Fther/pms/records/pms_counter_refund/rf-1/overview",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/bogus",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/history",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/Overview",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/overview ",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/%62ogus",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/overview/",
            "/holdings/acme/pms/records/pms_counter_refund/rf-1/overview/extra",
            "/holdings/acme/pms/records/pms_counter_refund/has space/overview",
            "/holdings/acme/pms/records/pms_counter_refund/../overview",
            "/holdings/acme/pms/records/pms_counter_refund/a..b/overview",
            "/holdings/acme/pms/records/pms_counter_refund/%2e%2e/overview",
            "/holdings/acme/pms/records/pms_counter_refund/rf%2F1/overview",
            "/holdings/acme/pms/records/pms_counter_refund/rf%zz/overview",
            "/holdings/acme/pms/records/pms_counter_refund/rf%2/overview",
            "/holdings/acme/pms/records/pms_counter_refund//overview",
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
                    "/holdings/acme/pms/records/pms_counter_refund/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/records/pms_counter_refund/rf-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/acme/pms/records/pms_counter_refund/rf-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/acme/pms/records/pms_control_sources/prop-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        let nav = entry_for("acme", None);
        let record = entry_for(
            "acme",
            Some("/holdings/acme/@record/pms/records/pms_counter_refund/rf-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &record),
            Some((Screen::Refund, Some(Link::Refund("rf-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_counter_refund(path, slug)"));
        assert!(source.contains("Entry::Link(Link::Refund(id))"));
        assert!(source.contains("fn entry_for_holding_counter_refund(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("pct(parts[2])"));
        assert!(source.contains("!id_ok(&id, REFUND_MAX)"));
        assert!(source.contains("document_record_section_ok(&section)"));
        assert!(source.contains("entry_for_holding_control_sources(path, slug)"));
        assert!(source.contains("\"pms_control_sources\""));
    }

    #[test]
    fn holding_snapshot_entry_canonical_link_opens_typed_entry_after_scope_decoding_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry%2D1/overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/%6Fverview",
            "/holdings/%61cme/pms/records/pms_snapshot_entry/entry-1/overview",
            "/holdings/acme/@record/pms/records/pms_snapshot_entry/entry-1/overview",
            "/holdings/acme/@record/pms/records/pms_snapshot_entry/entry-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::SnapshotEntry("entry-1".to_owned(), String::new())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/records/pms_snapshot_entry/entry-1/overview?documentId=doc-1".to_owned())
            ),
            Entry::Link(Link::SnapshotEntry("entry-1".to_owned(), "doc-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/records/pms_snapshot_entry/entry-1/overview?documentId=doc-1&documentId=doc-2".to_owned())
            ),
            Entry::Link(Link::SnapshotEntry("entry-1".to_owned(), "doc-2".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/records/pms_snapshot_entry/entry-1/overview?documentId=has%20space".to_owned())
            ),
            Entry::Link(Link::SnapshotEntry("entry-1".to_owned(), String::new()))
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/records/pms_snapshot_entry/entry-9/overview".to_owned())
            ),
            Entry::Link(Link::SnapshotEntry("entry-9".to_owned(), String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/records/pms_snapshot_entry/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::SnapshotEntry("x".repeat(128), String::new()))
        );
        assert!(id_ok("entry-1", SNAPSHOT_MAX));
        assert!(id_ok(&"x".repeat(128), SNAPSHOT_MAX));
        assert!(!id_ok(&"x".repeat(129), SNAPSHOT_MAX));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview".to_owned()),
        );
        let canonical = entry_for(
            "acme",
            Some("/holdings/acme/pms/records/pms_snapshot_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&detail, &canonical),
            Some((
                Screen::Document,
                Some(Link::SnapshotEntry("entry-1".to_owned(), String::new()))
            ))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/records/pms_snapshot_entry/entry-1/overview",
            "/holdings/other/pms/records/pms_snapshot_entry/entry-1",
            "/holdings/other/@record/pms/records/pms_snapshot_entry/entry-1/overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/bogus",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/history",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/Overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/overview ",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/%62ogus",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/overview/",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry-1/overview/extra",
            "/holdings/acme/pms/records/pms_snapshot_entry/has space/overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/../overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/a..b/overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/%2e%2e/overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry%2F1/overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry%zz/overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/entry%2/overview",
            "/holdings/acme/pms/records/pms_snapshot_entry//overview",
            "/holdings/acme/pms/records/pms_snapshot_entry/",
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
                    "/holdings/acme/pms/records/pms_snapshot_entry/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/records/pms_snapshot_entry/entry-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/records/pms_snapshot_entry/entry-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/records/other_kind/entry-1/overview".to_owned())),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_snapshot_entry(path, slug, query)"));
        assert!(source.contains("fn entry_for_holding_snapshot_entry(path: &str, slug: &str, query: Option<&str>) -> Option<Entry>"));
        assert!(source.contains("pct(parts[2])"));
        assert!(source.contains("!id_ok(&id, SNAPSHOT_MAX)"));
        assert!(source.contains("document_record_section_ok(&section)"));
        assert!(source.contains("SnapshotEntryRecordSection(port.0, slug, id, document_id, \"overview\".to_owned())"));
        assert!(source.contains("Link::SnapshotEntry(..) => Screen::Document"));
    }

    #[test]
    fn holding_control_sources_canonical_link_opens_nav_after_scope_decoding_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/records/pms_control_sources/prop-1",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/overview",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/overview?tab=folio",
            "/holdings/acme/pms/records/pms_control_sources/prop%2D1/overview",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/%6Fverview",
            "/holdings/%61cme/pms/records/pms_control_sources/prop-1/overview",
            "/holdings/acme/@record/pms/records/pms_control_sources/prop-1/overview",
            "/holdings/acme/@record/pms/records/pms_control_sources/prop-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/records/pms_control_sources/prop-9/overview".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/records/pms_control_sources/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Nav
        );
        assert!(id_ok("prop-1", CONTROL_MAX));
        assert!(id_ok(&"x".repeat(128), CONTROL_MAX));
        assert!(!id_ok(&"x".repeat(129), CONTROL_MAX));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview".to_owned()),
        );
        let canonical = entry_for(
            "acme",
            Some("/holdings/acme/pms/records/pms_control_sources/prop-1/overview".to_owned()),
        );
        assert_eq!(follow(&detail, &canonical), Some((Screen::Home, None)));
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/records/pms_control_sources/prop-1/overview",
            "/holdings/other/pms/records/pms_control_sources/prop-1",
            "/holdings/other/@record/pms/records/pms_control_sources/prop-1/overview",
            "/holdings/other/@record/pms/records/pms_control_sources/prop-1",
            "/holdings/%6Fther/pms/records/pms_control_sources/prop-1/overview",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/bogus",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/history",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/Overview",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/overview ",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/%62ogus",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/overview/",
            "/holdings/acme/pms/records/pms_control_sources/prop-1/overview/extra",
            "/holdings/acme/pms/records/pms_control_sources/has space/overview",
            "/holdings/acme/pms/records/pms_control_sources/../overview",
            "/holdings/acme/pms/records/pms_control_sources/a..b/overview",
            "/holdings/acme/pms/records/pms_control_sources/%2e%2e/overview",
            "/holdings/acme/pms/records/pms_control_sources/prop%2F1/overview",
            "/holdings/acme/pms/records/pms_control_sources/prop%zz/overview",
            "/holdings/acme/pms/records/pms_control_sources/prop%2/overview",
            "/holdings/acme/pms/records/pms_control_sources//overview",
            "/holdings/acme/pms/records/pms_control_sources/",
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
                    "/holdings/acme/pms/records/pms_control_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/records/pms_control_sources/prop-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/records/pms_control_sources/prop-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/records/pms_control_sources/prop-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/records/other_kind/prop-1/overview".to_owned())),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_control_sources(path, slug)"));
        assert!(source.contains("fn entry_for_holding_control_sources(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("pct(parts[2])"));
        assert!(source.contains("pct(parts[base + 3])"));
        assert!(source.contains("pct(parts[base + 4])"));
        assert!(source.contains("!id_ok(&id, CONTROL_MAX)"));
        assert!(source.contains("document_record_section_ok(&section)"));
    }

    #[test]
    fn holding_front_desk_link_opens_stays_after_scope_checks() {
        for raw in [
            "/holdings/acme/pms/front-desk",
            "/holdings/acme/pms/front-desk?tab=arrivals",
            "/holdings/%61cme/pms/front-desk",
            "/holdings/acme/pms/%66ront-desk",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Stays),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/front-desk".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/front-deskx".to_owned())),
            Entry::Nav
        );
        let nav = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        let stays = entry_for("acme", Some("/holdings/acme/pms/front-desk".to_owned()));
        assert_eq!(
            follow(&nav, &stays),
            Some((Screen::Stays, Some(Link::Stays)))
        );
        assert_eq!(follow(&stays, &stays), None);
        for raw in [
            "/holdings/other/pms/front-desk",
            "/holdings/other/@record/pms/front-desk",
            "/holdings//pms/front-desk",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/front-desk".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pms/front-desk".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_front_desk(path, slug)"));
        assert!(source.contains("fn entry_for_holding_front_desk(path: &str, slug: &str) -> Option<Entry>"));
    }

    #[test]
    fn holding_front_desk_record_link_opens_typed_stay_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview",
            "/holdings/acme/@record/pms/front-desk/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                )),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/front-desk/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-9".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview?tab=folio".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/front-desk/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "x".repeat(128)
            ))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((
                Screen::Stay,
                Some(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                ))
            ))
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
            Entry::Link(Link::FrontDeskRecord(
                "pms_entry".to_owned(),
                "stay-1".to_owned()
            ))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_record(path, slug)"));
        assert!(source.contains("!document_record_section_ok(section)"));
        assert!(source.contains("StayRecord(port.0, slug, id)"));
    }

    #[test]
    fn holding_front_desk_pms_record_links_decode_before_section_checks() {
        for raw in [
            "/holdings/%61cme/pms/front-desk/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/%66ront-desk/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/front-desk/records/pms_record/%73tay-1/overview",
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/%6fverview",
            "/holdings/acme/@record/pms/front-desk/records/pms_record/%73tay-1/%6fverview",
            "/holdings/%61cme/pms/approvals/records/pms_record/%73tay-1/%6fverview",
        ] {
            let expected = if raw.contains("approvals") {
                Entry::Link(Link::Stay("stay-1".to_owned()))
            } else {
                Entry::Link(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned(),
                ))
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), expected, "{raw}");
        }
        for raw in [
            "/holdings/acme/pms/front-desk/records/pms_record/stay%zz/overview",
            "/holdings/acme/pms/front-desk/records/pms_record/stay-1/%62ogus",
            "/holdings/acme%2fother/pms/front-desk/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/front-desk/records/pms_record/%2e%2e/overview",
            "/holdings/acme/pms/approvals/records/pms_record/stay-1/%64etails",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_front_desk_entry_record_opens_typed_section_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/front-desk/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/front-desk/records/pms_entry/entry-1/overview",
            "/holdings/%61cme/pms/front-desk/records/pms_entry/entry%2D1/overview",
            "/holdings/acme/pms/front-desk/records/pms_entry/entry-1/%6fverview",
            "/holdings/acme/pms/front-desk/records/pms_entry/entry-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::FrontDeskRecord(
                    "pms_entry".to_owned(),
                    "entry-1".to_owned()
                )),
                "{raw}"
            );
        }
        let entry = entry_for(
            "acme",
            Some("/holdings/acme/pms/front-desk/records/pms_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&entry_for("acme", None), &entry),
            Some((
                Screen::Stay,
                Some(Link::FrontDeskRecord(
                    "pms_entry".to_owned(),
                    "entry-1".to_owned()
                ))
            ))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/front-desk/records/pms_hotel_sources/src-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/front-desk/records/pms_bogus/entry-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/other/pms/front-desk/records/pms_bogus/entry-1/overview".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/other/pms/front-desk/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/front-desk/records/pms_entry/entry-1/bogus",
            "/holdings/acme/pms/front-desk/records/pms_entry/entry-1/history",
            "/holdings/acme/pms/front-desk/records/pms_entry/entry-1/Overview",
            "/holdings/acme/pms/front-desk/records/pms_entry/entry-1",
            "/holdings/acme/pms/front-desk/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/pms/front-desk/records/pms_entry/has space/overview",
            "/holdings/acme/pms/front-desk/records/pms_entry/../overview",
            "/holdings/acme/pms/front-desk/records/pms_entry/%2e%2e/overview",
            "/holdings/acme/pms/front-desk/records/pms_entry/entry%zz/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/front-desk/records/pms_entry/entry-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pms/front-desk/records/pms_entry/entry-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/front-desk/records/pms_entry/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_front_desk_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_front_desk_record(path, slug)"));
        assert!(source.contains("FrontDeskRecordSection(port.0, slug, id, kind, \"overview\".to_owned())"));
        assert!(source.contains("Link::FrontDeskRecord(..) => Screen::Stay"));
        assert!(source.contains("Entry::Link(Link::FrontDeskRecord(..)) => Screen::Stay"));
    }

    #[test]
    fn holding_reports_record_link_opens_typed_stay_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/reports/records/pms_record/stay-1/overview",
            "/holdings/acme/@record/pms/reports/records/pms_record/stay-1/overview",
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
                Some("/holdings/beacon/pms/reports/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/reports/records/pms_record/stay-1/overview?tab=folio".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/reports/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/reports/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/reports/records/pms_record/stay-1/overview",
            "/holdings/other/@record/pms/reports/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/history",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/Overview",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/overview ",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/overview/extra",
            "/holdings/acme/@record/pms/reports/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/reports/records/pms_record/has space/overview",
            "/holdings/acme/pms/reports/records/pms_record/../overview",
            "/holdings/acme/pms/reports/records/pms_record/a..b/overview",
            "/holdings/acme/pms/reports/records/pms_record/%2e%2e/overview",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/overview/",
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
                    "/holdings/acme/pms/reports/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/reports/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/reports/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reports/records/pms_record/stay-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reports/records/pms_entry/stay-1/overview".to_owned())),
            Entry::Link(Link::Entry("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/reports/records/pms_entry/entry-1/overview".to_owned())),
            Entry::Link(Link::Entry("entry-1".to_owned()))
        );
        assert_eq!(
            follow(
                &detail,
                &entry_for("acme", Some("/holdings/acme/pms/reports/records/pms_entry/entry-1/overview".to_owned()))
            ),
            Some((Screen::Accounts, Some(Link::Entry("entry-1".to_owned()))))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/other/pms/reports/records/pms_hotel_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reports/records/pms_hotel_record/stay-1".to_owned())),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_record(path, slug)"));
        assert!(source.contains("\"front-desk\" | \"reports\""));
        assert!(source.contains("StayRecord(port.0, slug, id)"));
    }

    #[test]
    fn holding_reports_hotel_sources_link_opens_reports_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/@record/pms/reports/records/pms_hotel_sources/src-1/overview",
            "/holdings/%61cme/pms/reports/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/%72eports/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/%73rc-1/overview",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/%6fverview",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Reports),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/reports/records/pms_hotel_sources/src-9/overview".to_owned())
            ),
            Entry::Link(Link::Reports)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/reports/records/pms_hotel_sources/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Reports)
        );
        let nav = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Reports, Some(Link::Reports)))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/reports/records/pms_hotel_sources/src-1/overview",
            "/holdings/other/@record/pms/reports/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/bogus",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/details",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/Overview",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/overview ",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/overview/extra",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/has space/overview",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/../overview",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/a..b/overview",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/%2e%2e/overview",
            "/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/overview/",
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
                    "/holdings/acme/pms/reports/records/pms_hotel_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/reports/records/pms_hotel_sources/src-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/reports/records/pms_hotel_sources/src-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reports/records/pms_hotel_sources/src-1".to_owned())),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("Link::Reports => Screen::Reports"));
        assert!(source.contains("\"pms_record\" | \"pms_entry\" | \"pms_hotel_sources\""));
    }

    #[test]
    fn canonical_holdings_reports_link_opens_the_reports_screen() {
        for raw in [
            "/holdings/acme/pms/reports",
            "/holdings/acme/pms/reports?property=prop-1",
            "/holdings/%61cme/pms/reports",
            "/holdings/acme/pms/%72eports",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Reports),
                "{raw}"
            );
        }
        let nav = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        let reports = entry_for("acme", Some("/holdings/acme/pms/reports".to_owned()));
        assert_eq!(
            follow(&nav, &reports),
            Some((Screen::Reports, Some(Link::Reports)))
        );
        assert_eq!(follow(&reports, &reports), None);
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_reports(path, slug)"));
        assert!(source.contains("fn entry_for_holding_reports(path: &str, slug: &str) -> Option<Entry>"));
    }

    #[test]
    fn canonical_holdings_reports_link_fails_closed_outside_the_workspace() {
        for raw in [
            "/holdings/other/pms/reports",
            "/holdings//pms/reports",
            "/holdings/acme/pms/reports/",
            "/holdings/acme/pms/reports/bogus",
            "/holdings/acme/pms/reports/overview",
            "/holdings/acme%2fother/pms/reports",
            "/holdings/acme%zz/pms/reports",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let reports = entry_for("acme", Some("/holdings/acme/pms/reports".to_owned()));
        let foreign = entry_for("beacon", Some("/holdings/acme/pms/reports".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&reports, &foreign), None);
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reportsx".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/reports".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn canonical_holdings_reports_record_links_decode_before_section_checks() {
        for raw in [
            "/holdings/%61cme/pms/reports/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/%72eports/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/reports/records/pms_record/%73tay-1/overview",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/%6fverview",
            "/holdings/acme/@record/pms/reports/records/pms_record/%73tay-1/%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Stay("stay-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/pms/reports/records/pms_record/stay%zz/overview",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/%62ogus",
            "/holdings/acme/pms/reports/records/pms_record/stay-1/%6fverview%20",
            "/holdings/acme%2fother/pms/reports/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/reports/records/pms_record/%2e%2e/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let reports = entry_for("acme", Some("/holdings/acme/pms/reports".to_owned()));
        let stay = entry_for(
            "acme",
            Some("/holdings/acme/pms/reports/records/pms_record/%73tay-1/%6fverview".to_owned()),
        );
        assert_eq!(
            follow(&reports, &stay),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
    }

    #[test]
    fn holding_settings_record_link_opens_typed_stay_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/settings/records/pms_record/stay-1/overview",
            "/holdings/acme/@record/pms/settings/records/pms_record/stay-1/overview",
            "/holdings/%61cme/pms/settings/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/settings/records/pms_record/%73tay-1/overview",
            "/holdings/acme/pms/settings/records/pms_record/stay-1/%6fverview",
            "/holdings/acme/@record/pms/settings/records/pms_record/%73tay-1/%6fverview",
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
                Some("/holdings/beacon/pms/settings/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/settings/records/pms_record/stay-1/overview?tab=folio".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/settings/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/settings/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/settings/records/pms_record/stay-1/overview",
            "/holdings/other/@record/pms/settings/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/settings/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/settings/records/pms_record/stay-1/history",
            "/holdings/acme/pms/settings/records/pms_record/stay-1/Overview",
            "/holdings/acme/pms/settings/records/pms_record/stay-1/overview ",
            "/holdings/acme/pms/settings/records/pms_record/stay-1/",
            "/holdings/acme/pms/settings/records/pms_record/stay-1/overview/extra",
            "/holdings/acme/@record/pms/settings/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/settings/records/pms_record/has space/overview",
            "/holdings/acme/pms/settings/records/pms_record/../overview",
            "/holdings/acme/pms/settings/records/pms_record/a..b/overview",
            "/holdings/acme/pms/settings/records/pms_record/%2e%2e/overview",
            "/holdings/acme/pms/settings/records/pms_record/stay-1/overview/",
            "/holdings/acme/pms/settings/records/pms_record/stay%zz/overview",
            "/holdings/acme/pms/settings/records/pms_record/stay-1/%62ogus",
            "/holdings/acme/pms/settings/bogus",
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
                    "/holdings/acme/pms/settings/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/settings/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/settings/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/settings/records/pms_record/stay-1".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/holdings/acme/pms/settings/records/pms_entry/stay-1/overview",
            "/holdings/acme/@record/pms/settings/records/pms_entry/stay-1/overview",
            "/holdings/acme/pms/settings/records/pms_entry/stay-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Settings),
                "{raw}"
            );
        }
        assert_eq!(
            follow(&nav, &entry_for("acme", Some("/holdings/acme/pms/settings/records/pms_entry/stay-1/overview".to_owned()))),
            Some((Screen::Settings, Some(Link::Settings)))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/settings/records/pms_entry/stay-1/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/settings/records/pms_entry/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/settings/records/pms_hotel_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn holding_settings_hotel_sources_record_link_opens_typed_settings_after_scope_and_section_checks(
    ) {
        for raw in [
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/@record/pms/settings/records/pms_hotel_sources/src-1/overview",
            "/holdings/%61cme/pms/settings/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/%73rc-1/overview",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/%6fverview",
            "/holdings/acme/@record/pms/settings/records/pms_hotel_sources/%73rc-1/%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::SettingsRecord("src-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/settings/records/pms_hotel_sources/src-9/overview".to_owned())
            ),
            Entry::Link(Link::SettingsRecord("src-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/overview?tab=setup".to_owned())
            ),
            Entry::Link(Link::SettingsRecord("src-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/settings/records/pms_hotel_sources/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::SettingsRecord("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Settings, Some(Link::SettingsRecord("src-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/settings/records/pms_hotel_sources/src-1/overview",
            "/holdings/other/@record/pms/settings/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/bogus",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/history",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/Overview",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/overview ",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/overview/extra",
            "/holdings/acme/@record/pms/settings/records/pms_hotel_sources/src-1/bogus",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/has space/overview",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/../overview",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/a..b/overview",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/%2e%2e/overview",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/overview/",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src%zz/overview",
            "/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/%62ogus",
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
                    "/holdings/acme/pms/settings/records/pms_hotel_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/settings/records/pms_hotel_sources/src-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/settings/records/pms_hotel_sources/src-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/settings/records/pms_hotel_sources/src-1".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn holding_setup_and_settings_list_link_opens_settings_after_scope_checks() {
        for raw in [
            "/holdings/acme/pms/setup",
            "/holdings/acme/pms/setup?tab=property",
            "/holdings/acme/pms/settings",
            "/holdings/acme/pms/settings?tab=setup",
            "/pms/acme/settings",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Settings),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/holdings/acme/pms/setup".to_owned()))
            ),
            Some((Screen::Settings, Some(Link::Settings)))
        );
        for raw in [
            "/holdings/acme/pms/setup/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/setup/records/pms_entry/entry-1/overview?tab=property",
            "/holdings/%61cme/pms/setup/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/setup/records/pms_entry/%65ntry-1/overview",
            "/holdings/acme/pms/setup/records/pms_entry/entry-1/%6fverview",
            "/holdings/acme/pms/setup/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/setup/records/pms_record/stay-1/overview?tab=property",
            "/holdings/%61cme/pms/setup/records/pms_record/%73tay-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Settings),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/pms/setup/records/pms_entry/entry-1/overview".to_owned())
                )
            ),
            Some((Screen::Settings, Some(Link::Settings)))
        );
        for raw in [
            "/holdings/acme/pms/setup/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/setup/records/pms_hotel_record/hotel-1/overview?tab=property",
            "/holdings/%61cme/pms/setup/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/setup/records/pms_hotel_record/%68otel-1/overview",
            "/holdings/acme/pms/setup/records/pms_hotel_record/hotel-1/%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/pms/setup/records/pms_hotel_record/hotel-1/overview".to_owned())
                )
            ),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        for raw in [
            "/holdings/acme/pms/setup/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/acme/pms/setup/records/pms_hotel_record/hotel-1/Overview",
            "/holdings/acme/pms/setup/records/pms_hotel_record/hotel-1",
            "/holdings/acme/pms/setup/records/pms_hotel_record/hotel-1/overview/extra",
            "/holdings/acme/pms/setup/records/pms_hotel_record/has space/overview",
            "/holdings/acme/pms/setup/records/pms_hotel_record/../overview",
            "/holdings/other/pms/setup/records/pms_hotel_record/hotel-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/acme/pms/setup/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/setup/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/other/pms/setup",
            "/holdings/acme/pms/setup/bogus",
            "/holdings/acme/pms/setup/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/setup/records/pms_entry/entry-1/bogus",
            "/holdings/acme/pms/setup/records/pms_entry/entry-1/details",
            "/holdings/acme/pms/setup/records/pms_entry/entry-1",
            "/holdings/acme/pms/setup/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/pms/setup/records/pms_entry/has space/overview",
            "/holdings/acme/pms/setup/records/pms_entry/../overview",
            "/holdings/other/pms/setup/records/pms_entry/entry-1/overview",
            "/holdings/other/pms/settings",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/setup".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/acme/pms/setup/records/pms_entry/entry-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/setup/records/pms_entry/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pms/setup".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_setup(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_setup(path, slug)"));
    }

    #[test]
    fn holding_hospitality_index_and_setup_alias_open_pms_home_and_settings_after_scope_checks() {
        for raw in [
            "/holdings/acme/hospitality",
            "/holdings/acme/hospitality?tab=setup",
            "/holdings/%61cme/hospitality",
            "/holdings/acme/%68ospitality",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            follow(
                &Entry::Link(Link::Settings),
                &entry_for("acme", Some("/holdings/acme/hospitality".to_owned()))
            ),
            Some((Screen::Home, None))
        );
        for raw in [
            "/holdings/acme/hospitality/setup",
            "/holdings/acme/hospitality/setup?tab=property",
            "/holdings/%61cme/hospitality/setup",
            "/holdings/acme/hospitality/%73etup",
            "/holdings/acme/hospitality/setup/records/pms_entry/entry-1/overview",
            "/holdings/acme/hospitality/setup/records/pms_entry/entry-1/overview?tab=property",
            "/holdings/acme/hospitality/setup/records/pms_record/stay-1/overview",
            "/holdings/%61cme/hospitality/setup/records/pms_record/%73tay-1/overview",
            "/holdings/acme/hospitality/setup/records/pms_entry/entry-1/%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Settings),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/holdings/acme/hospitality/setup".to_owned()))
            ),
            Some((Screen::Settings, Some(Link::Settings)))
        );
        for raw in [
            "/holdings/acme/hospitality/setup/records/pms_hotel_record/hotel-1/overview",
            "/holdings/%61cme/hospitality/setup/records/pms_hotel_record/%68otel-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/hospitality/setup/records/pms_hotel_record/hotel-1/overview".to_owned())
                )
            ),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        for raw in [
            "/holdings/other/hospitality",
            "/holdings/acme/hospitality/",
            "/holdings/acme/hospitality/bogus",
            "/holdings/acme/hospitality/setup/",
            "/holdings/acme/hospitality/setup/bogus",
            "/holdings/acme/hospitality/setup/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/hospitality/setup/records/pms_entry/entry-1/bogus",
            "/holdings/acme/hospitality/setup/records/pms_entry/entry-1",
            "/holdings/acme/hospitality/setup/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/hospitality/setup/records/pms_entry/has space/overview",
            "/holdings/acme/hospitality/setup/records/pms_entry/../overview",
            "/holdings/acme/hospitality/setup/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/other/hospitality/setup/records/pms_entry/entry-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/hospitality".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/hospitality/setup".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//hospitality".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//hospitality/setup".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/hospitality/setup/records/pms_entry/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_hospitality(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_hospitality(path, slug)"));
    }

    #[test]
    fn holding_import_entry_link_opens_import_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/import/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/import/records/pms_entry/entry-1/overview",
            "/holdings/%61cme/pms/import/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/import/records/pms_entry/%65ntry-1/overview",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/%6fverview",
            "/holdings/acme/@record/pms/import/records/pms_entry/%65ntry-1/%6fverview",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Import),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/import/records/pms_entry/entry-9/overview".to_owned())
            ),
            Entry::Link(Link::Import)
        );
        for raw in [
            "/holdings/acme/pms/import",
            "/holdings/acme/pms/import?property=hotel-1",
            "/holdings/%61cme/pms/import",
            "/holdings/acme/pms/%69mport",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Import),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/import".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/other/pms/import".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/import".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/import/records/pms_entry/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Import)
        );
        let reports = entry_for("acme", Some("/holdings/acme/pms/reports".to_owned()));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/import/records/pms_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&reports, &detail),
            Some((Screen::Import, Some(Link::Import)))
        );
        assert_eq!(follow(&reports, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/import/records/pms_entry/entry-1/overview",
            "/holdings/other/@record/pms/import/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/bogus",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/history",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/Overview",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/overview ",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/@record/pms/import/records/pms_entry/entry-1/bogus",
            "/holdings/acme/pms/import/records/pms_entry/has space/overview",
            "/holdings/acme/pms/import/records/pms_entry/../overview",
            "/holdings/acme/pms/import/records/pms_entry/a..b/overview",
            "/holdings/acme/pms/import/records/pms_entry/%2e%2e/overview",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/overview/",
            "/holdings/acme/pms/import/records/pms_entry/entry%zz/overview",
            "/holdings/acme/pms/import/records/pms_entry/entry-1/%62ogus",
            "/holdings/acme/pms/import/bogus",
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
                    "/holdings/acme/pms/import/records/pms_entry/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/import/records/pms_entry/entry-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/import/records/pms_entry/entry-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/import/records/pms_entry/entry-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/import/records/pms_record/stay-1/overview".to_owned())),
            Entry::Link(Link::Import)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/import/records/pms_hotel_record/stay-1/overview".to_owned())),
            Entry::Link(Link::Import)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/import/records/pms_hotel_record/stay-1/overview".to_owned())),
            Entry::Link(Link::Import)
        );
        assert_eq!(
            follow(&Entry::Nav, &entry_for("acme", Some("/holdings/acme/pms/import/records/pms_hotel_record/stay-1/overview".to_owned()))),
            Some((Screen::Import, Some(Link::Import)))
        );
        for raw in [
            "/holdings/other/pms/import/records/pms_hotel_record/stay-1/overview",
            "/holdings/acme/pms/import/records/pms_hotel_record/stay-1/bogus",
            "/holdings/acme/pms/import/records/pms_hotel_record/stay-1/overview/extra",
            "/holdings/acme/pms/import/records/pms_hotel_record/has space/overview",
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
                    "/holdings/acme/pms/import/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn canonical_holdings_cashier_link_opens_the_cashier_screen() {
        for raw in [
            "/holdings/acme/pms/cashier",
            "/holdings/acme/pms/cashier?tab=shifts",
            "/holdings/%61cme/pms/cashier",
            "/holdings/acme/pms/%63ashier",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Shifts),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/cashier".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/cashierx".to_owned())),
            Entry::Nav
        );
        let nav = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        let cashier = entry_for("acme", Some("/holdings/acme/pms/cashier".to_owned()));
        assert_eq!(
            follow(&nav, &cashier),
            Some((Screen::Cashier, Some(Link::Shifts)))
        );
        assert_eq!(follow(&cashier, &cashier), None);
        for raw in ["/holdings/other/pms/cashier", "/holdings//pms/cashier"] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/cashier".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_cashier(path, slug)"));
        assert!(source.contains("fn entry_for_holding_cashier(path: &str, slug: &str) -> Option<Entry>"));
    }

    #[test]
    fn holding_cashier_record_link_opens_typed_records_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/cashier/records/pms_record/stay-1/overview",
            "/holdings/acme/@record/pms/cashier/records/pms_record/stay-1/overview",
            "/holdings/%61cme/pms/cashier/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/%63ashier/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/cashier/records/pms_record/%73tay-1/overview",
            "/holdings/acme/pms/cashier/records/pms_record/stay-1/%6fverview",
            "/holdings/acme/pms/cashier/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Stay("stay-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/pms/cashier/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/cashier/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/cashier/records/pms_entry/entry-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Entry("entry-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/cashier/records/pms_entry/entry-9/overview".to_owned())
            ),
            Entry::Link(Link::Entry("entry-9".to_owned()))
        );
        let nav = entry_for("acme", None);
        let stay = entry_for(
            "acme",
            Some("/holdings/acme/pms/cashier/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        let entry = entry_for(
            "acme",
            Some("/holdings/acme/pms/cashier/records/pms_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &entry),
            Some((Screen::Accounts, Some(Link::Entry("entry-1".to_owned()))))
        );
        for raw in [
            "/holdings/acme/pms/cashier/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/cashier/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/cashier/records/pms_hotel_record/hotel-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(follow(&stay, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/cashier/records/pms_record/stay-1/overview",
            "/holdings/other/@record/pms/cashier/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/cashier/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/cashier/records/pms_entry/entry-1/details",
            "/holdings/acme/pms/cashier/records/pms_entry/entry-1/Overview",
            "/holdings/acme/pms/cashier/records/pms_entry/entry-1/overview ",
            "/holdings/acme/pms/cashier/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/pms/cashier/records/pms_entry/entry-1/overview/",
            "/holdings/acme/pms/cashier/bogus",
            "/holdings/acme/pms/cashier/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/acme/pms/cashier/records/pms_record/has space/overview",
            "/holdings/acme/pms/cashier/records/pms_record/%2e%2e/overview",
            "/holdings/acme/pms/cashier/records/pms_record/a..b/overview",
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
                    "/holdings/acme/pms/cashier/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/cashier/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/cashier/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/cashier/records/pms_record/stay-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/cashier/records/pms_entry/entry-1".to_owned())),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("StayRecord(port.0, slug, id)"));
        assert!(source.contains("EntryRecord(port.0, slug, id)"));
    }

    #[test]
    fn holding_night_audit_entry_link_opens_the_night_audit_screen() {
        for raw in [
            "/holdings/acme/pms/night-audit/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/night-audit/records/pms_entry/entry-1/overview",
            "/holdings/%61cme/pms/night-audit/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/night-audit/records/pms_entry/%65ntry-1/overview",
            "/holdings/acme/pms/night-audit/records/pms_entry/entry-1/%6fverview",
            "/holdings/acme/pms/night-audit/records/pms_entry/entry-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::NightEntry("entry-1".to_owned())),
                "{raw}"
            );
        }
        let nav = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/night-audit/records/pms_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::NightAudit, Some(Link::NightEntry("entry-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &detail), None);
        for raw in [
            "/holdings/other/pms/night-audit/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/night-audit/records/pms_entry/entry-1/bogus",
            "/holdings/acme/pms/night-audit/records/pms_entry/entry-1/history",
            "/holdings/acme/pms/night-audit/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/pms/night-audit/records/pms_entry/has space/overview",
            "/holdings/acme/pms/night-audit/records/pms_entry/%2e%2e/overview",
            "/holdings/acme/pms/night-audit/bogus",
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
                    "/holdings/acme/pms/night-audit/records/pms_entry/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/night-audit/records/pms_entry/entry-1".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/holdings/acme/pms/night-audit/records/pms_record/stay-1/overview",
            "/holdings/acme/@record/pms/night-audit/records/pms_record/stay-1/overview",
            "/holdings/%61cme/pms/night-audit/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/night-audit/records/pms_record/%73tay-1/overview",
            "/holdings/acme/pms/night-audit/records/pms_record/stay-1/%6fverview",
            "/holdings/acme/pms/night-audit/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Stay("stay-1".to_owned())),
                "{raw}"
            );
        }
        let record = entry_for(
            "acme",
            Some("/holdings/acme/pms/night-audit/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &record),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        for raw in [
            "/holdings/other/pms/night-audit/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/night-audit/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/night-audit/records/pms_record/stay-1/history",
            "/holdings/acme/pms/night-audit/records/pms_record/stay-1/Overview",
            "/holdings/acme/pms/night-audit/records/pms_record/stay-1/overview/extra",
            "/holdings/acme/pms/night-audit/records/pms_record/has space/overview",
            "/holdings/acme/pms/night-audit/records/pms_record/%2e%2e/overview",
            "/holdings/acme/pms/night-audit/records/pms_record/a..b/overview",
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
                    "/holdings/acme/pms/night-audit/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/night-audit/records/pms_record/stay-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/night-audit/records/pms_entry/%65ntry-9/overview".to_owned())),
            Entry::Link(Link::NightEntry("entry-9".to_owned()))
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_night_audit(path, slug)"));
        assert!(source.contains("fn entry_for_holding_night_audit(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("Link::NightEntry(..) => Screen::NightAudit"));
        assert!(source.contains("EntryRecord(port.0, slug, id)"));
        assert!(source.contains("id: linked_night_entry.clone().unwrap_or_default()"));
    }

    #[test]
    fn holding_import_record_link_opens_import_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/import/records/pms_record/stay-1/overview",
            "/holdings/acme/@record/pms/import/records/pms_record/stay-1/overview",
            "/holdings/%61cme/pms/import/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/import/records/pms_record/%73tay-1/overview",
            "/holdings/acme/pms/import/records/pms_record/stay-1/%6fverview",
            "/holdings/acme/pms/import/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Import),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/import/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Import)
        );
        let nav = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/import/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Import, Some(Link::Import)))
        );
        assert_eq!(follow(&detail, &detail), None);
        for raw in [
            "/holdings/other/pms/import/records/pms_record/stay-1/overview",
            "/holdings/other/@record/pms/import/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/import/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/import/records/pms_record/stay-1/details",
            "/holdings/acme/pms/import/records/pms_record/stay-1/Overview",
            "/holdings/acme/pms/import/records/pms_record/stay-1/overview ",
            "/holdings/acme/pms/import/records/pms_record/stay-1/overview/extra",
            "/holdings/acme/pms/import/records/pms_record/has space/overview",
            "/holdings/acme/pms/import/records/pms_record/../overview",
            "/holdings/acme/pms/import/records/pms_record/a..b/overview",
            "/holdings/acme/pms/import/records/pms_record/%2e%2e/overview",
            "/holdings/acme/pms/import/records/pms_record/stay-1/overview/",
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
                    "/holdings/acme/pms/import/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/import/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/import/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/import/records/pms_record/stay-1".to_owned())),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("\"pms_entry\" | \"pms_record\" | \"pms_hotel_sources\""));
    }

    #[test]
    fn holding_import_hotel_sources_link_opens_the_import_screen() {
        for raw in [
            "/holdings/acme/pms/import/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/@record/pms/import/records/pms_hotel_sources/src-1/overview",
            "/holdings/%61cme/pms/import/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/import/records/pms_hotel_sources/%73rc-1/overview",
            "/holdings/acme/pms/import/records/pms_hotel_sources/src-1/%6fverview",
            "/holdings/acme/pms/import/records/pms_hotel_sources/src-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Import),
                "{raw}"
            );
        }
        let nav = entry_for("acme", Some("/holdings/acme/pms".to_owned()));
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/import/records/pms_hotel_sources/src-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Import, Some(Link::Import)))
        );
        assert_eq!(follow(&detail, &detail), None);
        for raw in [
            "/holdings/other/pms/import/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/import/records/pms_hotel_sources/src-1/bogus",
            "/holdings/acme/pms/import/records/pms_hotel_sources/src-1/history",
            "/holdings/acme/pms/import/records/pms_hotel_sources/has space/overview",
            "/holdings/acme/pms/import/records/pms_hotel_sources/%2e%2e/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/import/records/pms_entry/entry-1/overview".to_owned())),
            Entry::Link(Link::Import)
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("Link::Import => Screen::Import"));
        assert!(source.contains("Entry::Link(Link::Import) => Screen::Import"));
    }

    #[test]
    fn front_department_link_opens_nav_after_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/departments/operations",
            "/front/acme/co-acme/pms/departments/operations?tab=today",
            "/front/%61cme/co-acme/pms/departments/operations",
            "/front/acme/%63o-acme/pms/departments/operations",
            "/front/acme/co-acme/pms/departments/oper%61tions",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/departments/front-desk".to_owned())
            ),
            Entry::Nav
        );
        let today = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/departments/operations/today".to_owned()),
        );
        assert_eq!(today, Entry::Link(Link::Today));
        let department = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/departments/operations".to_owned()),
        );
        assert_eq!(follow(&today, &department), Some((Screen::Home, None)));
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/guest-accounts".to_owned())
            ),
            Entry::Link(Link::Accounts)
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/front/acme/co-acme/pms/departments/operations/guest-accounts".to_owned())
                )
            ),
            Some((Screen::Accounts, Some(Link::Accounts)))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/guest-accounts/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/guest-accounts/records/pms_hotel_sources/src-1/overview".to_owned())
            ),
            Entry::Link(Link::AccountHotelSources("src-1".to_owned()))
        );
        for raw in [
            "/front/other/co-acme/pms/departments/operations/guest-accounts",
            "/front/acme/co-acme/pos/departments/operations/guest-accounts",
            "/front/acme/co-acme/pms/departments/has space/guest-accounts",
            "/front/acme/co-acme/pms/departments/operations/guest-accounts/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/departments/operations/guest-accounts/records/bogus/stay-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_department_guest_accounts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_department_guest_accounts(path, slug)"));
        for raw in [
            "/front/other/co-acme/pms/departments/operations",
            "/front//co-acme/pms/departments/operations",
            "/front/acme/co-acme/pos/departments/operations",
            "/front/acme/co-acme/PMS/departments/operations",
            "/front/acme/co-acme/%70ms/departments/operations",
            "/front/acme//pms/departments/operations",
            "/front/acme/co acme/pms/departments/operations",
            "/front/acme/co%2Facme/pms/departments/operations",
            "/front/acme/a..b/pms/departments/operations",
            "/front/acme/co%zz/pms/departments/operations",
            "/front/acme/co-acme/pms/departments/has space",
            "/front/acme/co-acme/pms/departments/..",
            "/front/acme/co-acme/pms/departments/a..b",
            "/front/acme/co-acme/pms/departments/%2e%2e",
            "/front/acme/co-acme/pms/departments/",
            "/front/acme/co-acme/pms/departments/operations/",
            "/front/acme/co-acme/pms/departments/operations/bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/departments/operations".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/departments/operations".to_owned())),
            Entry::Unavailable
        );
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
        for kind in ["pms_entry", "pms_hotel_sources"] {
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
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/hotel-1/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/hotel-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/rooms/records/pms_hotel_record/hotel-9/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Hotel("x".repeat(128)))
        );
        let hotel = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &hotel),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        assert_eq!(follow(&hotel, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&hotel, &Entry::Unavailable), None);
        for raw in [
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/hotel-1/bogus",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/hotel-1/Overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/hotel-1/overview ",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/hotel-1",
            "/front/acme/co-acme/pos/branches/main/rooms/records/pms_hotel_record/hotel-1/overview",
            "/front/other/co-acme/pms/branches/main/rooms/records/pms_hotel_record/hotel-1/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/../overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/%2e%2e/overview",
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
                    "/front/acme/co-acme/pms/branches/main/rooms/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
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
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_rooms(path: &str, slug: &str) -> Entry"));
        assert!(source.contains("entry_for_front_rooms(path, slug)"));
        assert!(source.contains("StayRecord(port.0, slug, id)"));
        assert!(source.contains("HotelSetupRecordSection(port.0, slug, id, \"overview\".to_owned())"));
        assert!(source.contains("pms-hotel-{tenant}-{id}"));
    }

    #[test]
    fn front_holding_cashier_record_link_opens_typed_stay_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/overview?tab=folio",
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
                Some("/front/beacon/co-beacon/pms/holding/cashier/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/holding/cashier/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for kind in ["pms_entry", "pms_hotel_sources"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/holding/cashier/records/{kind}/stay-1/overview"
                    ))
                ),
                Entry::Link(Link::Shifts),
                "{kind}"
            );
        }
        assert_eq!(
            follow(&nav, &entry_for("acme", Some("/front/acme/co-acme/pms/holding/cashier/records/pms_entry/stay-1/overview".to_owned()))),
            Some((Screen::Cashier, Some(Link::Shifts)))
        );
        for raw in [
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/hotel-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/hotel-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/holding/cashier/records/pms_hotel_record/hotel-9/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Hotel("x".repeat(128)))
        );
        let hotel = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &hotel),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        assert_eq!(follow(&hotel, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&hotel, &Entry::Unavailable), None);
        for raw in [
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/hotel-1/bogus",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/hotel-1/Overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/hotel-1/overview ",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/hotel-1",
            "/front/acme/co-acme/pos/holding/cashier/records/pms_hotel_record/hotel-1/overview",
            "/front/other/co-acme/pms/holding/cashier/records/pms_hotel_record/hotel-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/has space/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/../overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/a..b/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/%2e%2e/overview",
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
                    "/front/acme/co-acme/pms/holding/cashier/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/front/other/co-acme/pms/holding/cashier/records/pms_record/stay-1/overview",
            "/front//co-acme/pms/holding/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/holding/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/holding/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/%70ms/holding/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/overview ",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/holding/cashier/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_document/stay-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/PmsRecord/stay-1/overview",
            "/front/acme//pms/holding/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/holding/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co%2Facme/pms/holding/cashier/records/pms_record/stay-1/overview",
            "/front/acme/a..b/pms/holding/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record//overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/../overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pos/holding/cashier/records/pos_sale/r-1/overview",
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
                    "/front/acme/co-acme/pms/holding/cashier/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/holding/cashier/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/holding/cashier/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/cashier".to_owned())
            ),
            Entry::Link(Link::Shifts)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/rooms/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/cashier/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_cashier(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_cashier(path, slug)"));
        assert!(source.contains("StayRecord(port.0, slug, id)"));
    }

    #[test]
    fn front_branch_cashier_link_opens_typed_stay_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/cashier/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Stay("stay-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/cashier".to_owned())
            ),
            Entry::Link(Link::Shifts)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/cashier/records/pms_hotel_record/hotel-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        for kind in ["pms_entry", "pms_hotel_sources"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/branches/main/cashier/records/{kind}/stay-1/overview"
                    ))
                ),
                Entry::Nav,
                "{kind}"
            );
        }
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/cashier/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        for raw in [
            "/front/acme/co-acme/pos/branches/main/cashier",
            "/front/acme/co-acme/pos/branches/main/cashier/records",
            "/front/acme/co-acme/pos/branches/main/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/cashier/records",
            "/front/acme/co-acme/pms/branches/main/cashier/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/cashier/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/cashier/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/cashier/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/branches/main/cashier/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/branches//cashier/records/pms_record/stay-1/overview",
            "/front/other/co-acme/pms/branches/main/cashier/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_cashier(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_cashier(path, slug)"));
        assert!(source.contains("StayRecord(port.0, slug, id)"));
    }

    #[test]
    fn holding_housekeeping_link_opens_typed_housekeeping_after_scope_checks() {
        for raw in [
            "/holdings/acme/pms/housekeeping",
            "/holdings/%61cme/pms/housekeeping",
            "/holdings/acme/pms/housekeeping?tab=board",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Housekeeping),
                "{raw}"
            );
        }
        let nav = entry_for("acme", None);
        let link = entry_for("acme", Some("/holdings/acme/pms/housekeeping".to_owned()));
        assert_eq!(
            follow(&nav, &link),
            Some((Screen::Housekeeping, Some(Link::Housekeeping)))
        );
        assert_eq!(follow(&link, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pms/housekeeping".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/housekeepingx".to_owned())
            ),
            Entry::Nav
        );
        for (slug, raw) in [
            ("beacon", "/holdings/acme/pms/housekeeping"),
            ("acme", "/holdings/other/pms/housekeeping"),
            ("", "/holdings//pms/housekeeping"),
        ] {
            assert_eq!(
                entry_for(slug, Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_housekeeping(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_housekeeping(path, slug)"));
    }

    #[test]
    fn holding_rooms_link_opens_typed_rooms_after_scope_checks() {
        for raw in [
            "/holdings/acme/pms/rooms",
            "/holdings/%61cme/pms/rooms",
            "/holdings/acme/pms/rooms?tab=board",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Rooms),
                "{raw}"
            );
        }
        let nav = entry_for("acme", None);
        let link = entry_for("acme", Some("/holdings/acme/pms/rooms".to_owned()));
        assert_eq!(
            follow(&nav, &link),
            Some((Screen::Rooms, Some(Link::Rooms)))
        );
        assert_eq!(follow(&link, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pms/rooms".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/roomsx".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/rooms/records/pms_record/room-1/overview".to_owned())
            ),
            Entry::Link(Link::RoomsRecord(
                "pms_record".to_owned(),
                "room-1".to_owned()
            ))
        );
        for (slug, raw) in [
            ("beacon", "/holdings/acme/pms/rooms"),
            ("acme", "/holdings/other/pms/rooms"),
            ("", "/holdings//pms/rooms"),
        ] {
            assert_eq!(
                entry_for(slug, Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_rooms(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_rooms(path, slug)"));
        assert!(source.contains("Link::Rooms => Screen::Rooms"));
        assert!(source.contains("Entry::Link(Link::Rooms) => Screen::Rooms"));
        assert!(source.contains("Some(Link::Rooms) => {}"));
        assert!(source.contains("RoomsView { port: view.clone(), slug: slug.clone() }"));
        assert!(source.contains("RoomList(port.0, slug)"));
    }

    #[test]
    fn holdings_housekeeping_entry_and_department_rooms_records_open_typed_sections() {
        for raw in [
            "/holdings/acme/pms/housekeeping/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/housekeeping/records/pms_entry/entry-1/overview?tab=board",
            "/holdings/%61cme/pms/housekeeping/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/housekeeping/records/pms_entry/entry-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::HousekeepingEntry("entry-1".to_owned())),
                "{raw}"
            );
        }
        let nav = entry_for("acme", None);
        let entry_link = entry_for(
            "acme",
            Some("/holdings/acme/pms/housekeeping/records/pms_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &entry_link),
            Some((
                Screen::Housekeeping,
                Some(Link::HousekeepingEntry("entry-1".to_owned()))
            ))
        );
        for raw in [
            "/holdings/acme/pms/housekeeping/records/pms_record/task-1/overview",
            "/holdings/acme/pms/housekeeping/records/pms_record/task-1/overview?tab=board",
            "/holdings/%61cme/pms/housekeeping/records/pms_record/task-1/overview",
            "/holdings/acme/@record/pms/housekeeping/records/pms_record/task-1/overview",
            "/holdings/acme/pms/housekeeping/records/pms_record/%74ask-1/overview",
            "/holdings/acme/pms/housekeeping/records/pms_record/task-1/%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::HousekeepingTask("task-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/pms/housekeeping/records/pms_record/task-1/overview".to_owned())
                )
            ),
            Some((
                Screen::Housekeeping,
                Some(Link::HousekeepingTask("task-1".to_owned()))
            ))
        );
        for raw in [
            "/holdings/acme/pms/housekeeping/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/housekeeping/records/pms_hotel_record/hotel-1/overview",
            "/holdings/%61cme/pms/housekeeping/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/housekeeping/records/pms_hotel_record/hotel%2D1/overview",
            "/holdings/acme/pms/housekeeping/records/pms_hotel_record/hotel-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some(
                        "/holdings/acme/pms/housekeeping/records/pms_hotel_record/hotel-1/overview"
                            .to_owned()
                    )
                )
            ),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/housekeeping/records/pms_hotel_record/hotel-1".to_owned())
            ),
            Entry::Nav
        );
        for (slug, raw) in [
            ("beacon", "/holdings/acme/pms/housekeeping/records/pms_entry/entry-1/overview"),
            ("acme", "/holdings/other/pms/housekeeping/records/pms_entry/entry-1/overview"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_entry/entry-1/details"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_entry/entry-1/Overview"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_record/task-1/details"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_record/task-1/Overview"),
            ("beacon", "/holdings/acme/pms/housekeeping/records/pms_record/task-1/overview"),
            ("acme", "/holdings/other/pms/housekeeping/records/pms_record/task-1/overview"),
            ("beacon", "/holdings/acme/pms/housekeeping/records/pms_hotel_record/hotel-1/overview"),
            ("acme", "/holdings/other/pms/housekeeping/records/pms_hotel_record/hotel-1/overview"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_hotel_record/hotel-1/bogus"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_hotel_record/hotel-1/%62ogus"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_hotel_record/hotel%2F1/overview"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_hotel_record/%2e%2e/overview"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_entry/entry-1"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_entry/entry-1/overview/extra"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_entry/has space/overview"),
            ("acme", "/holdings/acme/pms/housekeeping/records/pms_entry/../overview"),
        ] {
            assert_eq!(
                entry_for(slug, Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/housekeeping/records/pms_entry/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/housekeeping/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        for (kind, id) in [
            ("pms_record", "stay-1"),
            ("pms_entry", "entry-1"),
            ("pms_hotel_sources", "entry-1"),
            ("pms_hotel_record", "hotel-1"),
        ] {
            for raw in [
                format!("/front/acme/co-acme/pms/departments/operations/rooms/records/{kind}/{id}/overview"),
                format!("/front/acme/co-acme/pms/branches/main/departments/operations/rooms/records/{kind}/{id}/overview"),
            ] {
                assert_eq!(
                    entry_for("acme", Some(raw.clone())),
                    Entry::Link(Link::RoomsRecord(kind.to_owned(), id.to_owned())),
                    "{raw}"
                );
            }
        }
        let rooms_record = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/departments/operations/rooms/records/pms_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &rooms_record),
            Some((
                Screen::Room,
                Some(Link::RoomsRecord(
                    "pms_entry".to_owned(),
                    "entry-1".to_owned()
                ))
            ))
        );
        for raw in [
            "/front/acme/co-acme/pms/departments/operations/rooms/records/pms_entry/entry-1/details",
            "/front/acme/co-acme/pms/departments/operations/rooms/records/bogus/entry-1/overview",
            "/front/acme/co-acme/pos/departments/operations/rooms/records/pms_entry/entry-1/overview",
            "/front/other/co-acme/pms/departments/operations/rooms/records/pms_entry/entry-1/overview",
            "/front/acme/co-acme/pms/departments/operations/rooms/records/pms_entry/has space/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_housekeeping_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_housekeeping_record(path, slug)"));
        assert!(source.contains("HousekeepingRecordSection(port.0, slug, id, \"pms_entry\".to_owned(), \"overview\".to_owned())"));
        assert!(source.contains("HousekeepingRecordSection(port.0, slug, id, \"pms_record\".to_owned(), \"overview\".to_owned())"));
        assert!(source.contains("RoomsRecordSection(port.0, slug, id, kind, \"overview\".to_owned())"));
        assert!(source.contains("fn entry_for_front_holding_kitchen(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_holding_kitchen(path, slug)"));
        assert!(source.contains("fn entry_for_front_branch_department_kitchen(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_department_kitchen(path, slug)"));
    }

    #[test]
    fn holdings_rooms_pms_record_link_opens_typed_room_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/rooms/records/pms_record/stay-1/overview",
            "/holdings/acme/@record/pms/rooms/records/pms_record/stay-1/overview",
            "/holdings/%61cme/pms/rooms/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/rooms/records/pms_record/%73tay-1/overview",
            "/holdings/acme/pms/rooms/records/pms_record/stay-1/%6fverview",
            "/holdings/acme/pms/rooms/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::RoomsRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                )),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/rooms/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::RoomsRecord(
                "pms_record".to_owned(),
                "stay-9".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/rooms/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::RoomsRecord(
                "pms_record".to_owned(),
                "x".repeat(128)
            ))
        );
        let nav = entry_for("acme", None);
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/pms/rooms/records/pms_record/stay-1/overview".to_owned())
                )
            ),
            Some((
                Screen::Room,
                Some(Link::RoomsRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                ))
            ))
        );
        for raw in [
            "/holdings/acme/pms/rooms/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/rooms/records/pms_entry/entry-1/overview",
            "/holdings/%61cme/pms/rooms/records/pms_entry/%65ntry-1/overview",
            "/holdings/acme/pms/rooms/records/pms_entry/entry-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::RoomsRecord(
                    "pms_entry".to_owned(),
                    "entry-1".to_owned()
                )),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/pms/rooms/records/pms_entry/entry-1/overview".to_owned())
                )
            ),
            Some((
                Screen::Room,
                Some(Link::RoomsRecord(
                    "pms_entry".to_owned(),
                    "entry-1".to_owned()
                ))
            ))
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/other/pms/rooms/records/pms_entry/entry-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/rooms/records/pms_entry/entry-1/bogus".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/rooms/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        for raw in [
            "/holdings/other/pms/rooms/records/pms_record/stay-1/overview",
            "/holdings/other/@record/pms/rooms/records/pms_record/stay-1/overview",
            "/holdings/acme/pms/rooms/records/pms_record/stay-1/bogus",
            "/holdings/acme/pms/rooms/records/pms_record/stay-1/details",
            "/holdings/acme/pms/rooms/records/pms_record/stay-1/Overview",
            "/holdings/acme/pms/rooms/records/pms_record/stay-1/overview ",
            "/holdings/acme/pms/rooms/records/pms_record/stay-1",
            "/holdings/acme/pms/rooms/records/pms_record/stay-1/overview/extra",
            "/holdings/acme/pms/rooms/records/pms_record/stay-1/overview/",
            "/holdings/acme/pms/rooms/records/pms_record/has space/overview",
            "/holdings/acme/pms/rooms/records/pms_record/../overview",
            "/holdings/acme/pms/rooms/records/pms_record/a..b/overview",
            "/holdings/acme/pms/rooms/records/pms_record/%2e%2e/overview",
            "/holdings/acme/pms/rooms/records/pms_record/r%2F1/overview",
            "/holdings/acme/pms/rooms/records/pms_record/r%zz/overview",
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
                    "/holdings/acme/pms/rooms/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/rooms/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/acme/pms/rooms/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_rooms_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_rooms_record(path, slug)"));
    }

    #[test]
    fn front_bare_holding_department_cashier_rooms_open_typed_screens_after_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/cashier",
            "/front/acme/co-acme/pms/holding/cashier",
            "/front/acme/co-acme/pms/departments/operations/cashier",
            "/front/acme/co-acme/pms/branches/main/departments/operations/cashier",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Shifts),
                "{raw}"
            );
        }
        let nav = entry_for("acme", None);
        let cashier = entry_for("acme", Some("/front/acme/co-acme/pms/cashier".to_owned()));
        assert_eq!(
            follow(&nav, &cashier),
            Some((Screen::Cashier, Some(Link::Shifts)))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/cashier/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/cashier/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        for raw in [
            "/front/acme/co-acme/pms/rooms",
            "/front/acme/co-acme/pms/holding/rooms",
            "/front/acme/co-acme/pms/branches/main/rooms",
            "/front/acme/co-acme/pms/departments/operations/rooms",
            "/front/acme/co-acme/pms/branches/main/departments/operations/rooms",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Rooms),
                "{raw}"
            );
        }
        let rooms = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/departments/operations/rooms".to_owned()),
        );
        assert_eq!(
            follow(&nav, &rooms),
            Some((Screen::Rooms, Some(Link::Rooms)))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/rooms/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        for raw in [
            "/front/acme/co-acme/pms/departments/operations/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/rooms/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::RoomsRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                )),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/rooms/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/rooms/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/front/other/co-acme/pms/cashier",
            "/front/acme/co-acme/pos/cashier",
            "/front/acme/co-acme/pos/departments/operations/rooms",
            "/front/other/co-acme/pms/holding/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/rooms/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/cashier/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/departments//rooms",
            "/front/acme/co-acme/pms/departments/operations/rooms/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/departments/operations/cashier/records/pms_record/stay-1/details",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("Link::Rooms => Screen::Rooms"));
        assert!(source.contains("Entry::Link(Link::Rooms) => Screen::Rooms"));
        assert!(source.contains("Some(Link::Rooms) => {}"));
    }

    #[test]
    fn front_branch_today_record_link_opens_typed_stay_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1/overview?tab=folio",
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
                Some("/front/beacon/co-beacon/pms/branches/north/today/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/today/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/today/records/pms_entry/entry-1/overview".to_owned())
            ),
            Entry::Link(Link::Entry("entry-1".to_owned()))
        );
        assert_eq!(
            follow(
                &detail,
                &entry_for(
                    "acme",
                    Some("/front/acme/co-acme/pms/branches/main/today/records/pms_entry/entry-1/overview".to_owned())
                )
            ),
            Some((Screen::Accounts, Some(Link::Entry("entry-1".to_owned()))))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_sources/stay-1/overview".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/hotel-1/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/hotel-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/today/records/pms_hotel_record/hotel-9/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Hotel("x".repeat(128)))
        );
        let hotel = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &hotel),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        assert_eq!(follow(&hotel, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&hotel, &Entry::Unavailable), None);
        for raw in [
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/hotel-1/bogus",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/hotel-1/Overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/hotel-1/overview ",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/hotel-1",
            "/front/acme/co-acme/pos/branches/main/today/records/pms_hotel_record/hotel-1/overview",
            "/front/other/co-acme/pms/branches/main/today/records/pms_hotel_record/hotel-1/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/../overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/%2e%2e/overview",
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
                    "/front/acme/co-acme/pms/branches/main/today/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/front/other/co-acme/pms/branches/main/today/records/pms_record/stay-1/overview",
            "/front//co-acme/pms/branches/main/today/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/today/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/branches/main/today/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/%70ms/branches/main/today/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1/overview ",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1/",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/today/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_document/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/PmsRecord/stay-1/overview",
            "/front/acme//pms/branches/main/today/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/branches/main/today/records/pms_record/stay-1/overview",
            "/front/acme/co%2Facme/pms/branches/main/today/records/pms_record/stay-1/overview",
            "/front/acme/a..b/pms/branches/main/today/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches//today/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/has space/today/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/../today/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record//overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/../overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/today/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pos/branches/main/today/records/pos_sale/r-1/overview",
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
                    "/front/acme/co-acme/pms/branches/main/today/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/branches/main/today/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/today/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/front/acme/co-acme/pms/branches/main/today",
            "/front/acme/co-acme/pms/branches/main/today?tab=arrivals",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Today),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/front/acme/co-acme/pms/branches/main/today".to_owned())
                )
            ),
            Some((Screen::Today, Some(Link::Today)))
        );
        for raw in [
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/today/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        for raw in [
            "/front/acme/co-acme/pos/branches/main/today",
            "/front/acme/co-acme/pos/branches/main/today/records",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_today(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_today(path, slug)"));
        assert!(source.contains("StayRecord(port.0, slug, id)"));
        assert!(source.contains("HotelSetupRecordSection(port.0, slug, id, \"overview\".to_owned())"));
    }

    #[test]
    fn front_bare_today_link_opens_today_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/today",
            "/front/acme/co-acme/pms/today?tab=arrivals",
            "/front/acme/co-acme/pms/today?property=prop-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Today),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/today".to_owned())
            ),
            Entry::Link(Link::Today)
        );
        let nav = entry_for("acme", None);
        let today = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/today".to_owned()),
        );
        assert_eq!(
            follow(&nav, &today),
            Some((Screen::Today, Some(Link::Today)))
        );
        assert_eq!(follow(&today, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&today, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/today/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/today/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/today/records/pms_entry/entry-1/overview".to_owned())
            ),
            Entry::Link(Link::Entry("entry-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/today/records/pms_hotel_sources/src-1/overview".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/front/other/co-acme/pms/today",
            "/front//co-acme/pms/today",
            "/front/acme/co-acme/pos/today",
            "/front/acme/co-acme/PMS/today",
            "/front/acme/co-acme/%70ms/today",
            "/front/acme//pms/today",
            "/front/acme/co acme/pms/today",
            "/front/acme/co%2Facme/pms/today",
            "/front/acme/a..b/pms/today",
            "/front/acme/co-acme/pms/today/",
            "/front/acme/co-acme/pms/today/extra",
            "/front/acme/co-acme/pms/today/records",
            "/front/acme/co-acme/pms/today/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/today/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/today/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/today/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/today/records/pms_record/../overview",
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
                    "/front/acme/co-acme/pms/today/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/today".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/today".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_bare_today(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_bare_today(path, slug)"));
        assert!(source.contains("Entry::Link(Link::Today) => Screen::Today"));
    }

    #[test]
    fn front_department_today_link_opens_today_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/departments/front-desk/today",
            "/front/acme/co-acme/pms/departments/front-desk/today?tab=arrivals",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Today),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/departments/operations/today".to_owned())
            ),
            Entry::Link(Link::Today)
        );
        let nav = entry_for("acme", None);
        let today = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/departments/front-desk/today".to_owned()),
        );
        assert_eq!(
            follow(&nav, &today),
            Some((Screen::Today, Some(Link::Today)))
        );
        assert_eq!(follow(&today, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&today, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/front-desk/today/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/front-desk/today/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/front-desk/today/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Entry("stay-1".to_owned()))
        );
        let entry_link = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/departments/front-desk/today/records/pms_entry/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &entry_link),
            Some((Screen::Accounts, Some(Link::Entry("stay-1".to_owned()))))
        );
        for raw in [
            "/front/other/co-acme/pms/departments/front-desk/today",
            "/front//co-acme/pms/departments/front-desk/today",
            "/front/acme/co-acme/pos/departments/front-desk/today",
            "/front/acme/co-acme/PMS/departments/front-desk/today",
            "/front/acme/co-acme/%70ms/departments/front-desk/today",
            "/front/acme//pms/departments/front-desk/today",
            "/front/acme/co acme/pms/departments/front-desk/today",
            "/front/acme/co%2Facme/pms/departments/front-desk/today",
            "/front/acme/a..b/pms/departments/front-desk/today",
            "/front/acme/co-acme/pms/departments//today",
            "/front/acme/co-acme/pms/departments/has space/today",
            "/front/acme/co-acme/pms/departments/../today",
            "/front/acme/co-acme/pms/departments/a..b/today",
            "/front/acme/co-acme/pms/departments/%2e%2e/today",
            "/front/acme/co-acme/pms/departments/front-desk/today/",
            "/front/acme/co-acme/pms/departments/front-desk/today/extra",
            "/front/acme/co-acme/pms/departments/front-desk/today/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/departments/front-desk/today/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/today/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/departments/front-desk/today/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/departments/front-desk/today/records/pms_record/../overview",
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
                    "/front/acme/co-acme/pms/departments/{}/today",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/departments/front-desk/today".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/departments/front-desk/today".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/holding/today".to_owned())),
            Entry::Link(Link::Today)
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_department_today(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_department_today(path, slug)"));
        assert!(source.contains("Link::Today => Screen::Today"));
        assert!(source.contains("Entry::Link(Link::Today) => Screen::Today"));
        assert!(source.contains("TodayView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn front_department_housekeeping_link_opens_housekeeping_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/departments/operations/housekeeping",
            "/front/acme/co-acme/pms/departments/operations/housekeeping?tab=rooms",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Housekeeping),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/departments/front-desk/housekeeping".to_owned())
            ),
            Entry::Link(Link::Housekeeping)
        );
        let nav = entry_for("acme", None);
        let housekeeping = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/departments/operations/housekeeping".to_owned()),
        );
        assert_eq!(
            follow(&nav, &housekeeping),
            Some((Screen::Housekeeping, Some(Link::Housekeeping)))
        );
        assert_eq!(follow(&housekeeping, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&housekeeping, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        for kind in ["pms_entry", "pms_hotel_sources"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/departments/operations/housekeeping/records/{kind}/stay-1/overview"
                    ))
                ),
                Entry::Nav,
                "{kind}"
            );
        }
        for raw in [
            "/front/other/co-acme/pms/departments/operations/housekeeping",
            "/front//co-acme/pms/departments/operations/housekeeping",
            "/front/acme/co-acme/pos/departments/operations/housekeeping",
            "/front/acme/co-acme/PMS/departments/operations/housekeeping",
            "/front/acme/co-acme/%70ms/departments/operations/housekeeping",
            "/front/acme//pms/departments/operations/housekeeping",
            "/front/acme/co acme/pms/departments/operations/housekeeping",
            "/front/acme/co%2Facme/pms/departments/operations/housekeeping",
            "/front/acme/a..b/pms/departments/operations/housekeeping",
            "/front/acme/co-acme/pms/departments//housekeeping",
            "/front/acme/co-acme/pms/departments/has space/housekeeping",
            "/front/acme/co-acme/pms/departments/../housekeeping",
            "/front/acme/co-acme/pms/departments/a..b/housekeeping",
            "/front/acme/co-acme/pms/departments/%2e%2e/housekeeping",
            "/front/acme/co-acme/pms/departments/operations/housekeeping/",
            "/front/acme/co-acme/pms/departments/operations/housekeeping/extra",
            "/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/departments/operations/housekeeping/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_record/../overview",
            "/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_record/r%2F1/overview",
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
                    "/front/acme/co-acme/pms/departments/{}/housekeeping",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/{}/pms/departments/operations/housekeeping",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/departments/operations/housekeeping".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/departments/operations/housekeeping".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/front/acme/co-acme/pms/holding/housekeeping",
            "/front/acme/co-acme/pms/branches/main/housekeeping",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_department_housekeeping(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_department_housekeeping(path, slug)"));
        assert!(source.contains("Link::Housekeeping => Screen::Housekeeping"));
        assert!(source.contains("Entry::Link(Link::Housekeeping) => Screen::Housekeeping"));
        assert!(source.contains("HousekeepingView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn front_branch_department_housekeeping_record_opens_record_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview?tab=rooms",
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
                Some("/front/beacon/co-beacon/pms/branches/north/departments/front-desk/housekeeping/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        let stay = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        assert_eq!(follow(&stay, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&stay, &Entry::Unavailable), None);
        for kind in ["pms_entry", "pms_hotel_sources"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/{kind}/stay-1/overview"
                    ))
                ),
                Entry::Nav,
                "{kind}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping".to_owned())
            ),
            Entry::Link(Link::Housekeeping)
        );
        let plain = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping".to_owned()),
        );
        assert_eq!(
            follow(&nav, &plain),
            Some((Screen::Housekeeping, Some(Link::Housekeeping)))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/housekeeping/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/front/other/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front//co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/%70ms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme//pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co%2Facme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/a..b/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches//departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/has space/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/../departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/a..b/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/%2e%2e/departments/operations/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments//housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/has space/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/../housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/a..b/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/%2e%2e/housekeeping/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/record/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview ",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/%6fverview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/bogus",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/PmsRecord/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record//overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/../overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r%2F1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            format!(
                "/front/acme/{}/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/{}/departments/operations/housekeeping/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/main/departments/{}/housekeeping/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/{}/overview",
                "x".repeat(129)
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_department_housekeeping(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_department_housekeeping(path, slug)"));
    }

    #[test]
    fn front_branch_department_front_desk_record_opens_record_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                )),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/departments/operations/front-desk/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-9".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        let stay = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((
                Screen::Stay,
                Some(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&stay, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&stay, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_entry".to_owned(),
                "stay-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_hotel_sources/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/front-desk".to_owned())
            ),
            Entry::Link(Link::Stays)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-1".to_owned()
            ))
        );
        for raw in [
            "/front/other/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front//co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/%70ms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme//pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co%2Facme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/a..b/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches//departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/has space/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/../departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/a..b/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/%2e%2e/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments//front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/has space/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/../front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/a..b/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/%2e%2e/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/record/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview ",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/%6fverview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/bogus",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/PmsRecord/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record//overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/../overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/r%2F1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            format!(
                "/front/acme/{}/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/{}/departments/operations/front-desk/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/main/departments/{}/front-desk/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/{}/overview",
                "x".repeat(129)
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "x".repeat(128)
            ))
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_department_front_desk(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_department_front_desk(path, slug)"));
    }

    #[test]
    fn front_department_front_desk_record_opens_record_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                )),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/departments/operations/front-desk/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-9".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        let stay = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((
                Screen::Stay,
                Some(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&stay, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_entry".to_owned(),
                "stay-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_hotel_sources/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/front-desk".to_owned())
            ),
            Entry::Link(Link::Stays)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/front-desk/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-1".to_owned()
            ))
        );
        for raw in [
            "/front/other/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/%70ms/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme//pms/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co%2Facme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/a..b/pms/departments/operations/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/departments//front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/departments/has space/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/departments/../front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/departments/%2e%2e/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/",
            "/front/acme/co-acme/pms/departments/operations/front-desk/extra",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview/",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/bogus",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview ",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/%6fverview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/PmsRecord/stay-1/overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record//overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/../overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/r%2F1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            format!(
                "/front/acme/{}/pms/departments/operations/front-desk/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/departments/{}/front-desk/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/{}/overview",
                "x".repeat(129)
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "x".repeat(128)
            ))
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_department_front_desk(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_department_front_desk(path, slug)"));
    }

    #[test]
    fn front_holding_front_desk_record_opens_record_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                )),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/holding/front-desk/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-9".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/front-desk/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        let stay = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/holding/front-desk/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((
                Screen::Stay,
                Some(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&stay, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/front-desk/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_entry".to_owned(),
                "stay-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/front-desk/records/pms_hotel_sources/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/front-desk".to_owned())
            ),
            Entry::Link(Link::Stays)
        );
        for raw in [
            "/front/other/co-acme/pms/holding/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/holding/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/holding/front-desk/records/pms_record/stay-1/overview",
            "/front/acme//pms/holding/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/holding/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/holding/front-desk/",
            "/front/acme/co-acme/pms/holding/front-desk/extra",
            "/front/acme/co-acme/pms/holding/front-desk/records",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/stay-1/overview/",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/stay-1/bogus",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record//overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/../overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/%2e%2e/overview",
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
                    "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "x".repeat(128)
            ))
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/holding/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/holding/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_holding_front_desk(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_holding_front_desk(path, slug)"));
    }

    #[test]
    fn front_holding_today_link_opens_today_and_typed_records_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/holding/today",
            "/front/acme/co-acme/pms/holding/today?tab=arrivals",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Today),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/holding/today".to_owned())
            ),
            Entry::Link(Link::Today)
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/front/acme/co-acme/pms/holding/today".to_owned())
                )
            ),
            Some((Screen::Today, Some(Link::Today)))
        );
        for (kind, expected) in [
            (
                "pms_record",
                Entry::Link(Link::Stay("stay-1".to_owned())),
            ),
            (
                "pms_hotel_record",
                Entry::Link(Link::Hotel("stay-1".to_owned())),
            ),
            (
                "pms_entry",
                Entry::Link(Link::Entry("stay-1".to_owned())),
            ),
            ("pms_hotel_sources", Entry::Nav),
        ] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/holding/today/records/{kind}/stay-1/overview"
                    ))
                ),
                expected,
                "{kind}"
            );
        }
        for raw in [
            "/front/other/co-acme/pms/holding/today",
            "/front/acme/co-acme/pos/holding/today",
            "/front/acme/co-acme/PMS/holding/today",
            "/front/acme//pms/holding/today",
            "/front/acme/co acme/pms/holding/today",
            "/front/acme/co-acme/pms/holding/today/",
            "/front/acme/co-acme/pms/holding/today/extra",
            "/front/acme/co-acme/pms/holding/today/records",
            "/front/acme/co-acme/pms/holding/today/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/holding/today/records/pms_record/stay-1/bogus",
            "/front/acme/co-acme/pms/holding/today/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/holding/today/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/holding/today/records/pms_record//overview",
            "/front/acme/co-acme/pms/holding/today/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/holding/today/records/pms_record/../overview",
            "/front/acme/co-acme/pms/holding/today/records/pms_record/%2e%2e/overview",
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
                    "/front/acme/co-acme/pms/holding/today/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/holding/today".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/holding/today".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_holding_today(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_holding_today(path, slug)"));
    }

    #[test]
    fn front_bare_front_desk_link_opens_stays_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/front-desk",
            "/front/acme/co-acme/pms/front-desk?tab=arrivals",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Stays),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/front-desk".to_owned())
            ),
            Entry::Link(Link::Stays)
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/front/acme/co-acme/pms/front-desk".to_owned())
                )
            ),
            Some((Screen::Stays, Some(Link::Stays)))
        );
        for raw in [
            "/front/other/co-acme/pms/front-desk",
            "/front/acme/co-acme/pos/front-desk",
            "/front/acme/co-acme/PMS/front-desk",
            "/front/acme//pms/front-desk",
            "/front/acme/co acme/pms/front-desk",
            "/front/acme/co-acme/pms/front-desk/",
            "/front/acme/co-acme/pms/front-desk/extra",
            "/front/acme/co-acme/pms/front-desk/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/front-desk".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/front-desk".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_bare_front_desk(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_bare_front_desk(path, slug)"));
    }

    #[test]
    fn front_branch_department_night_audit_record_opens_record_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview?tab=folio",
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
                Some("/front/beacon/co-beacon/pms/branches/north/departments/operations/night-audit/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        let stay = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        assert_eq!(follow(&stay, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&stay, &Entry::Unavailable), None);
        for kind in ["pms_entry", "pms_hotel_sources"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/{kind}/stay-1/overview"
                    ))
                ),
                Entry::Nav,
                "{kind}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/operations/night-audit".to_owned())
            ),
            Entry::Link(Link::NightAudit(
                "branches/main/departments/operations".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/night-audit/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/night-audit/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            follow(&nav, &Entry::Link(Link::NightAudit("branches/main".to_owned()))),
            Some((
                Screen::NightAudit,
                Some(Link::NightAudit("branches/main".to_owned()))
            ))
        );
        let night_record = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(night_record, Entry::Nav);
        assert_eq!(
            follow(
                &Entry::Link(Link::NightAudit("branches/main".to_owned())),
                &night_record
            ),
            Some((Screen::Home, None))
        );
        for raw in [
            "/front/acme/co-acme/pms/departments/operations/night-audit",
            "/front/acme/co-acme/pms/departments/operations/night-audit?tab=close",
            "/front/acme/co-acme/pms/holding/night-audit",
            "/front/acme/co-acme/pms/night-audit",
            "/front/acme/co-acme/pms/night-audit?tab=close",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::NightAudit(String::new())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/night-audit".to_owned())
            ),
            Entry::Link(Link::NightAudit("branches/main".to_owned()))
        );
        for scope in [
            "/front/acme/co-acme/pms/departments/operations/night-audit",
            "/front/acme/co-acme/pms/branches/main/night-audit",
            "/front/acme/co-acme/pms/holding/night-audit",
        ] {
            assert_eq!(
                entry_for("acme", Some(format!("{scope}/records/pms_record/stay-1/overview"))),
                Entry::Link(Link::Stay("stay-1".to_owned())),
                "{scope}"
            );
            assert_eq!(
                entry_for("acme", Some(format!("{scope}/records/pms_hotel_record/hotel-1/overview"))),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{scope}"
            );
            assert_eq!(
                entry_for("acme", Some(format!("{scope}/records/pms_entry/entry-1/overview"))),
                Entry::Nav,
                "{scope}"
            );
            assert_eq!(
                entry_for("acme", Some(format!("{scope}/records/pms_hotel_sources/sources-1/overview"))),
                Entry::Nav,
                "{scope}"
            );
        }
        for raw in [
            "/front/acme/co-acme/pos/branches/main/night-audit/records/pms_record/stay-1/overview",
            "/front/other/co-acme/pms/branches/main/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/night-audit/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/night-audit/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches//night-audit/records/pms_record/stay-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/branches/main/night-audit/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/front/acme/co-acme/pos/departments/operations/night-audit",
            "/front/acme/co-acme/pos/branches/main/night-audit",
            "/front/acme/co-acme/pos/holding/night-audit",
            "/front/acme/co-acme/pos/night-audit",
            "/front/other/co-acme/pms/departments/operations/night-audit",
            "/front/beacon/co-acme/pms/night-audit",
            "/front/acme/co-acme/pms/departments//night-audit",
            "/front/acme/co-acme/pms/departments/%2e%2e/night-audit",
            "/front/acme/co-acme/pms/departments/operations/night-audit/",
            "/front/acme/co-acme/pms/branches/has space/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/a..b/night-audit",
            "/front/acme/co-acme/pms/branches/main/night-audit/record/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/departments/operations/night-audit/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/departments/operations/night-audit/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/departments/operations/night-audit/records/pms_entry/r%2F1/overview",
            "/front/acme/co-acme/pms/holding/night-audit/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/holding/night-audit/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/holding/night-audit/extra",
            "/front/acme/co-acme/pms/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/night-audit/",
            "/front/acme/co-acme/pms/night-audit/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_entry/entry-1/details",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            format!(
                "/front/acme/co-acme/pms/departments/{}/night-audit",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/{}/night-audit",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/{}/pms/night-audit",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/departments/operations/night-audit/records/pms_entry/{}/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/holding/night-audit/records/pms_hotel_sources/{}/overview",
                "x".repeat(129)
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_entry/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Nav
        );
        for raw in [
            "/front/other/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front//co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/%70ms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme//pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co%2Facme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/a..b/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches//departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/has space/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/../departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/a..b/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/%2e%2e/departments/operations/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments//night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/has space/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/../night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/a..b/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/%2e%2e/night-audit/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/record/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview ",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/%6fverview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/bogus",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/PmsRecord/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record//overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/../overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r%2F1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            format!(
                "/front/acme/{}/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/{}/departments/operations/night-audit/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/main/departments/{}/night-audit/records/pms_record/stay-1/overview",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/{}/overview",
                "x".repeat(129)
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_department_night_audit(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_department_night_audit(path, slug)"));
        assert!(source.contains("fn entry_for_front_department_night_audit(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_department_night_audit(path, slug)"));
        assert!(source.contains("fn entry_for_front_branch_night_audit(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_night_audit(path, slug)"));
        assert!(source.contains("fn entry_for_front_holding_night_audit(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_holding_night_audit(path, slug)"));
        assert!(source.contains("fn entry_for_front_night_audit(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_night_audit(path, slug)"));
        assert!(source.contains("Link::NightAudit(_) => Screen::NightAudit"));
        assert!(source.contains("Entry::Link(Link::NightAudit(_)) => Screen::NightAudit"));
    }

    #[test]
    fn front_housekeeping_link_opens_housekeeping_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/housekeeping",
            "/front/acme/co-acme/pms/housekeeping?tab=rooms",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Housekeeping),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/housekeeping".to_owned())
            ),
            Entry::Link(Link::Housekeeping)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/front/acme/{}/pms/housekeeping", "x".repeat(128)))
            ),
            Entry::Link(Link::Housekeeping)
        );
        let nav = entry_for("acme", None);
        let housekeeping = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/housekeeping".to_owned()),
        );
        assert_eq!(
            follow(&nav, &housekeeping),
            Some((Screen::Housekeeping, Some(Link::Housekeeping)))
        );
        assert_eq!(follow(&housekeeping, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&housekeeping, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/housekeeping/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/housekeeping/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/housekeeping/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        for kind in ["pms_entry", "pms_hotel_sources"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/housekeeping/records/{kind}/stay-1/overview"
                    ))
                ),
                Entry::Nav,
                "{kind}"
            );
        }
        for raw in [
            "/front/other/co-acme/pms/housekeeping",
            "/front//co-acme/pms/housekeeping",
            "/front/%61cme/co-acme/pms/housekeeping",
            "/front/acme/co-acme/pos/housekeeping",
            "/front/acme/co-acme/PMS/housekeeping",
            "/front/acme/co-acme/%70ms/housekeeping",
            "/front/acme//pms/housekeeping",
            "/front/acme/co acme/pms/housekeeping",
            "/front/acme/co%2Facme/pms/housekeeping",
            "/front/acme/a..b/pms/housekeeping",
            "/front/acme/co-acme/pms/housekeeping/",
            "/front/acme/co-acme/pms/housekeeping/extra",
            "/front/acme/co-acme/pms/housekeeping/records",
            "/front/acme/co-acme/pms/housekeeping/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/housekeeping/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/housekeeping/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/housekeeping/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/housekeeping/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/housekeeping/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/housekeeping/records/pms_record/../overview",
            "/front/acme/co-acme/pms/housekeeping/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/housekeeping/records/pms_record/r%2F1/overview",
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
                Some(format!("/front/acme/{}/pms/housekeeping", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/housekeeping/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/housekeeping".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/housekeeping".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/front/acme/co-acme/pms/holding/housekeeping",
            "/front/acme/co-acme/pms/branches/main/housekeeping",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_housekeeping(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_housekeeping(path, slug)"));
        assert!(source.contains("Link::Housekeeping => Screen::Housekeeping"));
        assert!(source.contains("Entry::Link(Link::Housekeeping) => Screen::Housekeeping"));
        assert!(source.contains("HousekeepingView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn front_holding_housekeeping_records_open_typed_screens_after_scope_checks() {
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/task-1/overview".to_owned())),
            Entry::Link(Link::HousekeepingTask("task-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/task-1/overview?tab=board".to_owned())),
            Entry::Link(Link::HousekeepingTask("task-1".to_owned()))
        );
        assert_eq!(
            entry_for("beacon", Some("/front/beacon/co-beacon/pms/holding/housekeeping/records/pms_record/task-9/overview".to_owned())),
            Entry::Link(Link::HousekeepingTask("task-9".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/holding/housekeeping/records/pms_entry/entry-1/overview".to_owned())),
            Entry::Link(Link::HousekeepingEntry("entry-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/holding/housekeeping/records/pms_hotel_sources/src-1/overview".to_owned())),
            Entry::Link(Link::Housekeeping)
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/holding/housekeeping/records/pms_hotel_record/hotel-1/overview".to_owned())),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        for (raw, screen, link) in [
            ("/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/task-1/overview", Screen::Housekeeping, Link::HousekeepingTask("task-1".to_owned())),
            ("/front/acme/co-acme/pms/holding/housekeeping/records/pms_entry/entry-1/overview", Screen::Housekeeping, Link::HousekeepingEntry("entry-1".to_owned())),
            ("/front/acme/co-acme/pms/holding/housekeeping/records/pms_hotel_sources/src-1/overview", Screen::Housekeeping, Link::Housekeeping),
            ("/front/acme/co-acme/pms/holding/housekeeping/records/pms_hotel_record/hotel-1/overview", Screen::Hotel, Link::Hotel("hotel-1".to_owned())),
        ] {
            assert_eq!(
                follow(&nav, &entry_for("acme", Some(raw.to_owned()))),
                Some((screen, Some(link))),
                "{raw}"
            );
        }
        for raw in [
            "/front/other/co-acme/pms/holding/housekeeping/records/pms_record/task-1/overview",
            "/front/acme/co-acme/pos/holding/housekeeping/records/pms_record/task-1/overview",
            "/front/acme/co acme/pms/holding/housekeeping/records/pms_record/task-1/overview",
            "/front/acme/co-acme/pms/holding/housekeeping/records/bogus/task-1/overview",
            "/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/task-1/details",
            "/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/task-1/overview/",
            "/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/task-1/overview/extra",
            "/front/acme/co-acme/pms/holding/housekeeping/records",
            "/front/acme/co-acme/pms/holding/housekeeping/records/pms_record",
            "/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/task-1",
            "/front/other/co-acme/pms/holding/housekeeping/records",
            "/front/other/co-acme/pms/holding/housekeeping/records/pms_record/task-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some(format!("/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/{}/overview", "x".repeat(129)))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/task-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/holding/housekeeping/records/pms_record/task-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/holding/housekeeping".to_owned())),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_holding_housekeeping_records(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_holding_housekeeping_records(path, slug)"));
        assert!(source.contains("HousekeepingRecordSection(port.0, slug, id, \"pms_record\".to_owned(), \"overview\".to_owned())"));
    }

    #[test]
    fn front_branch_front_desk_record_opens_record_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                )),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/front-desk/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "stay-9".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/front-desk/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        let stay = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((
                Screen::Stay,
                Some(Link::FrontDeskRecord(
                    "pms_record".to_owned(),
                    "stay-1".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&stay, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/front-desk/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_entry".to_owned(),
                "stay-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/front-desk/records/pms_hotel_sources/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/front-desk".to_owned())
            ),
            Entry::Link(Link::Stays)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::FrontDeskRecord(
                "pms_record".to_owned(),
                "x".repeat(128)
            ))
        );
        for raw in [
            "/front/other/co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/overview",
            "/front//co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/branches/main/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/%70ms/branches/main/front-desk/records/pms_record/stay-1/overview",
            "/front/acme//pms/branches/main/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/branches/main/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co%2Facme/pms/branches/main/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches//front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/has space/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/a..b/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/%2e%2e/front-desk/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/front-desk/",
            "/front/acme/co-acme/pms/branches/main/front-desk/extra",
            "/front/acme/co-acme/pms/branches/main/front-desk/records",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record//overview",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/r%2F1/overview",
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
                    "/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/front-desk/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_front_desk(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_front_desk(path, slug)"));
    }

    #[test]
    fn front_bare_guest_accounts_link_opens_accounts_after_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/guest-accounts",
            "/front/acme/co-acme/pms/guest-accounts?tab=accounts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Accounts),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/guest-accounts".to_owned())
            ),
            Entry::Link(Link::Accounts)
        );
        let nav = entry_for("acme", None);
        let accounts = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/guest-accounts".to_owned()),
        );
        assert_eq!(
            follow(&nav, &accounts),
            Some((Screen::Accounts, Some(Link::Accounts)))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/guest-accounts/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::AccountRecord(
                "pms_entry".to_owned(),
                "stay-1".to_owned()
            ))
        );
        for raw in [
            "/front/other/co-acme/pms/guest-accounts",
            "/front/acme/co-acme/pos/guest-accounts",
            "/front/acme/co-acme/PMS/guest-accounts",
            "/front/acme/co-acme/%70ms/guest-accounts",
            "/front/acme/co-acme/pms/guest-accounts/",
            "/front/acme/co-acme/pms/guest-accounts/extra",
            "/front/acme/co-acme/pms/guest-accounts/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/guest-accounts/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/guest-accounts/records/pms_record/has space/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/guest-accounts".to_owned())
            ),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_guest_accounts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_guest_accounts(path, slug)"));
    }

    #[test]
    fn front_holding_guest_accounts_link_opens_accounts_after_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/holding/guest-accounts",
            "/front/acme/co-acme/pms/holding/guest-accounts?tab=accounts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Accounts),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/holding/guest-accounts".to_owned())
            ),
            Entry::Link(Link::Accounts)
        );
        let nav = entry_for("acme", None);
        let accounts = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/holding/guest-accounts".to_owned()),
        );
        assert_eq!(
            follow(&nav, &accounts),
            Some((Screen::Accounts, Some(Link::Accounts)))
        );
        assert_eq!(follow(&accounts, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::AccountRecord("pms_record".to_owned(), "stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/guest-accounts/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::AccountRecord("pms_hotel_record".to_owned(), "hotel-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/guest-accounts/records/pms_hotel_sources/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::AccountRecord("pms_hotel_sources".to_owned(), "stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/guest-accounts/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::AccountRecord("pms_entry".to_owned(), "stay-1".to_owned()))
        );
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/stay-1/overview".to_owned())
                )
            ),
            Some((
                Screen::Accounts,
                Some(Link::AccountRecord("pms_record".to_owned(), "stay-1".to_owned()))
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::AccountRecord("pms_record".to_owned(), "x".repeat(128)))
        );
        for raw in [
            "/front/other/co-acme/pms/holding/guest-accounts",
            "/front//co-acme/pms/holding/guest-accounts",
            "/front/acme/co-acme/pos/holding/guest-accounts",
            "/front/acme/co-acme/PMS/holding/guest-accounts",
            "/front/acme/co-acme/%70ms/holding/guest-accounts",
            "/front/acme//pms/holding/guest-accounts",
            "/front/acme/co acme/pms/holding/guest-accounts",
            "/front/acme/co%2Facme/pms/holding/guest-accounts",
            "/front/acme/a..b/pms/holding/guest-accounts",
            "/front/acme/co-acme/pms/holding/guest-accounts/",
            "/front/acme/co-acme/pms/holding/guest-accounts/extra",
            "/front/acme/co-acme/pms/holding/guest-accounts/records",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record//overview",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/stay-1/overview/extra",
            "/front/other/co-acme/pms/holding/guest-accounts/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/holding/guest-accounts/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/holding/guest-accounts/records/pms_record/stay-1/overview",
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
                    "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/holding/guest-accounts".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/holding/guest-accounts".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_holding_guest_accounts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_holding_guest_accounts(path, slug)"));
        assert!(source.contains("fn AccountRecordView(port: Port, slug: String, kind: String, id: String) -> Element"));
        assert!(source.contains("GuestAccountRecordKindSection(port.0, slug, id, kind, \"overview\".to_owned())"));
        assert!(source.contains("Entry::Link(Link::AccountRecord(..)) => Screen::Accounts"));
    }

    #[test]
    fn front_branch_guest_accounts_record_opens_record_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/overview?tab=folio",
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
                Some("/front/beacon/co-beacon/pms/branches/north/guest-accounts/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Stay("x".repeat(128)))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Stay, Some(Link::Stay("stay-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/src-1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/src-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::AccountHotelSources("src-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/guest-accounts/records/pms_hotel_sources/src-9/overview".to_owned())
            ),
            Entry::Link(Link::AccountHotelSources("src-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::AccountHotelSources("x".repeat(128)))
        );
        let hotel_sources_detail = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/src-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &hotel_sources_detail),
            Some((Screen::Accounts, Some(Link::AccountHotelSources("src-1".to_owned()))))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/guest-accounts".to_owned())
            ),
            Entry::Link(Link::Accounts)
        );
        assert_eq!(
            follow(&nav, &Entry::Link(Link::Accounts)),
            Some((Screen::Accounts, Some(Link::Accounts)))
        );
        for raw in [
            "/front/other/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/overview",
            "/front//co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/guest-accounts/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/branches/main/guest-accounts/records/pms_record/stay-1/overview",
            "/front/acme//pms/branches/main/guest-accounts/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches//guest-accounts/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/overview ",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/../overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pos/branches/main/guest-accounts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/front/other/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/src-1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/src-1/details",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/src-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/has space/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/src-1",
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
                    "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_hotel_sources/src-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_guest_accounts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_guest_accounts(path, slug)"));
        assert!(source.contains("fn AccountHotelSourcesView(port: Port, slug: String, id: String) -> Element"));
        assert!(source.contains("Entry::Link(Link::AccountHotelSources(_)) => Screen::Accounts"));
    }

    #[test]
    fn front_branch_department_guest_accounts_opens_accounts_after_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts?tab=open",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Accounts),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/departments/ops/guest-accounts".to_owned())
            ),
            Entry::Link(Link::Accounts)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        let nav = entry_for("acme", None);
        let accounts = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts".to_owned()),
        );
        assert_eq!(
            follow(&nav, &accounts),
            Some((Screen::Accounts, Some(Link::Accounts)))
        );
        assert_eq!(follow(&accounts, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_entry/stay-1/overview".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/src-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/src-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::AccountHotelSources("src-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/departments/ops/guest-accounts/records/pms_hotel_sources/src-9/overview".to_owned())
            ),
            Entry::Link(Link::AccountHotelSources("src-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::AccountHotelSources("x".repeat(128)))
        );
        let hotel_sources_detail = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/src-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &hotel_sources_detail),
            Some((Screen::Accounts, Some(Link::AccountHotelSources("src-1".to_owned()))))
        );
        for raw in [
            "/front/other/co-acme/pms/branches/main/departments/front-desk/guest-accounts",
            "/front/acme/co-acme/pos/branches/main/departments/front-desk/guest-accounts",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/",
            "/front/acme/co-acme/pms/branches/main/departments/has space/guest-accounts",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_record/has space/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/front/other/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/src-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/src-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/src-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/has space/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/src-1",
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
                    "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_hotel_sources/src-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/departments/front-desk/guest-accounts/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/branches/main/departments/front-desk/guest-accounts".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_department_guest_accounts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_department_guest_accounts(path, slug)"));
        assert!(source.contains("fn AccountHotelSourcesView(port: Port, slug: String, id: String) -> Element"));
        assert!(source.contains("Link::AccountHotelSources(_) => Screen::Accounts"));
    }

    #[test]
    fn holding_dashboard_hotel_record_link_opens_typed_hotel_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/dashboard/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/dashboard/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/dashboard/records/pms_hotel_record/hotel-1/overview?tab=setup",
            "/holdings/acme/pms/%64ashboard/records/pms_hotel_record/hotel%2D1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/dashboard/records/pms_hotel_record/hotel-9/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-9".to_owned()))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/dashboard/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/dashboard/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/dashboard/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/acme/pms/dashboard/records/pms_hotel_record/hotel-1/history",
            "/holdings/acme/pms/dashboard/records/pms_hotel_record/hotel-1/overview/extra",
            "/holdings/acme/pms/dashboard/records/pms_hotel_record/has space/overview",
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
                    "/holdings/acme/pms/dashboard/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/dashboard/records/pms_hotel_record/hotel-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/dashboard/records/pms_hotel_record/hotel-1".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn front_base_entry_and_first_work_screen_match_legacy_base_redirect() {
        for raw in [
            "/front/acme/north/pms",
            "/front/acme/north/pms?locations=1",
            "/front/acme/north/pms/holding",
            "/front/acme/north/pms/branches/main",
            "/front/acme/north/pms/departments/front-desk",
            "/front/acme/north/pms/branches/main/departments/front-desk",
            "/acme/north",
            "/acme/north/branches/main/",
        ] {
            assert!(front_base_entry(Some(raw), "acme"), "{raw}");
        }
        for raw in [
            "/front/acme/north/pms/today",
            "/front/acme/north/pms/rooms",
            "/front/acme/north/pms/branches/main/today",
            "/front/acme/north/pos",
            "/front/other/north/pms",
            "/front/acme/north/pms/branches/has space",
            "/acme/north/today",
            "/login",
        ] {
            assert!(!front_base_entry(Some(raw), "acme"), "{raw}");
        }
        assert!(!front_base_entry(None, "acme"));
        assert!(!front_base_entry(Some("/front/acme/north/pms"), ""));
        assert!(!front_base_entry(Some("/front/beacon/north/pms"), "acme"));
        let work = |permissions: &[&str]| {
            erpx_client::WorkContext::new(
                true,
                permissions.iter().map(|value| value.to_string()).collect(),
                vec!["pms".to_owned()],
                None,
                Some("main".to_owned()),
                None,
                None,
            )
        };
        assert_eq!(first_work_screen(&["pms.read".to_owned()]), Some(Screen::Home));
        assert_eq!(
            first_work_screen(&["pms.reservations".to_owned()]),
            Some(Screen::Reservations)
        );
        assert_eq!(first_work_screen(&["pms.frontdesk".to_owned()]), Some(Screen::Home));
        assert_eq!(
            first_work_screen(&["pms.maintenance".to_owned()]),
            Some(Screen::Rooms)
        );
        assert_eq!(
            first_work_screen(&["pms.housekeeping".to_owned()]),
            Some(Screen::Rooms)
        );
        assert_eq!(
            first_work_screen(&["pms.inspect".to_owned()]),
            Some(Screen::Housekeeping)
        );
        assert_eq!(
            first_work_screen(&["pms.cashier".to_owned()]),
            Some(Screen::Accounts)
        );
        assert_eq!(
            first_work_screen(&["pms.audit".to_owned()]),
            Some(Screen::NightAudit)
        );
        assert_eq!(first_work_screen(&[]), None);
        assert_eq!(first_work_screen(&["pos.sell".to_owned()]), None);
        assert_eq!(
            first_work_screen(&["pms.reservations".to_owned(), "pms.read".to_owned()]),
            Some(Screen::Home)
        );
        let cashier = work(&["pms.cashier"]);
        let redirect = FrontAccess::Redirect("/acme/north/branches/main/".to_owned());
        assert_eq!(
            base_first_screen(
                Some("/front/acme/north/pms"),
                "acme",
                &redirect,
                Some(&cashier)
            ),
            Some(Screen::Accounts)
        );
        assert_eq!(
            base_first_screen(
                Some("/front/acme/north/pms/rooms"),
                "acme",
                &redirect,
                Some(&cashier)
            ),
            None
        );
        assert_eq!(
            base_first_screen(Some("/front/acme/north/pms"), "acme", &redirect, None),
            None
        );
        assert_eq!(
            base_first_screen(
                Some("/front/acme/north/pms"),
                "acme",
                &FrontAccess::Denied,
                Some(&cashier)
            ),
            None
        );
        assert_eq!(
            base_first_screen(
                Some("/front/acme/north/pms"),
                "acme",
                &FrontAccess::Picker(vec![]),
                Some(&cashier)
            ),
            None
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("base_first_screen(raw_route(&slug).as_deref(), &slug, &front, work.as_ref())"));
        assert!(source.contains("FrontAccess::Redirect(_)"));
    }

    #[test]
    fn front_branch_location_ok_scopes_the_bare_branch_entry() {
        let at_main = vec!["branches/main".to_owned()];
        let at_department = vec!["branches/main/departments/front-desk".to_owned()];
        assert!(front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/main"),
            "acme",
            &at_main
        ));
        assert!(front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/main"),
            "acme",
            &at_department
        ));
        assert!(front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/main/departments/front-desk"),
            "acme",
            &at_main
        ));
        assert!(front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/%6dain"),
            "acme",
            &at_main
        ));
        assert!(!front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/north"),
            "acme",
            &at_main
        ));
        assert!(!front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/maintenance"),
            "acme",
            &at_main
        ));
        assert!(!front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/main"),
            "acme",
            &[]
        ));
        assert!(front_branch_ok(
            Some("/front/acme/co-acme/pms"),
            "acme",
            &at_main
        ));
        assert!(front_branch_ok(
            Some("/front/acme/co-acme/pms/today"),
            "acme",
            &at_main
        ));
        assert!(front_branch_ok(
            Some("/front/beacon/co-acme/pms/branches/north"),
            "acme",
            &at_main
        ));
        assert!(front_branch_ok(
            Some("/acme/co-acme/branches/main/"),
            "acme",
            &at_main
        ));
        assert!(!front_branch_ok(
            Some("/acme/co-acme/branches/north"),
            "acme",
            &at_main
        ));
        assert!(front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/main/today"),
            "acme",
            &at_main
        ));
        assert!(front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/main/today"),
            "acme",
            &at_department
        ));
        assert!(!front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/north/today"),
            "acme",
            &at_main
        ));
        assert!(!front_branch_ok(
            Some("/front/acme/co-acme/pms/branches/main/departments/front-desk/today"),
            "acme",
            &["branches/north".to_owned()]
        ));
        assert!(front_branch_ok(
            Some("/acme/co-acme/branches/main/today"),
            "acme",
            &at_main
        ));
        assert!(!front_branch_ok(
            Some("/acme/co-acme/branches/north/today"),
            "acme",
            &at_main
        ));
        assert!(front_branch_ok(
            Some("/front/acme/co-acme/pms/departments/front-desk/today"),
            "acme",
            &["departments/front-desk".to_owned()]
        ));
        assert!(!front_branch_ok(
            Some("/front/acme/co-acme/pms/departments/front-desk/today"),
            "acme",
            &at_main
        ));
        assert!(!front_branch_ok(
            Some("/front/acme/co-acme/pms/departments/front-desk/today"),
            "acme",
            &at_department
        ));
        assert!(front_branch_ok(
            Some("/acme/co-acme/departments/front-desk/today"),
            "acme",
            &["departments/front-desk".to_owned()]
        ));
        assert!(!front_branch_ok(
            Some("/acme/co-acme/departments/front-desk"),
            "acme",
            &at_main
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/today".to_owned())
            ),
            Entry::Link(Link::Today)
        );
        assert!(front_branch_ok(None, "acme", &at_main));
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main".to_owned())
            ),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn front_branch_ok(raw: Option<&str>, slug: &str, locations: &[String]) -> bool"));
        assert!(source.contains("front_branch_ok(raw_route(&stand.slug).as_deref(), &stand.slug, &locations)"));
        assert!(source.contains("!front_branch_ok(raw_route(&stand.slug).as_deref(), &stand.slug, &locations)"));
    }

    #[test]
    fn front_login_entry_carries_safe_params_to_front_access_login() {
        assert_eq!(login_params("/login"), Some((None, None)));
        assert_eq!(
            login_params("/login?next=%2Facme%2Fnorth%2Ftoday&reason=expired#top"),
            Some((Some("/acme/north/today".to_owned()), Some("expired".to_owned())))
        );
        assert_eq!(
            login_params("/login?next=%2F%2Fevil.example"),
            Some((Some("//evil.example".to_owned()), None))
        );
        assert_eq!(login_params("/login/"), None);
        assert_eq!(login_params("/LOGIN"), None);
        assert_eq!(login_params("/loginx?next=%2Fa"), None);
        assert_eq!(login_params("/front-access/login"), None);
        assert_eq!(
            entry_for("acme", Some("/login".to_owned())),
            Entry::Link(Link::FrontLogin(None, None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/login?next=%2Facme%2Fnorth%2Ftoday&reason=expired".to_owned())
            ),
            Entry::Link(Link::FrontLogin(
                Some("/acme/north/today".to_owned()),
                Some("expired".to_owned())
            ))
        );
        assert_eq!(entry_for("acme", Some("/login/".to_owned())), Entry::Nav);
        let nav = entry_for("acme", None);
        let login = entry_for("acme", Some("/login".to_owned()));
        assert_eq!(
            follow(&nav, &login),
            Some((Screen::FrontLogin, Some(Link::FrontLogin(None, None))))
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn login_params(raw: &str) -> Option<(Option<String>, Option<String>)>"));
        assert!(source.contains("FrontAccessLogin(login_port"));
        assert!(source.contains("Screen::FrontLogin"));
        assert!(source.contains("active != Screen::FrontLogin"));
    }

    #[test]
    fn front_branch_department_history_nav_after_scope_checks_and_rejects_invalid_sections() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history?tab=receipts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        for raw in [
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1/overview?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::HistoryReceipt("r-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/main/departments/operations/history".to_owned())
            ),
            Entry::Nav
        );
        let nav = entry_for("acme", None);
        let history = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/front-desk/history".to_owned()),
        );
        assert_eq!(follow(&Entry::Link(Link::Today), &history), Some((Screen::Home, None)));
        assert_eq!(follow(&nav, &Entry::Unavailable), None);
        for raw in [
            "/front/other/co-acme/pms/branches/main/departments/front-desk/history",
            "/front//co-acme/pms/branches/main/departments/front-desk/history",
            "/front/acme/co-acme/pos/branches/main/departments/front-desk/history",
            "/front/acme/co-acme/PMS/branches/main/departments/front-desk/history",
            "/front/acme/co-acme/%70ms/branches/main/departments/front-desk/history",
            "/front/acme//pms/branches/main/departments/front-desk/history",
            "/front/acme/co acme/pms/branches/main/departments/front-desk/history",
            "/front/acme/co%2Facme/pms/branches/main/departments/front-desk/history",
            "/front/acme/a..b/pms/branches/main/departments/front-desk/history",
            "/front/acme/co-acme/pms/branches/a..b/departments/front-desk/history",
            "/front/acme/co-acme/pms/branches/../departments/front-desk/history",
            "/front/acme/co-acme/pms/branches/%2e%2e/departments/front-desk/history",
            "/front/acme/co-acme/pms/branches/has space/departments/front-desk/history",
            "/front/acme/co-acme/pms/branches/main/departments/a..b/history",
            "/front/acme/co-acme/pms/branches/main/departments/../history",
            "/front/acme/co-acme/pms/branches/main/departments/has space/history",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/extra",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1/%6fverview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1/",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/has space/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/r-1/overview/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            format!(
                "/front/acme/{}/pms/branches/main/departments/front-desk/history",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/{}/departments/front-desk/history",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/main/departments/{}/history",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/main/departments/front-desk/history/receipts/{}/overview",
                "x".repeat(129)
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw)),
                Entry::Unavailable
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/branches/main/departments/front-desk/history".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/departments/front-desk/history".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/departments/front-desk/history".to_owned())),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_department_history(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_department_history(path, slug)"));
    }

    #[test]
    fn front_branch_history_link_opens_denied_history_after_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/history",
            "/front/acme/co-acme/pms/branches/main/history?tab=receipts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::History),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/history".to_owned())
            ),
            Entry::Link(Link::History)
        );
        let nav = entry_for("acme", None);
        let history = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/history".to_owned()),
        );
        assert_eq!(
            follow(&nav, &history),
            Some((Screen::History, Some(Link::History)))
        );
        assert_eq!(follow(&history, &Entry::Unavailable), None);
        assert_eq!(Screen::History.key(), "pms-history");
        assert_eq!(Screen::History.label(), "History");
        assert!(!Screen::all().contains(&Screen::History));
        for raw in [
            "/front/other/co-acme/pms/branches/main/history",
            "/front//co-acme/pms/branches/main/history",
            "/front/acme/co-acme/pos/branches/main/history",
            "/front/acme/co-acme/PMS/branches/main/history",
            "/front/acme/co-acme/%70ms/branches/main/history",
            "/front/acme//pms/branches/main/history",
            "/front/acme/co acme/pms/branches/main/history",
            "/front/acme/co%2Facme/pms/branches/main/history",
            "/front/acme/a..b/pms/branches/main/history",
            "/front/acme/co-acme/pms/branches/a..b/history",
            "/front/acme/co-acme/pms/branches/../history",
            "/front/acme/co-acme/pms/branches/%2e%2e/history",
            "/front/acme/co-acme/pms/branches/has space/history",
            "/front/acme/co-acme/pms/branches//history",
            "/front/acme/co-acme/pms/branches/main/history/",
            "/front/acme/co-acme/pms/branches/main/history/extra",
            "/front/acme/co-acme/pms/branches/main/history/receipts/r-1/overview",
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
                    "/front/acme/{}/pms/branches/main/history",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/{}/history",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/branches/main/history".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/history".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_history(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_history(path, slug)"));
        assert!(source.contains("History(port.0, slug)"));
        assert!(source.contains("Entry::Link(Link::History) => Screen::History"));
    }

    #[test]
    fn front_history_link_opens_denied_history_after_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/history",
            "/front/acme/co-acme/pms/history?tab=receipts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::History),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/history".to_owned())
            ),
            Entry::Link(Link::History)
        );
        let nav = entry_for("acme", None);
        let history = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/history".to_owned()),
        );
        assert_eq!(
            follow(&nav, &history),
            Some((Screen::History, Some(Link::History)))
        );
        assert_eq!(follow(&history, &Entry::Unavailable), None);
        for raw in [
            "/front/other/co-acme/pms/history",
            "/front//co-acme/pms/history",
            "/front/acme/co-acme/pos/history",
            "/front/acme/co-acme/PMS/history",
            "/front/acme/co-acme/%70ms/history",
            "/front/acme//pms/history",
            "/front/acme/co acme/pms/history",
            "/front/acme/co%2Facme/pms/history",
            "/front/acme/a..b/pms/history",
            "/front/acme/co-acme/pms/history/",
            "/front/acme/co-acme/pms/history/extra",
            "/front/acme/co-acme/pms/history/receipts/r-1/overview",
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
                Some(format!("/front/acme/{}/pms/history", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/history".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/history".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_history(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_history(path, slug)"));
    }

    #[test]
    fn front_holding_history_link_opens_denied_history_after_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/holding/history",
            "/front/acme/co-acme/pms/holding/history?tab=receipts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::History),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/holding/history".to_owned())
            ),
            Entry::Link(Link::History)
        );
        let nav = entry_for("acme", None);
        let history = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/holding/history".to_owned()),
        );
        assert_eq!(
            follow(&nav, &history),
            Some((Screen::History, Some(Link::History)))
        );
        assert_eq!(follow(&history, &Entry::Unavailable), None);
        for raw in [
            "/front/other/co-acme/pms/holding/history",
            "/front//co-acme/pms/holding/history",
            "/front/acme/co-acme/pos/holding/history",
            "/front/acme/co-acme/PMS/holding/history",
            "/front/acme/co-acme/%70ms/holding/history",
            "/front/acme//pms/holding/history",
            "/front/acme/co acme/pms/holding/history",
            "/front/acme/co%2Facme/pms/holding/history",
            "/front/acme/a..b/pms/holding/history",
            "/front/acme/co-acme/pms/holding/history/",
            "/front/acme/co-acme/pms/holding/history/extra",
            "/front/acme/co-acme/pms/holding/history/receipts/r-1/overview",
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
                Some(format!("/front/acme/{}/pms/holding/history", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/holding/history".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/holding/history".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_holding_history(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_holding_history(path, slug)"));
    }

    #[test]
    fn front_bare_kitchen_denied_without_pos_routing() {
        for raw in [
            "/front/acme/co-acme/pms/kitchen",
            "/front/acme/co-acme/pms/kitchen?tab=kitchen#top",
            "/front/other/co-acme/pms/kitchen",
            "/front/acme/co-acme/pos/kitchen",
            "/front/acme//pms/kitchen",
            "/front/acme/co acme/pms/kitchen",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/kitchen".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/front/acme/co-acme/pms/kitchen".to_owned())
                )
            ),
            None
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_kitchen(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_kitchen(path, slug)"));
    }

    #[test]
    fn front_branch_kitchen_denied_without_pos_routing() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/departments/operations/kitchen",
            "/front/other/co-acme/pms/branches/main/departments/operations/kitchen",
            "/front/acme/co-acme/pos/branches/main/departments/operations/kitchen",
            "/front/acme/co-acme/pms/branches/main/departments/has space/kitchen",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/front/acme/co-acme/pms/branches/main/departments/operations/kitchen".to_owned())
                )
            ),
            None
        );
        for raw in [
            "/front/acme/co-acme/pms/branches/main/kitchen",
            "/front/acme/co-acme/pms/branches/main/kitchen?tab=kitchen#top",
            "/front/acme/branches/main/kitchen",
            "/front/acme/co-acme/pms/departments/operations/kitchen",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/kitchen".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/front/acme/co-acme/pms/holding/kitchen",
            "/front/acme/co-acme/pms/holding/kitchen?tab=kitchen#top",
            "/front/other/co-acme/pms/holding/kitchen",
            "/front/acme/co-acme/pos/holding/kitchen",
            "/front/acme//pms/holding/kitchen",
            "/front/acme/co acme/pms/holding/kitchen",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/acme/co-acme/pms/holding/kitchen".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/front/acme/co-acme/pms/holding/kitchen".to_owned())
                )
            ),
            None
        );
        let kitchen = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/kitchen".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Link(Link::Today), &kitchen),
            Some((Screen::Home, None))
        );
        assert_eq!(
            follow(&Entry::Link(Link::Shifts), &kitchen),
            Some((Screen::Home, None))
        );
        assert_eq!(follow(&Entry::Nav, &Entry::Unavailable), None);
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_rooms(path: &str, slug: &str) -> Entry"));
        assert!(source.contains("return entry_for_front_rooms(path, slug);"));
        assert!(source.contains("Entry::Nav | Entry::Unavailable => Screen::Home"));
    }

    #[test]
    fn front_branch_department_shifts_receipts_denied_in_pms_scope() {
        let valid = "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview";
        assert_eq!(entry_for("acme", Some(valid.to_owned())), Entry::Unavailable);
        assert_eq!(follow(&Entry::Nav, &entry_for("acme", Some(valid.to_owned()))), None);
        for raw in [
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview?recordSection=overview",
            "/front/other/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview",
            "/front//co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/PMS/branches/main/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/%70ms/branches/main/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme//pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co%2Facme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/a..b/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/a..b/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/../departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/%2e%2e/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/has space/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/a..b/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/../shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/has space/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/has space/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview/",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        for raw in [
            format!("/front/acme/{}/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview", "x".repeat(129)),
            format!("/front/acme/co-acme/pms/branches/{}/departments/front-desk/shifts/receipts/r-1/overview", "x".repeat(129)),
            format!("/front/acme/co-acme/pms/branches/main/departments/{}/shifts/receipts/r-1/overview", "x".repeat(129)),
            format!("/front/acme/co-acme/pms/branches/main/departments/front-desk/shifts/receipts/{}/overview", "x".repeat(129)),
        ] {
            assert_eq!(entry_for("acme", Some(raw)), Entry::Unavailable);
        }
        assert_eq!(entry_for("", Some("/front//co-acme/pms/branches/main/departments/front-desk/shifts/receipts/r-1/overview".to_owned())), Entry::Unavailable);
        assert_eq!(entry_for("beacon", Some(valid.to_owned())), Entry::Unavailable);
        assert_eq!(entry_for("acme", Some("/front/acme/co-acme/pms/departments/front-desk/shifts/receipts/r-1/overview".to_owned())), Entry::Unavailable);
        assert_eq!(entry_for("acme", Some("/front/acme/co-acme/pms/departments/front-desk/shifts".to_owned())), Entry::Link(Link::Shifts));
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_department_shifts_receipts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_department_shifts_receipts(path, slug)"));
    }

    #[test]
    fn front_holding_shifts_receipts_denied_in_pms_scope() {
        let valid = "/front/acme/co-acme/pms/holding/shifts/receipts/r-1/overview";
        assert_eq!(entry_for("acme", Some(valid.to_owned())), Entry::Unavailable);
        assert_eq!(follow(&Entry::Nav, &entry_for("acme", Some(valid.to_owned()))), None);
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pos/holding/shifts/receipts/r-1/overview".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/front/other/co-acme/pms/holding/shifts/receipts/r-1/overview",
            "/front//co-acme/pms/holding/shifts/receipts/r-1/overview",
            "/front/acme//pms/holding/shifts/receipts/r-1/overview",
            "/front/acme/co acme/pms/holding/shifts/receipts/r-1/overview",
            "/front/acme/co%2Facme/pms/holding/shifts/receipts/r-1/overview",
            "/front/acme/a..b/pms/holding/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/holding/shifts/receipts",
            "/front/acme/co-acme/pms/holding/shifts/receipts/r-1",
            "/front/acme/co-acme/pms/holding/shifts/receipts/r-1/details",
            "/front/acme/co-acme/pms/holding/shifts/receipts/r-1/Overview",
            "/front/acme/co-acme/pms/holding/shifts/receipts/r-1/overview ",
            "/front/acme/co-acme/pms/holding/shifts/receipts/r-1/",
            "/front/acme/co-acme/pms/holding/shifts/receipts/r%2F1/overview",
            "/front/acme/co-acme/pms/holding/shifts/receipts/%2e%2e/overview",
            "/front/acme/co-acme/pms/holding/shifts/receipts/a..b/overview",
            "/front/acme/co-acme/pms/holding/shifts/receipts/has space/overview",
            "/front/acme/co-acme/pms/holding/shifts/receipts/r-1/overview/extra",
            "/front/acme/co-acme/pms/holding/shifts/receipts/r-1/overview/",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        for raw in [
            format!("/front/acme/{}/pms/holding/shifts/receipts/r-1/overview", "x".repeat(129)),
            format!("/front/acme/co-acme/pms/holding/shifts/receipts/{}/overview", "x".repeat(129)),
        ] {
            assert_eq!(entry_for("acme", Some(raw)), Entry::Unavailable);
        }
        assert_eq!(entry_for("", Some("/front//co-acme/pms/holding/shifts/receipts/r-1/overview".to_owned())), Entry::Unavailable);
        assert_eq!(entry_for("beacon", Some(valid.to_owned())), Entry::Unavailable);
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/holding/shifts".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/front/acme/co-acme/pms/holding/shifts".to_owned()))
            ),
            None
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pos/holding/shifts".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/front/other/co-acme/pms/holding/shifts",
            "/front//co-acme/pms/holding/shifts",
            "/front/acme//pms/holding/shifts",
            "/front/acme/co acme/pms/holding/shifts",
            "/front/acme/co-acme/pms/holding/shifts/",
            "/front/acme/co-acme/pms/holding/shifts/extra",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(entry_for("", Some("/front//co-acme/pms/holding/shifts".to_owned())), Entry::Unavailable);
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/front/acme/{}/pms/holding/shifts", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn holding_reservations_entry_opens_reservations_record_after_scope_checks() {
        let valid = "/holdings/acme/pms/reservations/records/pms_entry/entry-1/overview";
        let linked = Entry::Link(Link::ReservationsRecord(
            "pms_entry".to_owned(),
            "entry-1".to_owned(),
        ));
        assert_eq!(entry_for("acme", Some(valid.to_owned())), linked);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pms/reservations/records/pms_entry/entry-1/overview".to_owned())
            ),
            linked
        );
        assert_eq!(
            follow(&Entry::Nav, &linked),
            Some((Screen::Reservations, Some(Link::ReservationsRecord(
                "pms_entry".to_owned(),
                "entry-1".to_owned()
            ))))
        );
        for raw in [
            "/holdings/other/pms/reservations/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/reservations/records/pms_entry/entry-1/details",
            "/holdings/acme/pms/reservations/records/pms_entry/entry-1",
            "/holdings/acme/pms/reservations/records/pms_entry",
            "/holdings/acme/pms/reservations/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/pms/reservations/records/pms_entry/entry-1/overview/",
            "/holdings/acme/pms/reservations/records/pms_entry/has%20space/overview",
            "/holdings/acme/pms/reservations/records/pms_entry/%2e%2e/overview",
            "/holdings/acme/pms/reservations/records/pms_entry/a..b/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/reservations/records/pms_entry/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pms/reservations/records/pms_entry/entry-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reservations/records/pms_record/stay-1/overview".to_owned())),
            Entry::Link(Link::ReservationsRecord(
                "pms_record".to_owned(),
                "stay-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reservations/records/pms_hotel_sources/sources-1/overview".to_owned())),
            Entry::Link(Link::ReservationsRecord(
                "pms_hotel_sources".to_owned(),
                "sources-1".to_owned()
            ))
        );
        let hotel_linked = Entry::Link(Link::ReservationsRecord(
            "pms_hotel_record".to_owned(),
            "hotel-1".to_owned(),
        ));
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reservations/records/pms_hotel_record/hotel-1/overview".to_owned())),
            hotel_linked
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/reservations/records/pms_hotel_record/hotel-1/overview".to_owned())),
            hotel_linked
        );
        assert_eq!(
            follow(&Entry::Nav, &hotel_linked),
            Some((Screen::Reservations, Some(Link::ReservationsRecord(
                "pms_hotel_record".to_owned(),
                "hotel-1".to_owned()
            ))))
        );
        for raw in [
            "/holdings/other/pms/reservations/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/reservations/records/pms_hotel_record/hotel-1/details",
            "/holdings/acme/pms/reservations/records/pms_hotel_record/hotel-1/overview/extra",
            "/holdings/acme/pms/reservations/records/pms_hotel_record/has%20space/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/reservations/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_reservations_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_reservations_record(path, slug)"));
        assert!(source.contains("Link::ReservationsRecord(..) => Screen::Reservations"));
        assert!(source.contains("Entry::Link(Link::ReservationsRecord(..)) => Screen::Reservations"));
        assert!(source.contains("ReservationsRecordSection(port.0, slug, id, kind, \"overview\".to_owned())"));
    }

    #[test]
    fn takeover22_pms_records_and_branch_scope_fail_closed() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/reservations/records/pms_hotel_sources/sources-1/details".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/pms/reservations/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/approvals/records/pms_record/stay-1/details".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/pms/approvals/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/front-desk/history".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/front-desk/history/receipts/r-1/overview".to_owned())
            ),
            Entry::Link(Link::HistoryReceipt("r-1".to_owned()))
        );
        for raw in [
            "/front/acme/co-acme/pos/departments/front-desk/history/receipts/r-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/history/receipts/r-1/details",
            "/front/other/co-acme/pms/departments/front-desk/history/receipts/r-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/history/receipts/a..b/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &Entry::Link(Link::HistoryReceipt("r-1".to_owned()))
            ),
            Some((
                Screen::History,
                Some(Link::HistoryReceipt("r-1".to_owned()))
            ))
        );
        let session = vec!["branches/main".to_owned()];
        assert!(night_location_ok(&Some("branches/main".to_owned()), &session));
        assert!(!night_location_ok(&Some("branches/north".to_owned()), &session));
        assert!(night_location_ok(&Some(String::new()), &session));
        assert!(night_location_ok(&None, &session));
        assert!(!night_location_ok(&Some("branches/main".to_owned()), &[]));
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_department_history(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_department_history(path, slug)"));
        assert!(source.contains("HistoryReceiptRecordSection(port.0, slug, \"pms\".to_owned(), id, \"overview\".to_owned())"));
        assert!(source.contains("fn night_location_ok(linked: &Option<String>, session: &[String]) -> bool"));
        assert!(source.contains("night_location_ok(&linked_night_location, &locations)"));
    }

    #[test]
    fn front_branch_sale_receipts_denied_in_pms_scope() {
        let valid = "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/overview";
        assert_eq!(entry_for("acme", Some(valid.to_owned())), Entry::Unavailable);
        assert_eq!(follow(&Entry::Nav, &entry_for("acme", Some(valid.to_owned()))), None);
        for raw in [
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/overview?recordSection=overview",
            "/front/other/co-acme/pms/branches/main/sale/receipts/r-1/overview",
            "/front//co-acme/pms/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/PMS/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/%70ms/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/%70os/branches/main/sale/receipts/r-1/overview",
            "/front/acme//pms/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co acme/pms/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co%2Facme/pms/branches/main/sale/receipts/r-1/overview",
            "/front/acme/a..b/pms/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/a..b/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/../sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/%2e%2e/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/has space/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/sale/receipts",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/details",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/%6fverview",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/has space/overview",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/overview/",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        for raw in [
            format!("/front/acme/{}/pms/branches/main/sale/receipts/r-1/overview", "x".repeat(129)),
            format!("/front/acme/co-acme/pms/branches/{}/sale/receipts/r-1/overview", "x".repeat(129)),
            format!("/front/acme/co-acme/pms/branches/main/sale/receipts/{}/overview", "x".repeat(129)),
        ] {
            assert_eq!(entry_for("acme", Some(raw)), Entry::Unavailable);
        }
        assert_eq!(entry_for("", Some("/front//co-acme/pms/branches/main/sale/receipts/r-1/overview".to_owned())), Entry::Unavailable);
        assert_eq!(entry_for("beacon", Some(valid.to_owned())), Entry::Unavailable);
        assert_eq!(entry_for("acme", Some("/front/acme/co-acme/pms/departments/front-desk/sale/receipts/r-1/overview".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/front/acme/co-acme/pms/branches/main/sale".to_owned())), Entry::Nav);
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_branch_sale_receipts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_branch_sale_receipts(path, slug)"));
    }

    #[test]
    fn front_holding_sale_receipts_denied_in_pms_scope() {
        let valid = "/front/acme/co-acme/pms/holding/sale/receipts/r-1/overview";
        assert_eq!(entry_for("acme", Some(valid.to_owned())), Entry::Unavailable);
        assert_eq!(follow(&Entry::Nav, &entry_for("acme", Some(valid.to_owned()))), None);
        for raw in [
            "/front/acme/co-acme/pos/holding/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1/overview?recordSection=overview",
            "/front/other/co-acme/pms/holding/sale/receipts/r-1/overview",
            "/front//co-acme/pms/holding/sale/receipts/r-1/overview",
            "/front/acme/co-acme/PMS/holding/sale/receipts/r-1/overview",
            "/front/acme/co-acme/%70ms/holding/sale/receipts/r-1/overview",
            "/front/acme/co-acme/%70os/holding/sale/receipts/r-1/overview",
            "/front/acme//pms/holding/sale/receipts/r-1/overview",
            "/front/acme/co acme/pms/holding/sale/receipts/r-1/overview",
            "/front/acme/co%2Facme/pms/holding/sale/receipts/r-1/overview",
            "/front/acme/a..b/pms/holding/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/holding/sale/receipts",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1/details",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1/Overview",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1/over%76iew",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1/%6fverview",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1/",
            "/front/acme/co-acme/pms/holding/sale/receipts/r%2F1/overview",
            "/front/acme/co-acme/pms/holding/sale/receipts/%2e%2e/overview",
            "/front/acme/co-acme/pms/holding/sale/receipts/a..b/overview",
            "/front/acme/co-acme/pms/holding/sale/receipts/has space/overview",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1/overview/extra",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1/overview/",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        for raw in [
            format!("/front/acme/{}/pms/holding/sale/receipts/r-1/overview", "x".repeat(129)),
            format!("/front/acme/co-acme/pms/holding/sale/receipts/{}/overview", "x".repeat(129)),
        ] {
            assert_eq!(entry_for("acme", Some(raw)), Entry::Unavailable);
        }
        assert_eq!(entry_for("", Some("/front//co-acme/pms/holding/sale/receipts/r-1/overview".to_owned())), Entry::Unavailable);
        assert_eq!(entry_for("beacon", Some(valid.to_owned())), Entry::Unavailable);
        assert_eq!(entry_for("acme", Some("/front/acme/co-acme/pms/departments/front-desk/sale/receipts/r-1/overview".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/front/acme/co-acme/pms/holding/sale".to_owned())), Entry::Unavailable);
        assert_eq!(follow(&Entry::Nav, &entry_for("acme", Some("/front/acme/co-acme/pms/holding/sale".to_owned()))), None);
        for raw in [
            "/front/other/co-acme/pms/holding/sale",
            "/front/acme/co-acme/pos/holding/sale",
            "/front/acme/co-acme/erp/holding/sale",
            "/front/acme/co-acme/pms/holding/sale/",
            "/front/acme/co-acme/pms/holding/sale/extra",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(entry_for("", Some("/front/acme/co-acme/pms/holding/sale".to_owned())), Entry::Unavailable);
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_holding_sale_receipts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_holding_sale_receipts(path, slug)"));
    }

    #[test]
    fn front_reservations_link_opens_reservations_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/reservations",
            "/front/acme/co-acme/pms/branches/main/reservations?queue=arrivals",
            "/front/acme/co-acme/pms/departments/front-desk/reservations",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/reservations",
            "/front/acme/co-acme/pms/holding/reservations",
            "/front/acme/co-acme/pms/reservations",
            "/front/acme/co-acme/pms/reservations?queue=arrivals",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Reservations),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/ops/reservations".to_owned())
            ),
            Entry::Link(Link::Reservations)
        );
        let nav = entry_for("acme", None);
        let reservations = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/reservations".to_owned()),
        );
        assert_eq!(
            follow(&nav, &reservations),
            Some((Screen::Reservations, Some(Link::Reservations)))
        );
        assert_eq!(follow(&reservations, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&reservations, &Entry::Unavailable), None);
        for raw in [
            "/front/other/co-acme/pms/branches/main/reservations",
            "/front//co-acme/pms/branches/main/reservations",
            "/front/acme/co-acme/pos/branches/main/reservations",
            "/front/acme/co-acme/PMS/branches/main/reservations",
            "/front/acme/co-acme/%70ms/branches/main/reservations",
            "/front/acme//pms/branches/main/reservations",
            "/front/acme/co acme/pms/branches/main/reservations",
            "/front/acme/co%2Facme/pms/branches/main/reservations",
            "/front/acme/a..b/pms/branches/main/reservations",
            "/front/acme/co-acme/pms/branches//reservations",
            "/front/acme/co-acme/pms/branches/has space/reservations",
            "/front/acme/co-acme/pms/branches/../reservations",
            "/front/acme/co-acme/pms/branches/a..b/reservations",
            "/front/acme/co-acme/pms/branches/%2e%2e/reservations",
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
                    "/front/acme/co-acme/pms/branches/{}/reservations",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/{}/pms/branches/main/reservations",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/branches/main/reservations".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/reservations".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/front/other/co-acme/pms/departments/front-desk/reservations",
            "/front/other/co-acme/pms/holding/reservations",
            "/front/other/co-acme/pms/reservations",
            "/front/acme/co-acme/pos/departments/front-desk/reservations",
            "/front/acme/co-acme/pos/reservations",
            "/front/acme//pms/departments/front-desk/reservations",
            "/front/acme/co acme/pms/holding/reservations",
            "/front/acme/co-acme/pms/departments//reservations",
            "/front/acme/co-acme/pms/departments/has space/reservations",
            "/front/acme/co-acme/pms/departments/../reservations",
            "/front/acme/co-acme/pms/departments/%2e%2e/reservations",
            "/front/acme/co-acme/pms/branches/main/departments/a..b/reservations",
            "/front/acme/co-acme/pms/branches/../departments/front-desk/reservations",
            "/front/acme/co-acme/pms/branches/reservations",
            "/front/acme/co-acme/pms/departments/reservations",
            "/front/acme/co-acme/pms/holding/extra/reservations",
            "/front/acme/co-acme/pms/branches/main/extra/reservations",
            "/front/acme/co-acme/pms/unknown/x/reservations",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            format!(
                "/front/acme/co-acme/pms/departments/{}/reservations",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/co-acme/pms/branches/main/departments/{}/reservations",
                "x".repeat(129)
            ),
            format!(
                "/front/acme/{}/pms/holding/reservations",
                "x".repeat(129)
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw)),
                Entry::Unavailable
            );
        }
        for raw in [
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/holding/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/reservations/records/pms_record/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::ReservationsRecord(
                    "pms_record".to_owned(),
                    "r-1".to_owned()
                )),
                "{raw}"
            );
        }
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_reservations(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_reservations(path, slug)"));
        assert!(source.contains("Link::Reservations => Screen::Reservations"));
        assert!(source.contains("Entry::Link(Link::Reservations) => Screen::Reservations"));
        assert!(source.contains("ReservationsView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn front_reservations_record_link_opens_typed_records_after_all_scope_checks() {
        for raw in [
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_hotel_record/hotel-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_hotel_record/hotel-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/front-desk/reservations/records/pms_hotel_record/hotel-1/overview?tab=setup",
            "/front/acme/co-acme/pms/holding/reservations/records/pms_hotel_record/hotel-1/overview",
            "/front/acme/co-acme/pms/reservations/records/pms_hotel_record/hotel-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::ReservationsRecord(
                    "pms_hotel_record".to_owned(),
                    "hotel-1".to_owned()
                )),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/front/beacon/co-beacon/pms/branches/north/reservations/records/pms_record/stay-9/overview".to_owned())
            ),
            Entry::Link(Link::ReservationsRecord(
                "pms_record".to_owned(),
                "stay-9".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::ReservationsRecord(
                "pms_record".to_owned(),
                "x".repeat(128)
            ))
        );
        let nav = entry_for("acme", None);
        let stay = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/stay-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &stay),
            Some((Screen::Reservations, Some(Link::ReservationsRecord(
                "pms_record".to_owned(),
                "stay-1".to_owned()
            ))))
        );
        let hotel = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/reservations/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &hotel),
            Some((Screen::Reservations, Some(Link::ReservationsRecord(
                "pms_hotel_record".to_owned(),
                "hotel-1".to_owned()
            ))))
        );
        assert_eq!(follow(&stay, &Entry::Unavailable), None);
        for kind in ["pms_entry", "pms_hotel_sources"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/branches/main/reservations/records/{kind}/stay-1/overview"
                    ))
                ),
                Entry::Link(Link::ReservationsRecord(
                    kind.to_owned(),
                    "stay-1".to_owned()
                )),
                "{kind}"
            );
        }
        for raw in [
            "/front/other/co-acme/pms/branches/main/reservations/records/pms_record/stay-1/overview",
            "/front//co-acme/pms/branches/main/reservations/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pos/branches/main/reservations/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/PMS/branches/main/reservations/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/%70ms/branches/main/reservations/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/stay-1/details",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/stay-1/Overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/stay-1/overview ",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/stay-1/",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/stay-1",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/stay-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/reservations/records/bogus/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pos_sale/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/PmsRecord/stay-1/overview",
            "/front/acme//pms/branches/main/reservations/records/pms_record/stay-1/overview",
            "/front/acme/co acme/pms/branches/main/reservations/records/pms_record/stay-1/overview",
            "/front/acme/a..b/pms/branches/main/reservations/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches//reservations/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/has space/reservations/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/../reservations/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record//overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/has space/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/../overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/reservations/records",
            "/front/acme/co-acme/pms/unknown/x/reservations/records/pms_record/stay-1/overview",
            "/front/acme/co-acme/pms/holding/extra/reservations/records/pms_record/stay-1/overview",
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
                    "/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/branches/main/reservations/records/pms_record/stay-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/branches/main/reservations/records/pms_record/stay-1/overview".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_reservations(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("StayRecord(port.0, slug, id)"));
        assert!(source.contains("HotelSetupRecordSection(port.0, slug, id, \"overview\".to_owned())"));
    }

    #[test]
    fn front_holding_reservations_decodes_scope_and_record_activation() {
        for raw in [
            "/front/ac%6De/co%2Dacme/pms/holding/reservations",
            "/front/acme/co-acme/pms/holding/reservations?queue=arrivals",
            "/front/acme/co-acme/pms/holding/%72eservations",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Reservations),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &entry_for("acme", None),
                &entry_for(
                    "acme",
                    Some("/front/ac%6De/co%2Dacme/pms/holding/reservations".to_owned())
                )
            ),
            Some((Screen::Reservations, Some(Link::Reservations)))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/holding/reservations/records/pms_record/r%2D1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReservationsRecord(
                "pms_record".to_owned(),
                "r-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/holding/%72eservations/%72ecords/pms_record/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReservationsRecord(
                "pms_record".to_owned(),
                "r-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/holding/reservations/records/pms_hotel_record/hotel%2D1/over%76iew"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReservationsRecord(
                "pms_hotel_record".to_owned(),
                "hotel-1".to_owned()
            ))
        );
        for kind in ["pms_entry", "pms_hotel_sources"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/holding/reservations/records/{kind}/r-1/overview"
                    ))
                ),
                Entry::Link(Link::ReservationsRecord(
                    kind.to_owned(),
                    "r-1".to_owned()
                )),
                "{kind}"
            );
        }
        for raw in [
            "/front/acme/co%2Facme/pms/holding/reservations",
            "/front/acme/%20co-acme/pms/holding/reservations",
            "/front/acme/co%zz-acme/pms/holding/reservations",
            "/front/acme/co-acme/%70ms/holding/reservations",
            "/front/beac%6Fn/co-acme/pms/holding/reservations",
            "/front/acme/co-acme/pms/holding/reservations/records/pms_record/%2e%2e/overview",
            "/front/acme/co-acme/pms/holding/reservations/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/holding/reservations/records/pms_record/r-1/%6fverviewx",
            "/front/acme/co-acme/pms/holding/reservations/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/holding/reservations/records/pms_record/r-1/overview%2Fextra",
            "/front/beac%6Fn/co-acme/pms/holding/%72eservations",
            "/front/acme/co-acme/pms/branches/%zz/%72eservations",
            "/front/acme/co-acme/pms/holding/%72eservations/%72ecords/pms_record/r%2F1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn front_department_shifts_link_opens_cashier_after_scope_checks() {
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/departments/front-desk/shifts".to_owned())),
            Entry::Link(Link::Shifts)
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pms/departments/front-desk/shifts?tab=open".to_owned())),
            Entry::Link(Link::Shifts)
        );
        assert_eq!(
            entry_for("beacon", Some("/front/beacon/co-beacon/pms/departments/operations/shifts".to_owned())),
            Entry::Link(Link::Shifts)
        );
        let nav = entry_for("acme", None);
        let shifts = entry_for("acme", Some("/front/acme/co-acme/pms/departments/front-desk/shifts".to_owned()));
        assert_eq!(follow(&nav, &shifts), Some((Screen::Cashier, Some(Link::Shifts))));
        for raw in [
            "/front/other/co-acme/pms/departments/front-desk/shifts",
            "/front/acme/co-acme/pos/departments/front-desk/shifts",
            "/front/acme/co-acme/PMS/departments/front-desk/shifts",
            "/front/acme/co acme/pms/departments/front-desk/shifts",
            "/front/acme/co-acme/pms/departments/has space/shifts",
            "/front/acme/co-acme/pms/departments/../shifts",
            "/front/acme/co-acme/pms/departments/front-desk/shifts/",
            "/front/acme/co-acme/pms/departments/front-desk/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/shifts/extra",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for("beacon", Some("/front/acme/co-acme/pms/departments/front-desk/shifts".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/departments/front-desk/shifts".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_front_department_shifts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_front_department_shifts(path, slug)"));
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
        assert_eq!(mount.matches("let mut http = HttpPmsPort::new").count(), 1);
        assert_eq!(mount.matches("HttpPmsPort::new").count(), 2);
        assert_eq!(mount.matches("use_route_tick()").count(), 1);
        let memo_at = mount.find("use_signal({").expect("port memo");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let scope_at = mount
            .find("current.0.as_ref() != Some(&scope) || current.1.is_none()")
            .expect("scope check");
        let port_at = mount.find("let mut http = HttpPmsPort::new").expect("port");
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
    fn holding_scope_front_choice_requires_holding_work_without_branch() {
        let work = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            None,
            None,
            None,
        )
        .with_company(
            Some("acme-co".to_owned()),
            Some("acme-co".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        let context = erpx_client::Context::new("acme-co", "as-7", 4, 2, None, None)
            .expect("holding context");
        assert!(front_choices(&context, Some(&work), "acme").is_empty());
        assert!(front_locations(&context, Some(&work), "acme").is_empty());
        let choice =
            holding_front_choice(&context, Some(&work), "acme").expect("holding choice");
        assert_eq!(choice.id, "acme-co");
        assert_eq!(choice.slug, "acme-co");
        assert_eq!(choice.label, "Acme Corporation");
        assert_eq!(choice.holding, "acme");
        let branched = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            Some("bangkok".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("acme-co".to_owned()),
            Some("acme-co".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        assert!(holding_front_choice(&context, Some(&branched), "acme").is_none());
        let foreign =
            erpx_client::Context::new("co-south", "as-7", 4, 2, None, None).expect("foreign");
        assert!(holding_front_choice(&foreign, Some(&work), "acme").is_none());
        let invalid = erpx_client::WorkContext::new(
            false,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            None,
            None,
            None,
        )
        .with_company(
            Some("acme-co".to_owned()),
            Some("acme-co".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        assert!(holding_front_choice(&context, Some(&invalid), "acme").is_none());
        assert!(holding_front_choice(&context, None, "acme").is_none());
        assert!(holding_front_choice(&context, Some(&work), "").is_none());
        assert!(holding_front_choice(&context, Some(&work), "Bad Slug").is_none());
        let expired = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            None,
            None,
            Some(1),
        )
        .with_company(
            Some("acme-co".to_owned()),
            Some("acme-co".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        assert!(holding_front_choice(&context, Some(&expired), "acme").is_none());
        let bad_slug = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            None,
            None,
            None,
        )
        .with_company(
            Some("acme-co".to_owned()),
            Some("Bad Slug".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        assert!(holding_front_choice(&context, Some(&bad_slug), "acme").is_none());
        let bad_company = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            None,
            None,
            None,
        )
        .with_company(
            Some("acme-co\u{1}".to_owned()),
            Some("acme-co".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        assert!(holding_front_choice(&context, Some(&bad_company), "acme").is_none());
        let locations = vec!["branches/bangkok".to_owned()];
        assert_eq!(
            front_decision(vec![choice], "acme-co", None, &locations, false),
            FrontAccess::Redirect("/acme/acme-co".to_owned())
        );
        assert_eq!(
            front_decision(
                vec![holding_front_choice(&context, Some(&work), "acme").expect("choice")],
                "acme-co",
                None,
                &[],
                false
            ),
            FrontAccess::Denied
        );
    }

    #[test]
    fn holding_locations_fetch_receives_validated_context_work_and_denied() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        let memo_at = mount.find("let gate_context").expect("gate context");
        let memo_end = mount
            .find("let Gate::Open(context) = opened")
            .expect("gate destructure");
        let memo = &mount[memo_at..memo_end];
        assert!(memo.contains("Gate::Open(context) => Some(context.clone())"));
        assert!(memo.contains("holding_locations_memo"));
        assert!(memo.contains("live_window_locations("));
        assert!(memo.contains("context, &work, denied"));
        assert!(!memo.contains("company_id()"));
        let fetch_at = mount.find("live_window_locations(").expect("holding fetch");
        let front_at = mount.find("front_decision(").expect("front decision");
        assert!(memo_at < fetch_at && fetch_at < front_at);
        assert_eq!(mount.matches("live_window_locations(").count(), 1);
        assert!(
            mount.contains("holding_front_choice(&context, work.as_ref(), &stand.slug).is_some()")
        );
    }

    #[test]
    fn holding_presenter_pms_layout_scopes_to_the_holding_slug() {
        for raw in [
            "/holdings/acme/_presenters/pms",
            "/holdings/acme/_presenters/pms?tab=home",
            "/holdings/acme/_presenters/pms#top",
            "/holdings/%61cme/_presenters/pms",
            "/holdings/acme/_presenters/pms/import",
            "/holdings/acme/_presenters/pms/documents/doc-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/_presenters/pms".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/holdings/beacon/_presenters/pms",
            "/holdings/beacon/_presenters/pms/import",
            "/holdings//_presenters/pms",
            "/holdings/acme%2Fevil/_presenters/pms",
            "/holdings/../_presenters/pms",
            "/holdings/acme%20/_presenters/pms",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings/acme/_presenters/pms".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/_presenters/other".to_owned())
            ),
            Entry::Nav
        );
        let source = include_str!("pms.rs");
        assert!(source.contains(
            "fn entry_for_holding_presenter_pms(path: &str, slug: &str) -> Option<Entry>"
        ));
        assert!(source.contains("entry_for_holding_presenter_pms(path, slug)"));
    }

    #[test]
    fn front_session_denies_work_from_another_branch_than_the_context() {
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
        let stale = erpx_client::Context::new(
            "co-north",
            "as-7",
            4,
            2,
            Some("north".to_owned()),
            None,
        )
        .expect("stale branch context");
        assert!(front_choices(&stale, Some(&work), "acme").is_empty());
        assert!(front_locations(&stale, Some(&work), "acme").is_empty());
        assert_eq!(
            front_decision(
                front_choices(&stale, Some(&work), "acme"),
                stale.company(),
                None,
                &front_locations(&stale, Some(&work), "acme"),
                false
            ),
            FrontAccess::Denied
        );
        let plain = erpx_client::Context::new("co-north", "as-7", 4, 2, None, None)
            .expect("plain context");
        assert_eq!(
            front_locations(&plain, Some(&work), "acme"),
            vec!["branches/main".to_owned()]
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn work_in_scope("));
        assert!(source.contains("work_in_scope(&context, work)"));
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
        assert!(front_access_entry(Some("/front-access")));
        assert!(front_access_entry(Some("/front-access/")));
        assert!(front_access_entry(Some("/front-access?choose=1")));
        assert!(front_access_entry(Some("/front-access#top")));
        assert!(!front_access_entry(Some("/front-access/bogus")));
        assert!(!front_access_entry(Some("/front-access/login")));
        assert!(!front_access_entry(Some("/login")));
        assert!(!front_access_entry(None));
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
        assert!(source.contains("fn front_access_entry(raw: Option<&str>) -> bool"));
        assert!(source.contains("FrontAccessScreen(scoped, remembered_front(), locations.clone(), front_choose(raw_route(&slug).as_deref()), None)"));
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
    fn front_notifications_routes_carry_company_and_explicit_location() {
        for (raw, location) in [
            ("/front/acme/north/pms/notifications", ""),
            ("/front/acme/north/pms/holding/notifications", "holding"),
            (
                "/front/acme/north/pms/branches/main/notifications",
                "branches/main",
            ),
            (
                "/front/acme/north/pms/departments/front-desk/notifications",
                "departments/front-desk",
            ),
            (
                "/front/acme/north/pms/branches/main/departments/front-desk/notifications",
                "branches/main/departments/front-desk",
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Notifications(
                    "north".to_owned(),
                    location.to_owned()
                )),
                "{raw}"
            );
        }
        for raw in [
            "/front/beacon/north/pms/branches/main/notifications",
            "/front/acme/north/pos/branches/main/notifications",
            "/front/acme/north/PMS/branches/main/notifications",
            "/front/acme/north/pms/branches/../notifications",
            "/front/acme/north/pms/branches/has space/notifications",
            "/front/acme/north/pms/branches//notifications",
            "/front/acme/north/pms/branch/main/notifications",
            "/front/acme/north/pms/holding/branches/main/notifications",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/front/acme/north/pms/notifications".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn front_notifications_route_shows_only_for_the_session_company_and_location() {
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
        let locations = front_locations(&context, Some(&work), "acme");
        assert_eq!(
            front_notifications_decision("pms", "acme", "north", &choices, &["branches/main"], None),
            FrontNotifications::Show {
                back_href: "/acme/north/branches/main/".to_owned(),
                inbox_href: "/holdings/acme/inbox?tab=updates".to_owned(),
            }
        );
        assert_eq!(
            front_notifications_decision("pms", "acme", "south", &choices, &["branches/main"], None),
            FrontNotifications::NotFound
        );
        let location_refs: Vec<&str> = locations.iter().map(String::as_str).collect();
        assert_eq!(
            front_notifications_decision("pos", "acme", "north", &choices, &location_refs, None),
            FrontNotifications::NotFound
        );
        assert_eq!(
            front_notifications_decision("pms", "acme", "north", &[], &[], None),
            FrontNotifications::Denied
        );
        let entry = entry_for(
            "acme",
            Some("/front/acme/north/pms/branches/main/notifications".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &entry),
            Some((Screen::Notifications, Some(Link::Notifications(
                "north".to_owned(),
                "branches/main".to_owned()
            ))))
        );
    }

    #[test]
    fn notification_locations_require_session_authorization() {
        let session = vec!["branches/main".to_owned()];
        assert_eq!(
            notification_locations(
                &Some(("north".to_owned(), "branches/main".to_owned())),
                &session
            ),
            vec!["branches/main".to_owned()]
        );
        assert_eq!(
            notification_locations(
                &Some(("north".to_owned(), "branches/other".to_owned())),
                &session
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            notification_locations(&Some(("north".to_owned(), "holding".to_owned())), &session),
            Vec::<String>::new()
        );
        assert_eq!(
            notification_locations(&Some(("north".to_owned(), String::new())), &session),
            session
        );
        assert_eq!(notification_locations(&None, &session), session);
        assert_eq!(
            notification_locations(
                &Some(("north".to_owned(), "branches/main".to_owned())),
                &[]
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn standalone_entry_route_consults_the_scoped_front_decision_before_the_port() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let front_at = mount.find("front_decision(").expect("front decision");
        let port_at = mount.find("let mut http = HttpPmsPort::new").expect("port");
        let denied_at = mount.find("FrontAccess::Denied if active").expect("denied front");
        assert!(gate_at < front_at && front_at < port_at && port_at < denied_at);
        assert_eq!(mount.matches("front_decision(").count(), 1);
        assert!(mount.contains("front_choices(&context, work.as_ref(), &stand.slug)"));
        assert!(mount.contains("remembered_front()"));
        assert!(mount.contains("front_locations(&context, work.as_ref(), &stand.slug)"));
        assert!(mount.contains("live_window_context(&base, &slug, &headers)"));
        assert!(mount.contains("with_work_context(work)"));
        assert!(mount.contains("FRONT_NO_LOCATION_TEXT"));
        assert!(mount.contains("NotificationsView"));
        assert!(mount.contains("Screen::Notifications"));
        assert!(mount.contains("notifications_company.clone()"));
        assert!(mount.contains("notification_locations(&linked_notifications, &locations)"));
        let picker_at = mount.find("FrontAccess::Picker(companies)").expect("picker front");
        assert!(port_at < denied_at && denied_at < picker_at);
        assert!(mount.contains("front_company_href(choice)"));
        assert!(mount.contains("FrontAccess::Redirect(_)"));
        let production = &source[..tests_at];
        assert!(production.contains("fn front_remembered(raw: &str) -> Option<String>"));
        assert!(production.contains("front_remembered(value)"));
        assert!(production.contains("front_access_decision(scoped, remembered, &paths, choose)"));
        assert!(production.contains("authorized_front_companies(&choices, &[company.to_owned()])"));
        assert!(production.contains("session_front_choice(Some(work), slug)"));
        assert!(production.contains("session.choice.id == context.company()"));
        assert!(!production.contains("holding: slug.to_owned()"));
    }

    #[test]
    fn holding_guests_entry_link_opens_typed_entry_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/guests/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/guests/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/guests/records/pms_entry/entry%2D1/overview",
            "/holdings/%61cme/pms/guests/records/pms_entry/entry-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Entry("entry-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/guests/records/pms_entry/entry-9/overview".to_owned())
            ),
            Entry::Link(Link::Entry("entry-9".to_owned()))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/guests/records/pms_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Accounts, Some(Link::Entry("entry-1".to_owned()))))
        );
        for raw in [
            "/holdings/other/pms/guests/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/guests/records/pms_entry/entry-1/bogus",
            "/holdings/acme/pms/guests/records/pms_entry/entry-1/history",
            "/holdings/acme/pms/guests/records/pms_entry/entry-1/Overview",
            "/holdings/acme/pms/guests/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/pms/guests/records/pms_entry/has space/overview",
            "/holdings/acme/pms/guests/records/pms_entry/entry%2F1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/guests/records/pms_entry/entry-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_guests_sources(path, slug)"));
        assert!(source.contains("\"pms_entry\""));
    }

    #[test]
    fn holding_guests_hotel_record_link_opens_typed_hotel_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/guests/records/pms_hotel_record/hotel-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/guests/records/pms_hotel_record/hotel-9/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/overview?tab=setup".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/guests/records/pms_hotel_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Hotel("x".repeat(128)))
        );
        assert!(id_ok("hotel-1", HOTEL_MAX));
        assert!(id_ok(&"x".repeat(128), HOTEL_MAX));
        assert!(!id_ok(&"x".repeat(129), HOTEL_MAX));
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/pms/acme".to_owned()));
        assert_eq!(follow(&detail, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/guests/records/pms_hotel_record/hotel-1/overview",
            "/holdings/other/@record/pms/guests/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/history",
            "/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/Overview",
            "/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/overview ",
            "/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/",
            "/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/overview/extra",
            "/holdings/acme/@record/pms/guests/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/acme/pms/guests/records/pms_hotel_record/has space/overview",
            "/holdings/acme/pms/guests/records/pms_hotel_record/../overview",
            "/holdings/acme/pms/guests/records/pms_hotel_record/a..b/overview",
            "/holdings/acme/pms/guests/records/pms_hotel_record/%2e%2e/overview",
            "/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/overview/",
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
                    "/holdings/acme/pms/guests/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/guests/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guests/records/pms_hotel_record/hotel-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guests/records/pms_record/hotel-1/overview".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guests/records/pms_entry/hotel-1/overview".to_owned())),
            Entry::Link(Link::Entry("hotel-1".to_owned()))
        );
        for raw in [
            "/holdings/acme/pms/front-desk/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/front-desk/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/rooms/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/hotel%2D1/overview",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/hotel-1/%6Fverview",
            "/holdings/%61cme/pms/rooms/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/guests/records/pms_hotel_record/hotel%2D1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/pms/reports/records/pms_hotel_record/hotel-1/overview",
            "/holdings/other/pms/rooms/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/hotel-1/%62ogus",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/hotel%2F1/overview",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/hotel%zz/overview",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/hotel%2/overview",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/%2e%2e/overview",
            "/holdings/acme/pms/rooms/records/pms_hotel_record/hotel-1/overview/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/rooms/records/pms_hotel_record/hotel-1".to_owned())),
            Entry::Nav
        );
        let front_desk_hotel = entry_for(
            "acme",
            Some("/holdings/acme/pms/front-desk/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            front_desk_hotel,
            Entry::Link(Link::Hotel("hotel-1".to_owned()))
        );
        assert_eq!(front_desk_hotel, detail);
        assert_eq!(follow(&detail, &front_desk_hotel), None);
        let unsupported_hotel = entry_for(
            "acme",
            Some("/holdings/acme/pms/unknown/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(follow(&detail, &unsupported_hotel), None);
        let source = include_str!("pms.rs");
        assert!(source.contains("entry_for_holding_hotel(path, slug)"));
        assert!(source.contains("matches!(area.as_str(), \"guests\" | \"rooms\" | \"approvals\" | \"dashboard\" | \"reports\" | \"guest-accounts\" | \"front-desk\" | \"housekeeping\" | \"cashier\")"));
        assert!(source.contains("fn entry_for_holding_hotel(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("!document_record_section_ok(section)"));
        assert!(source.contains("HotelSetupRecordSection(port.0, slug, id, \"overview\".to_owned())"));
        assert!(source.contains("pms-hotel-{tenant}-{id}"));
    }

    #[test]
    fn holding_approvals_hotel_record_link_opens_typed_hotel_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/approvals/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/%61pprovals/records/pms_hotel_record/hotel-1/overview",
            "/holdings/%61cme/pms/approvals/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel%2D1/overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/%6Fverview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/approvals/records/pms_hotel_record/hotel-9/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/approvals/records/pms_hotel_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Hotel("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/approvals/records/pms_hotel_record/hotel-1/overview",
            "/holdings/other/@record/pms/approvals/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/history",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/settings",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/Overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/overview ",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/overview/extra",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/%62ogus",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/has space/overview",
            "/holdings/acme/pms/%zz/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/../overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/a..b/overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/%2e%2e/overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel%2F1/overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel%zz/overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel%2/overview",
            "/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/overview/",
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
                    "/holdings/acme/pms/approvals/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/approvals/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/approvals/records/pms_hotel_record/hotel-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/approvals/records/pms_record/hotel-1/overview".to_owned())),
            Entry::Link(Link::Stay("hotel-1".to_owned()))
        );
    }

    #[test]
    fn holding_guest_accounts_hotel_record_link_opens_typed_hotel_after_scope_and_section_checks() {
        for raw in [
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/%67uest-accounts/records/pms_hotel_record/hotel-1/overview",
            "/holdings/%61cme/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel%2D1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/%6Fverview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/guest-accounts/records/pms_hotel_record/hotel-9/overview".to_owned())
            ),
            Entry::Link(Link::Hotel("hotel-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Hotel("x".repeat(128)))
        );
        let nav = entry_for("acme", None);
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &detail),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        assert_eq!(follow(&detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview",
            "/holdings/other/@record/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/bogus",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/history",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/settings",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/Overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview ",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview/extra",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/%62ogus",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/has space/overview",
            "/holdings/acme/pms/%zz/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/../overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/a..b/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/%2e%2e/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel%2F1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel%zz/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel%2/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview/",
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
                    "/holdings/acme/pms/guest-accounts/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/guest-accounts/records/pms_hotel_record/hotel-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guest-accounts/records/pms_hotel_record/hotel-1".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn holding_approvals_entry_guest_account_and_night_audit_hotel_records_open_typed_records() {
        for raw in [
            "/holdings/acme/pms/approvals/records/pms_entry/entry-1/overview",
            "/holdings/acme/@record/pms/approvals/records/pms_entry/entry-1/overview",
            "/holdings/%61cme/pms/approvals/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/%61pprovals/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/approvals/records/pms_entry/%65ntry-1/overview",
            "/holdings/acme/pms/approvals/records/pms_entry/entry-1/%6fverview",
            "/holdings/acme/pms/approvals/records/pms_entry/entry-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Entry("entry-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/approvals/records/pms_entry/entry-9/overview".to_owned())
            ),
            Entry::Link(Link::Entry("entry-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/approvals/records/pms_entry/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::Entry("x".repeat(128)))
        );
        for raw in [
            "/holdings/acme/pms/guest-accounts/records/pms_record/account-1/overview",
            "/holdings/acme/@record/pms/guest-accounts/records/pms_record/account-1/overview",
            "/holdings/%61cme/pms/guest-accounts/records/pms_record/account-1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_record/%61ccount-1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_record/account-1/%6fverview",
            "/holdings/acme/pms/guest-accounts/records/pms_record/account-1/overview?tab=folio",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Account("account-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/guest-accounts/records/pms_record/account-9/overview".to_owned())
            ),
            Entry::Link(Link::Account("account-9".to_owned()))
        );
        for raw in [
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/@record/pms/guest-accounts/records/pms_hotel_sources/src-1/overview",
            "/holdings/%61cme/pms/guest-accounts/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/%73rc-1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/src-1/%6fverview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/src-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::AccountHotelSources("src-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/beacon/pms/guest-accounts/records/pms_hotel_sources/src-9/overview".to_owned())
            ),
            Entry::Link(Link::AccountHotelSources("src-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/{}/overview",
                    "x".repeat(128)
                ))
            ),
            Entry::Link(Link::AccountHotelSources("x".repeat(128)))
        );
        for raw in [
            "/holdings/acme/pms/night-audit/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/night-audit/records/pms_hotel_record/hotel-1/overview",
            "/holdings/%61cme/pms/night-audit/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/night-audit/records/pms_hotel_record/%68otel-1/overview",
            "/holdings/acme/pms/night-audit/records/pms_hotel_record/hotel-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        let nav = entry_for("acme", None);
        let entry_detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/approvals/records/pms_entry/entry-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &entry_detail),
            Some((Screen::Accounts, Some(Link::Entry("entry-1".to_owned()))))
        );
        let account_detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/guest-accounts/records/pms_record/account-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &account_detail),
            Some((Screen::Accounts, Some(Link::Account("account-1".to_owned()))))
        );
        let hotel_sources_detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/src-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &hotel_sources_detail),
            Some((Screen::Accounts, Some(Link::AccountHotelSources("src-1".to_owned()))))
        );
        let hotel_detail = entry_for(
            "acme",
            Some("/holdings/acme/pms/night-audit/records/pms_hotel_record/hotel-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &hotel_detail),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        assert_eq!(follow(&entry_detail, &Entry::Unavailable), None);
        for raw in [
            "/holdings/other/pms/approvals/records/pms_entry/entry-1/overview",
            "/holdings/other/@record/pms/approvals/records/pms_entry/entry-1/overview",
            "/holdings/acme/pms/approvals/records/pms_entry/entry-1/details",
            "/holdings/acme/pms/approvals/records/pms_entry/entry-1/Overview",
            "/holdings/acme/pms/approvals/records/pms_entry/entry-1/overview ",
            "/holdings/acme/pms/approvals/records/pms_entry/entry-1/overview/extra",
            "/holdings/acme/pms/approvals/records/pms_entry/has space/overview",
            "/holdings/acme/pms/approvals/records/pms_entry/%2e%2e/overview",
            "/holdings/acme/pms/approvals/records/pms_entry/entry%2F1/overview",
            "/holdings/acme/pms/approvals/record/pms_entry/entry-1/overview",
            "/holdings/other/pms/guest-accounts/records/pms_record/account-1/overview",
            "/holdings/other/@record/pms/guest-accounts/records/pms_record/account-1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_record/account-1/details",
            "/holdings/acme/pms/guest-accounts/records/pms_record/account-1/overview/extra",
            "/holdings/acme/pms/guest-accounts/records/pms_record/%2e%2e/overview",
            "/holdings/other/pms/guest-accounts/records/pms_hotel_sources/src-1/overview",
            "/holdings/other/@record/pms/guest-accounts/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/src-1/details",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/src-1/overview/extra",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/has space/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/%2e%2e/overview",
            "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/a..b/overview",
            "/holdings/acme/pms/guest-accounts/record/pms_record/account-1/overview",
            "/holdings/other/pms/night-audit/records/pms_hotel_record/hotel-1/overview",
            "/holdings/other/@record/pms/night-audit/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/night-audit/records/pms_hotel_record/hotel-1/details",
            "/holdings/acme/pms/night-audit/records/pms_hotel_record/hotel-1/overview/extra",
            "/holdings/acme/pms/night-audit/records/pms_hotel_record/%2e%2e/overview",
            "/holdings/acme/pms/night-audit/records/pms_hotel_record/hotel%2F1/overview",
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
                    "/holdings/acme/pms/approvals/records/pms_entry/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/guest-accounts/records/pms_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pms/night-audit/records/pms_hotel_record/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pms/approvals/records/pms_entry/entry-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "beacon",
                Some("/holdings/acme/pms/approvals/records/pms_entry/entry-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/approvals/records/pms_entry/entry-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guest-accounts/records/pms_record/account-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guest-accounts/records/pms_hotel_sources/src-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/night-audit/records/pms_hotel_record/hotel-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/night-audit/records/pms_record/stay-1/overview".to_owned())),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_approvals_entry(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_approvals_entry(path, slug)"));
        assert!(source.contains("fn entry_for_holding_guest_accounts(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_guest_accounts(path, slug)"));
        assert!(source.contains("GuestAccountRecord(port.0, slug, id)"));
        assert!(source.contains("Entry::Link(Link::Entry(_)) => Screen::Accounts"));
        assert!(source.contains("Entry::Link(Link::Account(_)) => Screen::Accounts"));
        assert!(source.contains("fn AccountHotelSourcesView(port: Port, slug: String, id: String) -> Element"));
        assert!(source.contains("Entry::Link(Link::AccountHotelSources(_)) => Screen::Accounts"));
        assert!(source.contains("Link::AccountHotelSources(_) => Screen::Accounts"));
    }

    #[test]
    fn p05_exit_next_map_routes_open_typed_screens_after_scope_checks() {
        for raw in [
            "/holdings/acme/pms/reports/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/@record/pms/reports/records/pms_hotel_record/hotel-1/overview",
            "/holdings/acme/pms/reports/records/pms_hotel_record/hotel-1/overview?tab=setup",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Hotel("hotel-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/reports/records/pms_hotel_record/hotel-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reports/records/pms_hotel_record/has space/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/reports/records/pms_hotel_record/hotel-1/bogus".to_owned())),
            Entry::Unavailable
        );
        let hotel = entry_for("acme", Some("/holdings/acme/pms/reports/records/pms_hotel_record/hotel-1/overview".to_owned()));
        assert_eq!(
            follow(&entry_for("acme", None), &hotel),
            Some((Screen::Hotel, Some(Link::Hotel("hotel-1".to_owned()))))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/approvals".to_owned())),
            Entry::Link(Link::Accounts)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/approvals".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/approvals".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pms/approvals".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &entry_for("acme", None),
                &entry_for("acme", Some("/holdings/acme/pms/approvals".to_owned()))
            ),
            Some((Screen::Accounts, Some(Link::Accounts)))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/guest-accounts".to_owned())),
            Entry::Link(Link::Accounts)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/guest-accounts".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/guest-accounts".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pms/guest-accounts".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &entry_for("acme", None),
                &entry_for("acme", Some("/holdings/acme/pms/guest-accounts".to_owned()))
            ),
            Some((Screen::Accounts, Some(Link::Accounts)))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pms/documents".to_owned())),
            Entry::Link(Link::Documents)
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/pms/documents".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &entry_for("acme", None),
                &entry_for("acme", Some("/holdings/acme/pms/documents".to_owned()))
            ),
            Some((Screen::Documents, Some(Link::Documents)))
        );
        for raw in [
            "/holdings/acme/pms/front-desk/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/@record/pms/front-desk/records/pms_hotel_sources/src-1/overview",
            "/holdings/other/pms/front-desk/records/pms_hotel_sources/src-1/overview",
            "/holdings/acme/pms/front-desk/records/pms_hotel_sources/has space/overview",
            "/holdings/acme/pms/front-desk/records/pms_hotel_sources/src-1/bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/bogus".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/other".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("beacon", Some("/holdings/acme/@record/pms/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//@record/pms/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/pms/documents/doc-1/overview".to_owned())),
            Entry::Link(Link::Document("doc-1".to_owned(), "overview"))
        );
        let source = include_str!("pms.rs");
        assert!(source.contains("fn entry_for_holding_front_desk_hotel_sources(path: &str, _slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_front_desk_hotel_sources(path, slug)"));
        assert!(source.contains("fn entry_for_holding_record_slot(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_holding_record_slot(path, slug)"));
        assert!(source.contains("Link::Stays => Screen::Stays"));
        assert!(source.contains("Entry::Link(Link::Stays) => Screen::Stays"));
        assert!(source.contains("Link::Documents => Screen::Documents"));
        assert!(source.contains("Entry::Link(Link::Documents) => Screen::Documents"));
        assert!(source.contains("DocumentsView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn role_choice_entry_activates_standalone_and_product_paths() {
        let next = "%2Fholdings%2Facme%2Fpms";
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/pms".to_owned(),
                changed: false,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/pms".to_owned(),
                changed: true,
            }))
        );
        for raw in [
            "/choose-work-role".to_owned(),
            "/choose-work-role?companyId=co-acme".to_owned(),
            format!("/choose-work-role?next={next}"),
            format!("/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fpms".to_owned(),
            "/choose-work-role?companyId=co%20acme&next=%2Fholdings%2Facme%2Fpms".to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fchoose-work-role".to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fpms"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
            format!("/pms/acme/choose-work-role?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let role = entry_for(
            "acme",
            Some(format!("/choose-work-role?companyId=co-acme&next={next}")),
        );
        let Entry::Link(link) = &role else {
            panic!("role entry must link");
        };
        assert_eq!(
            follow(&Entry::Nav, &role),
            Some((Screen::RoleChoice, Some(link.clone())))
        );
        assert_eq!(follow(&role, &role), None);
    }

    #[test]
    fn work_role_result_binds_trusted_company_revision_and_selection() {
        use crate::role_choice::{RoleError, RoleList, RoleOption};
        fn option(id: &str, version: i64, label: &str) -> RoleOption {
            RoleOption {
                id: id.to_owned(),
                version,
                label: label.to_owned(),
                href: "/holdings/acme/pms".to_owned(),
            }
        }
        fn list() -> RoleList {
            RoleList {
                options: vec![
                    option("as-1", 2, "Manager"),
                    option("as-2", 1, "Clerk"),
                    option("as-3", 0, "Stale"),
                    option("as-4", 1, " "),
                ],
                revision: 7,
                selected: Some("as-1".to_owned()),
                selected_version: 2,
                valid: true,
                company: "co-acme".to_owned(),
            }
        }
        let choices = work_role_result(&Ok(list()), "co-acme", "/holdings/acme/pms")
            .expect("bound choices");
        assert_eq!(choices.company_id, "co-acme");
        assert_eq!(choices.revision, 7);
        assert_eq!(choices.selected_id.as_deref(), Some("as-1"));
        assert_eq!(choices.target.as_deref(), Some("/holdings/acme/pms"));
        assert_eq!(
            choices
                .options
                .iter()
                .map(|option| option.assignment_id.as_str())
                .collect::<Vec<_>>(),
            vec!["as-1", "as-2"]
        );
        assert!(choices
            .options
            .iter()
            .all(|option| option.purchase_purpose == "new-work" && !option.source_record));
        let foreign = work_role_result(&Ok(list()), "co-other", "/holdings/acme/pms")
            .expect("foreign choices fail closed");
        assert!(foreign.options.is_empty());
        assert_eq!(foreign.selected_id, None);
        assert_eq!(foreign.target, None);
        let mut revoked = list();
        revoked.valid = false;
        let revoked = work_role_result(&Ok(revoked), "co-acme", "/holdings/acme/pms")
            .expect("revoked selection never launches but fresh options stay selectable");
        assert_eq!(
            revoked
                .options
                .iter()
                .map(|option| option.assignment_id.as_str())
                .collect::<Vec<_>>(),
            vec!["as-1", "as-2"]
        );
        assert_eq!(revoked.selected_id, None);
        assert_eq!(revoked.target, None);
        let mut stale = list();
        stale.selected_version = 99;
        let stale = work_role_result(&Ok(stale), "co-acme", "/holdings/acme/pms")
            .expect("stale selection stays listed");
        assert_eq!(stale.options.len(), 2);
        assert_eq!(stale.selected_id, None);
        assert_eq!(stale.target, None);
        let mut absent = list();
        absent.selected = Some("as-absent".to_owned());
        let absent = work_role_result(&Ok(absent), "co-acme", "/holdings/acme/pms")
            .expect("absent selection stays listed");
        assert_eq!(absent.options.len(), 2);
        assert!(!absent
            .options
            .iter()
            .any(|option| option.assignment_id == "as-absent"));
        assert_eq!(absent.selected_id, None);
        assert_eq!(absent.target, None);
        assert_eq!(
            work_role_result(
                &Err(RoleError::Conflict("stale".to_owned())),
                "co-acme",
                "/holdings/acme/pms"
            ),
            Err(PmsError::Conflict("stale".to_owned()))
        );
        assert_eq!(
            work_role_error(&RoleError::Http {
                status: 404,
                code: "NOT_FOUND".to_owned(),
                message: "no".to_owned(),
            }),
            PmsError::NotFound
        );
        assert_eq!(
            work_role_error(&RoleError::Transport("down".to_owned())),
            PmsError::Unavailable("down".to_owned())
        );
        assert_eq!(
            work_role_error(&RoleError::Unauthenticated("x".to_owned())),
            PmsError::Unauthorized
        );
    }

    #[test]
    fn role_choice_mount_binds_trusted_company_behind_gate_and_remounts() {
        let source = include_str!("pms.rs");
        let start = source.find("pub fn PmsStandalone").expect("mount");
        let mount = &source[start..source.find("#[cfg(test)]").expect("tests")];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_port_at = mount.find("HttpRolePort::new").expect("role port");
        let role_view_at = mount.find("RoleChoiceView {").expect("role view");
        assert!(gate_at < role_port_at && role_port_at < role_view_at);
        assert!(mount.contains("scope.context.company().to_owned()"));
        assert!(mount.contains("role.company == scope.context.company()"));
        assert!(mount.contains("key: \"{role_choice_key(&slug, &scope.context, role)}\""));
        assert!(source.contains("ChooseWorkRole(true, changed, true, \"pms\".to_owned()"));
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "pms-role-choice");
        assert_eq!(Screen::RoleChoice.label(), "Work role");
        let held = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let branched = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("bangkok".to_owned()),
            None,
        )
        .expect("branched");
        let entry = crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/pms".to_owned(),
            changed: false,
        };
        let base = role_choice_key("acme", &held, &entry);
        assert_ne!(base, role_choice_key("acme", &branched, &entry));
        assert_ne!(base, role_choice_key("other", &held, &entry));
        assert_ne!(
            base,
            role_choice_key(
                "acme",
                &held,
                &crate::role_choice::RoleEntry {
                    changed: true,
                    ..entry.clone()
                }
            )
        );
        assert_ne!(
            base,
            role_choice_key(
                "acme",
                &held,
                &crate::role_choice::RoleEntry {
                    next: "/holdings/acme/pms/rooms".to_owned(),
                    ..entry
                }
            )
        );
    }

    #[test]
    fn launch_continues_once_to_the_scoped_pms_target_and_denies_cross_holding() {
        let raw = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fpms%2Fdocuments%2Fdoc-1";
        let launched = entry_for("acme", Some(raw.to_owned()));
        assert_eq!(
            continued_entry("acme", launched.clone(), "co-acme"),
            Entry::Link(Link::Document("doc-1".to_owned(), ""))
        );
        assert_eq!(
            continued_entry("acme", launched, "co-other"),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/pms/documents/doc-1".to_owned(),
                changed: true,
            }))
        );
        let home = entry_for(
            "acme",
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fpms".to_owned()),
        );
        assert_eq!(continued_entry("acme", home.clone(), "co-acme"), Entry::Nav);
        assert_eq!(
            follow(&Entry::Unavailable, &continued_entry("acme", home, "co-acme")),
            Some((Screen::Home, None))
        );
        for raw in [
            "/launch",
            "/launch?companyId=co-acme",
            "/launch?next=%2Fholdings%2Facme%2Fpms",
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fpms",
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fholdings%2Facme",
            "/launch?companyId=co-acme&next=%2Flaunch%3FcompanyId%3Dco-acme",
            "/launch?companyId=co-acme&next=%2Ffront%2Facme%2Fco-acme%2Fpms%2Ficon%2F192",
            "/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fpms",
            "/launch?companyId=co%20acme&next=%2Fholdings%2Facme%2Fpms",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fpms".to_owned())
            ),
            Entry::Unavailable
        );
        let denied = entry_for(
            "acme",
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fpms".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &denied), None);
        let source = include_str!("pms.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains(
            "fn launch_entry_for(slug: &str, query: Option<&str>) -> Entry"
        ));
        assert!(production.contains(
            "fn continued_entry(slug: &str, entry: Entry, company: &str) -> Entry"
        ));
        assert!(production.contains("fn front_asset_claim(path: &str) -> bool"));
        assert!(production.contains("path == \"/launch\""));
    }

    #[test]
    fn front_brand_asset_paths_fail_closed_without_a_home_fallback() {
        for raw in [
            "/front-access/icon/192",
            "/front-access/icon/512",
            "/front-access/icon/999",
            "/front-access/icon",
            "/front-access/manifest.webmanifest",
            "/front-access/manifest.webmanifest/extra",
            "/front-access/ICON/192",
            "/front-access/%69con/192",
            "/front/acme/co-acme/pms/icon/192",
            "/front/acme/co-acme/pms/icon/512",
            "/front/acme/co-acme/pms/icon/999",
            "/front/acme/co-acme/pms/apple-icon.png",
            "/front/acme/co-acme/pms/logo",
            "/front/acme/co-acme/pms/manifest.webmanifest",
            "/front/acme/co-acme/pos/icon/192",
            "/front/other/co-acme/pms/logo",
            "/front/acme/co-acme/pms/%6cogo",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/front-access".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/pms/acme/stay/stay-1".to_owned())),
            Entry::Link(Link::Stay("stay-1".to_owned()))
        );
        let denied = entry_for("acme", Some("/front/acme/co-acme/pms/logo".to_owned()));
        assert_eq!(follow(&Entry::Nav, &denied), None);
        assert_eq!(follow(&denied, &Entry::Nav), Some((Screen::Home, None)));
    }
}
