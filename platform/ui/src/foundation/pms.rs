use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::{
    blocked_transport, client_transport, held_context, pct_decode, record_id_ok,
    with_selector_header,
};

#[derive(Clone)]
pub(super) struct PmsPort(pub(super) Arc<dyn erpx_pms_product_ui::PmsPort>);

impl PartialEq for PmsPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_pms_port(held: Option<erpx_client::Context>) -> PmsPort {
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
    let mut http = erpx_pms_product_ui::HttpPmsPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    PmsPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PmsScreen {
    Home,
    Rooms,
    RoomRecord,
    Stays,
    StayRecord,
    Housekeeping,
    HousekeepingRecord,
    NightAudit,
    Cashier,
    Today,
    GuestAccounts,
    Guests,
    Reservations,
    ReservationRecord,
    Inventory,
    Reports,
    Settings,
    DocumentRecord,
    Import,
    GuestRecord,
    HotelSources,
    Hotel,
    RoomsHotelRecord,
    Notifications,
}

pub(super) fn pms_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn pms_id_trims_and_rejects_empty() {
    assert_eq!(pms_id("  s1  "), Some("s1".to_owned()));
    assert_eq!(pms_id(""), None);
    assert_eq!(pms_id("   "), None);
}

#[component]
pub(super) fn PmsHomeView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::PmsHome(port.0, slug)
}

#[component]
pub(super) fn PmsRoomListView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::RoomList(port.0, slug)
}

#[component]
pub(super) fn PmsRoomRecordView(port: PmsPort, slug: String, id: String) -> Element {
    erpx_pms_product_ui::RoomRecord(port.0, slug, id)
}

#[component]
pub(super) fn PmsStayListView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::StayList(port.0, slug)
}

#[component]
pub(super) fn PmsStayRecordView(port: PmsPort, slug: String, id: String) -> Element {
    erpx_pms_product_ui::StayRecord(port.0, slug, id)
}

#[component]
pub(super) fn PmsHousekeepingView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Housekeeping(port.0, slug)
}

#[component]
pub(super) fn PmsNightAuditView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::NightAudit(port.0, slug)
}

#[component]
pub(super) fn PmsCashierView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Cashier(port.0, slug)
}

#[component]
pub(super) fn PmsTodayView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Today(port.0, slug)
}

#[component]
pub(super) fn PmsGuestAccountsView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::GuestAccounts(port.0, slug)
}

#[component]
pub(super) fn PmsGuestsView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Guests(port.0, slug)
}

#[component]
pub(super) fn PmsReservationsView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Reservations(port.0, slug)
}

#[component]
pub(super) fn PmsReservationRecordView(port: PmsPort, slug: String, id: String) -> Element {
    erpx_pms_product_ui::ReservationRecord(port.0, slug, id)
}

#[component]
pub(super) fn PmsInventoryView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Inventory(port.0, slug)
}

#[component]
pub(super) fn PmsReportsView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Reports(port.0, slug)
}

#[component]
pub(super) fn PmsSettingsView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Settings(port.0, slug)
}

#[component]
pub(super) fn PmsDocumentRecordView(port: PmsPort, slug: String, id: String) -> Element {
    erpx_pms_product_ui::DocumentRecord(port.0, slug, id)
}

#[component]
pub(super) fn PmsImportView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Import(port.0, slug)
}

#[component]
pub(super) fn PmsGuestRecordView(port: PmsPort, slug: String, id: String, section: String) -> Element {
    erpx_pms_product_ui::screens::PmsRecordSection(port.0, slug, id, section)
}

#[component]
pub(super) fn PmsHousekeepingRecordView(port: PmsPort, slug: String, kind: String, id: String, section: String) -> Element {
    erpx_pms_product_ui::screens::HousekeepingRecordSection(port.0, slug, id, kind, section)
}

#[component]
pub(super) fn PmsHotelSourcesView(port: PmsPort, slug: String, id: String, section: String) -> Element {
    erpx_pms_product_ui::screens::ReservationsRecordSection(
        port.0,
        slug,
        id,
        "pms_hotel_sources".to_owned(),
        section,
    )
}

#[component]
pub(super) fn PmsHotelView(port: PmsPort, slug: String, id: String, section: String) -> Element {
    erpx_pms_product_ui::screens::HotelSetupRecordSection(port.0, slug, id, section)
}

#[component]
pub(super) fn PmsRoomsHotelRecordView(port: PmsPort, slug: String, id: String, section: String) -> Element {
    erpx_pms_product_ui::screens::RoomsRecordSection(
        port.0,
        slug,
        id,
        "pms_hotel_record".to_owned(),
        section,
    )
}

#[component]
pub(super) fn PmsNotificationsView(
    port: PmsPort,
    holding: String,
    company: String,
    choices: Vec<erpx_pms_product_ui::FrontCompanyChoice>,
    locations: Vec<String>,
) -> Element {
    erpx_pms_product_ui::FrontNotifications(port.0, "pms".to_owned(), holding, company, choices, locations, None)
}

pub(super) fn pms_notifications_args(
    company: &str,
    location: &str,
    choices: &[erpx_pms_product_ui::FrontCompanyChoice],
    locations: &[String],
) -> (String, Vec<String>) {
    if !company.is_empty() {
        let authorized = !location.is_empty()
            && locations.iter().any(|candidate| candidate == location);
        let locations = if authorized {
            vec![location.to_owned()]
        } else {
            Vec::new()
        };
        (company.to_owned(), locations)
    } else {
        (
            choices
                .first()
                .map(|choice| choice.slug.clone())
                .unwrap_or_default(),
            locations.to_vec(),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PmsEntry {
    Nav,
    FrontDesk,
    Rooms,
    Housekeeping,
    Today,
    Minibar,
    Cashier,
    NightAudit,
    GuestRecord { id: String, section: String },
    HousekeepingRecord { kind: String, id: String, section: String },
    HotelSources { id: String, section: String },
    Hotel { id: String, section: String },
    RoomsHotelRecord { id: String, section: String },
    Notifications { company: String, location: String },
    Reservations,
    GuestAccounts,
    Unavailable,
}

pub(super) fn pms_segment(parts: &[&str], index: usize) -> Option<String> {
    pct_decode(parts.get(index)?)
}

pub(super) fn pms_clean_segment(parts: &[&str], index: usize) -> Option<String> {
    let segment = pms_segment(parts, index)?;
    (record_id_ok(&segment) && !segment.contains('/')).then_some(segment)
}

pub(super) fn pms_entry(slug: &str, raw: Option<String>) -> PmsEntry {
    let Some(raw) = raw else {
        return PmsEntry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let front_desk = parts.len() == 7
        && parts[1] == "front"
        && parts[5] == "holding"
        && parts[6] == "front-desk";
    let branch_front_desk = parts.len() == 10
        && parts[1] == "front"
        && parts[5] == "branches"
        && parts[7] == "departments"
        && parts[9] == "front-desk";
    let holdings_rooms = parts.len() == 5
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && parts[4] == "rooms";
    let branch_rooms = parts.len() == 10
        && parts[1] == "front"
        && parts[5] == "branches"
        && parts[7] == "departments"
        && parts[9] == "rooms";
    let front_notifications = parts.len() == 10
        && parts[1] == "front"
        && parts[5] == "branches"
        && parts[7] == "departments"
        && parts[9] == "notifications";
    let front_reservations = parts.len() == 10
        && parts[1] == "front"
        && parts[5] == "branches"
        && parts[7] == "departments"
        && parts[9] == "reservations";
    let holding_housekeeping = parts.len() == 7
        && parts[1] == "front"
        && parts[5] == "holding"
        && parts[6] == "housekeeping";
    let holdings_minibar = parts.len() == 5
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && pms_segment(&parts, 4).as_deref() == Some("minibar");
    let holdings_guest_accounts = parts.len() == 5
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && pms_segment(&parts, 4).as_deref() == Some("guest-accounts");
    let department_housekeeping = parts.len() == 8
        && parts[1] == "front"
        && parts[5] == "departments"
        && parts[7] == "housekeeping";
    let front_housekeeping = parts.len() == 6 && parts[1] == "front" && parts[5] == "housekeeping";
    let front_guest_accounts =
        parts.len() == 6 && parts[1] == "front" && parts[5] == "guest-accounts";
    let holding_guest_accounts = parts.len() == 7
        && parts[1] == "front"
        && parts[5] == "holding"
        && parts[6] == "guest-accounts";
    let branch_guest_accounts = parts.len() == 8
        && parts[1] == "front"
        && parts[5] == "branches"
        && parts[7] == "guest-accounts";
    let department_guest_accounts = parts.len() == 8
        && parts[1] == "front"
        && parts[5] == "departments"
        && parts[7] == "guest-accounts";
    let branch_department_guest_accounts = parts.len() == 10
        && parts[1] == "front"
        && parts[5] == "branches"
        && parts[7] == "departments"
        && parts[9] == "guest-accounts";
    let housekeeping_record = (parts.len() == 10
        && parts[1] == "front"
        && parts[5] == "housekeeping"
        && parts[6] == "records")
        || (parts.len() == 11
            && parts[1] == "front"
            && parts[5] == "holding"
            && parts[6] == "housekeeping"
            && parts[7] == "records")
        || (parts.len() == 12
            && parts[1] == "front"
            && parts[5] == "departments"
            && parts[7] == "housekeeping"
            && parts[8] == "records");
    let department_today = parts.len() == 8
        && parts[1] == "front"
        && parts[5] == "departments"
        && parts[7] == "today";
    let cashier = parts.len() == 8
        && parts[1] == "front"
        && parts[5] == "branches"
        && parts[7] == "cashier";
    let night_audit = (parts.len() == 7
        && parts[1] == "front"
        && parts[5] == "holding"
        && parts[6] == "night-audit")
        || (parts.len() == 8
        && parts[1] == "front"
        && parts[5] == "departments"
        && parts[7] == "night-audit")
        || (parts.len() == 10
            && parts[1] == "front"
            && parts[5] == "branches"
            && parts[7] == "departments"
            && parts[9] == "night-audit");
    let night_audit_record = (parts.len() == 12
        && parts[1] == "front"
        && parts[5] == "departments"
        && parts[7] == "night-audit"
        && parts[8] == "records")
        || (parts.len() == 14
            && parts[1] == "front"
            && parts[5] == "branches"
            && parts[7] == "departments"
            && parts[9] == "night-audit"
            && parts[10] == "records");
    let night_audit_holding_record = parts.len() == 11
        && parts[1] == "front"
        && parts[5] == "holding"
        && parts[6] == "night-audit"
        && parts[7] == "records";
    let holdings_night_audit = parts.len() == 5
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && parts[4] == "night-audit";
    let rooms_hotel_record = parts.len() == 9
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && pms_segment(&parts, 4).as_deref() == Some("rooms")
        && parts[5] == "records"
        && parts[6] == "pms_hotel_record";
    let cashier_record = parts.len() == 12
        && parts[1] == "front"
        && (parts[5] == "branches" || parts[5] == "departments")
        && parts[7] == "cashier"
        && parts[8] == "records";
    let guest_record = parts.len() == 9
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && pms_segment(&parts, 4).as_deref() == Some("guests")
        && parts[5] == "records"
        && parts[6] == "pms_record";
    let hotel_sources = parts.len() == 9
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && pms_segment(&parts, 4).as_deref() == Some("dashboard")
        && parts[5] == "records"
        && parts[6] == "pms_hotel_sources";
    let hotel_record = parts.len() == 9
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && pms_segment(&parts, 4).as_deref() == Some("approvals")
        && parts[5] == "records"
        && parts[6] == "pms_hotel_record";
    let guests_hotel_record = parts.len() == 9
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && pms_segment(&parts, 4).as_deref() == Some("guests")
        && parts[5] == "records"
        && parts[6] == "pms_hotel_record";
    let minibar_hotel_record = parts.len() == 9
        && parts[1] == "holdings"
        && parts[3] == "pms"
        && pms_segment(&parts, 4).as_deref() == Some("minibar")
        && parts[5] == "records"
        && parts[6] == "pms_hotel_record";
    if !front_desk
        && !branch_front_desk
        && !holdings_rooms
        && !branch_rooms
        && !front_notifications
        && !holding_housekeeping
        && !holdings_minibar
        && !department_housekeeping
        && !front_housekeeping
        && !department_today
        && !cashier
        && !night_audit
        && !night_audit_record
        && !night_audit_holding_record
        && !holdings_night_audit
        && !rooms_hotel_record
        && !cashier_record
        && !guest_record
        && !hotel_sources
        && !hotel_record
        && !guests_hotel_record
        && !minibar_hotel_record
        && !front_reservations
        && !housekeeping_record
        && !holdings_guest_accounts
        && !front_guest_accounts
        && !holding_guest_accounts
        && !branch_guest_accounts
        && !department_guest_accounts
        && !branch_department_guest_accounts
    {
        return PmsEntry::Nav;
    }
    let Some(decoded) = pct_decode(&raw) else {
        return PmsEntry::Unavailable;
    };
    if !crate::front_access::valid_return_path(&raw) || !crate::safe_nav_href(&decoded) {
        return PmsEntry::Unavailable;
    }
    if slug.is_empty() {
        return PmsEntry::Unavailable;
    }
    if front_desk || branch_front_desk || branch_rooms || holding_housekeeping || department_housekeeping || front_housekeeping || department_today || front_notifications || front_reservations || cashier || night_audit || night_audit_record || night_audit_holding_record || cashier_record || housekeeping_record || front_guest_accounts || holding_guest_accounts || branch_guest_accounts || department_guest_accounts || branch_department_guest_accounts {
        if pms_segment(&parts, 2).as_deref() != Some(slug)
            || pms_segment(&parts, 4).as_deref() != Some("pms")
            || pms_clean_segment(&parts, 3).is_none()
        {
            return PmsEntry::Unavailable;
        }
        if (cashier || branch_guest_accounts) && pms_clean_segment(&parts, 6).is_none() {
            return PmsEntry::Unavailable;
        }
        if (branch_front_desk || branch_rooms || front_reservations || branch_department_guest_accounts)
            && (pms_clean_segment(&parts, 6).is_none() || pms_clean_segment(&parts, 8).is_none())
        {
            return PmsEntry::Unavailable;
        }
        if front_notifications
            && (pms_clean_segment(&parts, 6).is_none() || pms_clean_segment(&parts, 8).is_none())
        {
            return PmsEntry::Unavailable;
        }
        if (department_housekeeping || department_today || department_guest_accounts) && pms_clean_segment(&parts, 6).is_none() {
            return PmsEntry::Unavailable;
        }
        if housekeeping_record && parts.len() == 12 && pms_clean_segment(&parts, 6).is_none() {
            return PmsEntry::Unavailable;
        }
        if (night_audit || night_audit_record || cashier_record) && parts.len() > 7 && pms_clean_segment(&parts, 6).is_none() {
            return PmsEntry::Unavailable;
        }
        if parts.len() > 8
            && (night_audit || night_audit_record)
            && parts[5] == "branches"
            && pms_clean_segment(&parts, 8).is_none()
        {
            return PmsEntry::Unavailable;
        }
        if night_audit {
            return PmsEntry::NightAudit;
        }
        if night_audit_holding_record {
            let (Some(id), Some(section)) = (
                pms_clean_segment(&parts, 9),
                pms_clean_segment(&parts, 10),
            ) else {
                return PmsEntry::Unavailable;
            };
            if section != "overview" {
                return PmsEntry::Unavailable;
            }
            return match parts[8] {
                "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record" => {
                    PmsEntry::NightAudit
                }
                _ => PmsEntry::Unavailable,
            };
        }
        if night_audit_record || cashier_record {
            let kind_at = if parts.len() == 14 { 11 } else { 9 };
            let (Some(id), Some(section)) = (
                pms_clean_segment(&parts, kind_at + 1),
                pms_clean_segment(&parts, kind_at + 2),
            ) else {
                return PmsEntry::Unavailable;
            };
            if section != "overview" {
                return PmsEntry::Unavailable;
            }
            return match parts[kind_at] {
                "pms_record" => PmsEntry::GuestRecord { id, section },
                "pms_hotel_record" => PmsEntry::Hotel { id, section },
                "pms_entry" | "pms_hotel_sources" => {
                    if cashier_record {
                        PmsEntry::Cashier
                    } else {
                        PmsEntry::NightAudit
                    }
                }
                _ => PmsEntry::Unavailable,
            };
        }
        if housekeeping_record {
            let kind_at = parts.len() - 3;
            let (Some(id), Some(section)) = (
                pms_clean_segment(&parts, kind_at + 1),
                pms_clean_segment(&parts, kind_at + 2),
            ) else {
                return PmsEntry::Unavailable;
            };
            if section != "overview"
                || !matches!(
                    parts[kind_at],
                    "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
                )
            {
                return PmsEntry::Unavailable;
            }
            return PmsEntry::HousekeepingRecord {
                kind: parts[kind_at].to_owned(),
                id,
                section,
            };
        }
        return if front_desk || branch_front_desk {
            PmsEntry::FrontDesk
        } else if branch_rooms {
            PmsEntry::Rooms
        } else if department_today {
            PmsEntry::Today
        } else if holding_housekeeping || department_housekeeping || front_housekeeping {
            PmsEntry::Housekeeping
        } else if front_reservations {
            PmsEntry::Reservations
        } else if front_notifications {
            match (
                pms_clean_segment(&parts, 3),
                pms_clean_segment(&parts, 6),
                pms_clean_segment(&parts, 8),
            ) {
                (Some(company), Some(branch), Some(department)) => PmsEntry::Notifications {
                    company,
                    location: format!("branches/{branch}/departments/{department}"),
                },
                _ => PmsEntry::Unavailable,
            }
        } else if front_guest_accounts
            || holding_guest_accounts
            || branch_guest_accounts
            || department_guest_accounts
            || branch_department_guest_accounts
        {
            PmsEntry::GuestAccounts
        } else {
            PmsEntry::Cashier
        };
    }
    if pms_segment(&parts, 2).as_deref() != Some(slug) {
        return PmsEntry::Unavailable;
    }
    if holdings_rooms {
        return PmsEntry::Rooms;
    }
    if holdings_night_audit {
        return PmsEntry::NightAudit;
    }
    if holdings_minibar {
        return PmsEntry::Minibar;
    }
    if holdings_guest_accounts {
        return PmsEntry::GuestAccounts;
    }
    let (Some(id), Some(section)) = (pms_clean_segment(&parts, 7), pms_clean_segment(&parts, 8))
    else {
        return PmsEntry::Unavailable;
    };
    if guest_record {
        PmsEntry::GuestRecord { id, section }
    } else if hotel_sources {
        PmsEntry::HotelSources { id, section }
    } else if rooms_hotel_record {
        if section != "overview" {
            PmsEntry::Unavailable
        } else {
            PmsEntry::RoomsHotelRecord { id, section }
        }
    } else if minibar_hotel_record {
        if section != "overview" {
            PmsEntry::Unavailable
        } else {
            PmsEntry::Hotel { id, section }
        }
    } else {
        PmsEntry::Hotel { id, section }
    }
}

pub(super) fn pms_raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = slug;
        let location = web_sys::window()?.location();
        Some(format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        ))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = slug;
        setting("ERPX_PMS_ROUTE")
    }
}

#[component]
pub(super) fn PmsPanel(port: PmsPort, slug: String, frontdesk: bool, cashier: bool, rooms: bool, housekeeping: bool, audit: bool, reservations: bool, choices: Vec<erpx_pms_product_ui::FrontCompanyChoice>, locations: Vec<String>) -> Element {
    let entry = pms_entry(&slug, pms_raw_route(&slug));
    let denied = entry == PmsEntry::Unavailable
        || (entry == PmsEntry::FrontDesk && !frontdesk)
        || (entry == PmsEntry::Cashier && !cashier)
        || (entry == PmsEntry::NightAudit && !audit)
        || (entry == PmsEntry::Rooms && !rooms)
        || (entry == PmsEntry::Reservations && !reservations)
        || (entry == PmsEntry::Housekeeping && !housekeeping);
    let seeded_screen = match &entry {
        PmsEntry::FrontDesk => PmsScreen::Stays,
        PmsEntry::Rooms => PmsScreen::Rooms,
        PmsEntry::Housekeeping => PmsScreen::Housekeeping,
        PmsEntry::Today => PmsScreen::Today,
        PmsEntry::Minibar => PmsScreen::Inventory,
        PmsEntry::Cashier => PmsScreen::Cashier,
        PmsEntry::NightAudit => PmsScreen::NightAudit,
        PmsEntry::GuestRecord { .. } => PmsScreen::GuestRecord,
        PmsEntry::HousekeepingRecord { .. } => PmsScreen::HousekeepingRecord,
        PmsEntry::HotelSources { .. } => PmsScreen::HotelSources,
        PmsEntry::Hotel { .. } => PmsScreen::Hotel,
        PmsEntry::RoomsHotelRecord { .. } => PmsScreen::RoomsHotelRecord,
        PmsEntry::Notifications { .. } => PmsScreen::Notifications,
        PmsEntry::Reservations => PmsScreen::Reservations,
        PmsEntry::GuestAccounts => PmsScreen::GuestAccounts,
        PmsEntry::Nav | PmsEntry::Unavailable => PmsScreen::Home,
    };
    let seeded_guest = match &entry {
        PmsEntry::GuestRecord { id, section } => Some((id.clone(), section.clone())),
        _ => None,
    };
    let seeded_hk = match &entry {
        PmsEntry::HousekeepingRecord { kind, id, section } => {
            Some((kind.clone(), id.clone(), section.clone()))
        }
        _ => None,
    };
    let seeded_hotel = match &entry {
        PmsEntry::HotelSources { id, section } => Some((id.clone(), section.clone())),
        _ => None,
    };
    let seeded_approval = match &entry {
        PmsEntry::Hotel { id, section } => Some((id.clone(), section.clone())),
        _ => None,
    };
    let seeded_rooms_hotel = match &entry {
        PmsEntry::RoomsHotelRecord { id, section } => Some((id.clone(), section.clone())),
        _ => None,
    };
    let seeded_notif = match &entry {
        PmsEntry::Notifications { company, location } => {
            Some((company.clone(), location.clone()))
        }
        _ => None,
    };
    let mut screen = use_signal(|| seeded_screen);
    let mut room_text = use_signal(String::new);
    let mut room_id = use_signal(|| None::<String>);
    let mut stay_text = use_signal(String::new);
    let mut stay_id = use_signal(|| None::<String>);
    let mut reservation_text = use_signal(String::new);
    let mut reservation_id = use_signal(|| None::<String>);
    let mut document_text = use_signal(String::new);
    let mut document_id = use_signal(|| None::<String>);
    let mut guest_id = use_signal(|| seeded_guest.as_ref().map(|(id, _)| id.clone()));
    let mut guest_section = use_signal(|| {
        seeded_guest
            .as_ref()
            .map(|(_, section)| section.clone())
            .unwrap_or_default()
    });
    let mut hk_kind = use_signal(|| {
        seeded_hk
            .as_ref()
            .map(|(kind, _, _)| kind.clone())
            .unwrap_or_default()
    });
    let mut hk_id = use_signal(|| seeded_hk.as_ref().map(|(_, id, _)| id.clone()));
    let mut hk_section = use_signal(|| {
        seeded_hk
            .as_ref()
            .map(|(_, _, section)| section.clone())
            .unwrap_or_default()
    });
    let mut hotel_id = use_signal(|| seeded_hotel.as_ref().map(|(id, _)| id.clone()));
    let mut hotel_section = use_signal(|| {
        seeded_hotel
            .as_ref()
            .map(|(_, section)| section.clone())
            .unwrap_or_default()
    });
    let mut approval_id = use_signal(|| seeded_approval.as_ref().map(|(id, _)| id.clone()));
    let mut approval_section = use_signal(|| {
        seeded_approval
            .as_ref()
            .map(|(_, section)| section.clone())
            .unwrap_or_default()
    });
    let mut rooms_hotel_id =
        use_signal(|| seeded_rooms_hotel.as_ref().map(|(id, _)| id.clone()));
    let mut rooms_hotel_section = use_signal(|| {
        seeded_rooms_hotel
            .as_ref()
            .map(|(_, section)| section.clone())
            .unwrap_or_default()
    });
    let mut notif_company = use_signal(|| {
        seeded_notif
            .as_ref()
            .map(|(company, _)| company.clone())
            .unwrap_or_default()
    });
    let mut notif_location = use_signal(|| {
        seeded_notif
            .as_ref()
            .map(|(_, location)| location.clone())
            .unwrap_or_default()
    });
    let mut seen_slug = use_signal(|| slug.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    if *seen_slug.read() != slug || *seen_entry.read() != entry {
        seen_slug.set(slug.clone());
        seen_entry.set(entry.clone());
        screen.set(seeded_screen);
        guest_id.set(seeded_guest.as_ref().map(|(id, _)| id.clone()));
        guest_section.set(
            seeded_guest
                .as_ref()
                .map(|(_, section)| section.clone())
                .unwrap_or_default(),
        );
        hk_kind.set(
            seeded_hk
                .as_ref()
                .map(|(kind, _, _)| kind.clone())
                .unwrap_or_default(),
        );
        hk_id.set(seeded_hk.as_ref().map(|(_, id, _)| id.clone()));
        hk_section.set(
            seeded_hk
                .as_ref()
                .map(|(_, _, section)| section.clone())
                .unwrap_or_default(),
        );
        hotel_id.set(seeded_hotel.as_ref().map(|(id, _)| id.clone()));
        hotel_section.set(
            seeded_hotel
                .as_ref()
                .map(|(_, section)| section.clone())
                .unwrap_or_default(),
        );
        approval_id.set(seeded_approval.as_ref().map(|(id, _)| id.clone()));
        approval_section.set(
            seeded_approval
                .as_ref()
                .map(|(_, section)| section.clone())
                .unwrap_or_default(),
        );
        rooms_hotel_id.set(seeded_rooms_hotel.as_ref().map(|(id, _)| id.clone()));
        rooms_hotel_section.set(
            seeded_rooms_hotel
                .as_ref()
                .map(|(_, section)| section.clone())
                .unwrap_or_default(),
        );
        notif_company.set(
            seeded_notif
                .as_ref()
                .map(|(company, _)| company.clone())
                .unwrap_or_default(),
        );
        notif_location.set(
            seeded_notif
                .as_ref()
                .map(|(_, location)| location.clone())
                .unwrap_or_default(),
        );
    }
    if denied {
        return rsx! {
            section { class: "fx-card", aria_label: "PMS link unavailable",
                h2 { class: "fx-h2", "Link unavailable" }
                p { class: "fx-muted", "This link is unavailable. It may belong to another workspace, or you may not have access to this PMS area." }
            }
        };
    }
    let now = *screen.read();
    let room_value = room_text.read().clone();
    let stay_value = stay_text.read().clone();
    let reservation_value = reservation_text.read().clone();
    let document_value = document_text.read().clone();
    let room = room_id.read().clone();
    let stay = stay_id.read().clone();
    let reservation = reservation_id.read().clone();
    let document = document_id.read().clone();
    let guest = guest_id.read().clone();
    let guest_sec = guest_section.read().clone();
    let hk = hk_id.read().clone();
    let hk_kind_value = hk_kind.read().clone();
    let hk_sec = hk_section.read().clone();
    let hotel = hotel_id.read().clone();
    let hotel_sec = hotel_section.read().clone();
    let approval = approval_id.read().clone();
    let rooms_hotel = rooms_hotel_id.read().clone();
    let rooms_hotel_sec = rooms_hotel_section.read().clone();
    let approval_sec = approval_section.read().clone();
    let notif_company_value = notif_company.read().clone();
    let notif_location_value = notif_location.read().clone();
    let (notif_company_slug, notif_locations) =
        pms_notifications_args(&notif_company_value, &notif_location_value, &choices, &locations);
    rsx! {
        section { class: "fx-card", aria_label: "PMS",
            nav { class: "fx-tiles", aria_label: "PMS screens",
                button {
                    class: if now == PmsScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Home { "true" } else { "false" },
                    aria_label: "Open PMS home",
                    onclick: move |_| screen.set(PmsScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Rooms { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Rooms { "true" } else { "false" },
                    aria_label: "Open rooms",
                    onclick: move |_| screen.set(PmsScreen::Rooms),
                    span { class: "fx-tile-label", "Rooms" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::RoomRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::RoomRecord { "true" } else { "false" },
                    aria_label: "Open room record",
                    onclick: move |_| screen.set(PmsScreen::RoomRecord),
                    span { class: "fx-tile-label", "Room record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Stays { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Stays { "true" } else { "false" },
                    aria_label: "Open stays",
                    onclick: move |_| screen.set(PmsScreen::Stays),
                    span { class: "fx-tile-label", "Stays" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::StayRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::StayRecord { "true" } else { "false" },
                    aria_label: "Open stay record",
                    onclick: move |_| screen.set(PmsScreen::StayRecord),
                    span { class: "fx-tile-label", "Stay record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Housekeeping { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Housekeeping { "true" } else { "false" },
                    aria_label: "Open housekeeping",
                    onclick: move |_| screen.set(PmsScreen::Housekeeping),
                    span { class: "fx-tile-label", "Housekeeping" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::NightAudit { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::NightAudit { "true" } else { "false" },
                    aria_label: "Open night audit",
                    onclick: move |_| screen.set(PmsScreen::NightAudit),
                    span { class: "fx-tile-label", "Night audit" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Cashier { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Cashier { "true" } else { "false" },
                    aria_label: "Open cashier",
                    onclick: move |_| screen.set(PmsScreen::Cashier),
                    span { class: "fx-tile-label", "Cashier" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Today { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Today { "true" } else { "false" },
                    aria_label: "Open today",
                    onclick: move |_| screen.set(PmsScreen::Today),
                    span { class: "fx-tile-label", "Today" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::GuestAccounts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::GuestAccounts { "true" } else { "false" },
                    aria_label: "Open guest accounts",
                    onclick: move |_| screen.set(PmsScreen::GuestAccounts),
                    span { class: "fx-tile-label", "Guest accounts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Guests { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Guests { "true" } else { "false" },
                    aria_label: "Open guests",
                    onclick: move |_| screen.set(PmsScreen::Guests),
                    span { class: "fx-tile-label", "Guests" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Reservations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Reservations { "true" } else { "false" },
                    aria_label: "Open reservations",
                    onclick: move |_| screen.set(PmsScreen::Reservations),
                    span { class: "fx-tile-label", "Reservations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::ReservationRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::ReservationRecord { "true" } else { "false" },
                    aria_label: "Open reservation record",
                    onclick: move |_| screen.set(PmsScreen::ReservationRecord),
                    span { class: "fx-tile-label", "Reservation record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Inventory { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Inventory { "true" } else { "false" },
                    aria_label: "Open inventory",
                    onclick: move |_| screen.set(PmsScreen::Inventory),
                    span { class: "fx-tile-label", "Inventory" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Reports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Reports { "true" } else { "false" },
                    aria_label: "Open reports",
                    onclick: move |_| screen.set(PmsScreen::Reports),
                    span { class: "fx-tile-label", "Reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Settings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Settings { "true" } else { "false" },
                    aria_label: "Open settings",
                    onclick: move |_| screen.set(PmsScreen::Settings),
                    span { class: "fx-tile-label", "Settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::DocumentRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::DocumentRecord { "true" } else { "false" },
                    aria_label: "Open document record",
                    onclick: move |_| screen.set(PmsScreen::DocumentRecord),
                    span { class: "fx-tile-label", "Document record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Import { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Import { "true" } else { "false" },
                    aria_label: "Open import",
                    onclick: move |_| screen.set(PmsScreen::Import),
                    span { class: "fx-tile-label", "Import" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PmsScreen::Notifications { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Notifications { "true" } else { "false" },
                    aria_label: "Open notifications",
                    onclick: move |_| screen.set(PmsScreen::Notifications),
                    span { class: "fx-tile-label", "Notifications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                PmsScreen::Home => rsx! {
                    PmsHomeView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Rooms => rsx! {
                    PmsRoomListView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::RoomRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{room_value}",
                            placeholder: "Room id",
                            aria_label: "Room id",
                            oninput: move |evt| room_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pms_id(&room_value).is_none(),
                            onclick: move |_| room_id.set(pms_id(&room_text.read())),
                            "Open room record"
                        }
                    }
                    if let Some(id) = &room {
                        div { key: "{id}",
                            PmsRoomRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a room id to open the room record." }
                    }
                },
                PmsScreen::Stays => rsx! {
                    PmsStayListView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::StayRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stay_value}",
                            placeholder: "Stay id",
                            aria_label: "Stay id",
                            oninput: move |evt| stay_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pms_id(&stay_value).is_none(),
                            onclick: move |_| stay_id.set(pms_id(&stay_text.read())),
                            "Open stay record"
                        }
                    }
                    if let Some(id) = &stay {
                        div { key: "{id}",
                            PmsStayRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stay id to open the stay record." }
                    }
                },
                PmsScreen::Housekeeping => rsx! {
                    PmsHousekeepingView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::NightAudit => rsx! {
                    PmsNightAuditView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Cashier => rsx! {
                    PmsCashierView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Today => rsx! {
                    PmsTodayView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::GuestAccounts => rsx! {
                    PmsGuestAccountsView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Guests => rsx! {
                    PmsGuestsView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Reservations => rsx! {
                    PmsReservationsView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::ReservationRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{reservation_value}",
                            placeholder: "Reservation id",
                            aria_label: "Reservation id",
                            oninput: move |evt| reservation_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pms_id(&reservation_value).is_none(),
                            onclick: move |_| reservation_id.set(pms_id(&reservation_text.read())),
                            "Open reservation record"
                        }
                    }
                    if let Some(id) = &reservation {
                        div { key: "{id}",
                            PmsReservationRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a reservation id to open the reservation record." }
                    }
                },
                PmsScreen::Inventory => rsx! {
                    PmsInventoryView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Reports => rsx! {
                    PmsReportsView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Settings => rsx! {
                    PmsSettingsView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::DocumentRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{document_value}",
                            placeholder: "Document id",
                            aria_label: "Document id",
                            oninput: move |evt| document_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pms_id(&document_value).is_none(),
                            onclick: move |_| document_id.set(pms_id(&document_text.read())),
                            "Open document record"
                        }
                    }
                    if let Some(id) = &document {
                        div { key: "{id}",
                            PmsDocumentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a document id to open the document record." }
                    }
                },
                PmsScreen::Import => rsx! {
                    PmsImportView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::GuestRecord => rsx! {
                    if let Some(id) = &guest {
                        div { key: "{id}#{guest_sec}",
                            PmsGuestRecordView { port: port.clone(), slug: slug.clone(), id: id.clone(), section: guest_sec.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stay id to open the stay record." }
                    }
                },
                PmsScreen::HousekeepingRecord => rsx! {
                    if let Some(id) = &hk {
                        div { key: "{hk_kind_value}#{id}#{hk_sec}",
                            PmsHousekeepingRecordView { port: port.clone(), slug: slug.clone(), kind: hk_kind_value.clone(), id: id.clone(), section: hk_sec.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Open a housekeeping record from its link." }
                    }
                },
                PmsScreen::HotelSources => rsx! {
                    if let Some(id) = &hotel {
                        div { key: "{id}#{hotel_sec}",
                            PmsHotelSourcesView { port: port.clone(), slug: slug.clone(), id: id.clone(), section: hotel_sec.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Open a hotel sources record from its dashboard link." }
                    }
                },
                PmsScreen::Hotel => rsx! {
                    if let Some(id) = &approval {
                        div { key: "{id}#{approval_sec}",
                            PmsHotelView { port: port.clone(), slug: slug.clone(), id: id.clone(), section: approval_sec.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Open a hotel setup record from its link." }
                    }
                },
                PmsScreen::RoomsHotelRecord => rsx! {
                    if let Some(id) = &rooms_hotel {
                        div { key: "{id}#{rooms_hotel_sec}",
                            PmsRoomsHotelRecordView { port: port.clone(), slug: slug.clone(), id: id.clone(), section: rooms_hotel_sec.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Open a hotel setup record from its link." }
                    }
                },
                PmsScreen::Notifications => rsx! {
                    div { key: "pms-notifications-{notif_company_slug}#{notif_location_value}",
                        PmsNotificationsView { port: port.clone(), holding: slug.clone(), company: notif_company_slug.clone(), choices: choices.clone(), locations: notif_locations.clone() }
                    }
                },
            }
        }
    }
}
