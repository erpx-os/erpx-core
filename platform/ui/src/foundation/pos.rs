use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::{
    Row, blocked_transport, client_transport, held_context, pct_decode, record_id_ok,
    with_selector_header,
};

#[derive(Clone)]
pub(super) struct PosPort(pub(super) Arc<dyn erpx_pos_product_ui::PosPort>);

impl PartialEq for PosPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_pos_port(
    held: Option<erpx_client::Context>,
    user_id: Option<String>,
) -> PosPort {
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
    let mut http = erpx_pos_product_ui::HttpPosPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(pos_context(context));
    }
    if let Some(user_id) = user_id {
        http = http.with_context_user(user_id);
    }
    PosPort(Arc::new(http))
}

pub(super) fn pos_context(context: erpx_client::Context) -> erpx_client::Context {
    let context = context.with_module("pos").with_destination("pos");
    match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => context.with_proof(cookie),
        None => context,
    }
}

#[cfg(test)]
#[test]
fn live_pos_context_carries_pos_stamp() {
    let context = erpx_client::Context::new("co-acme", "as-7", 42, 3, None, None).expect("context");
    let context = pos_context(context);
    assert_eq!(context.module(), Some("pos"));
    assert_eq!(context.destination(), Some("pos"));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PosScreen {
    Home,
    Sales,
    Ticket,
    Shifts,
    SaleRecord,
    ShiftRecord,
    Kitchen,
    History,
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

pub(super) fn pos_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn pos_id_trims_and_rejects_empty() {
    assert_eq!(pos_id("  s1  "), Some("s1".to_owned()));
    assert_eq!(pos_id(""), None);
    assert_eq!(pos_id("   "), None);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PosRecord {
    Ticket(String),
    Sale(String),
    Shift(String),
    Receipt(String),
    DayReport(String, String),
    ReportReceipts(String, String, String, String, String),
    InitialStock(String),
}

pub(super) fn pos_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(super) fn pos_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let high = bytes.get(i + 1).copied().and_then(pos_hex)?;
            let low = bytes.get(i + 2).copied().and_then(pos_hex)?;
            out.push(high * 16 + low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub(super) fn pos_query_section(raw: &str) -> Result<Option<String>, ()> {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return Ok(None);
    };
    let mut section = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pos_decode(key).ok_or(())?;
        if key != "recordSection" && key != "section" {
            continue;
        }
        if section.is_some() {
            return Err(());
        }
        let value = pos_decode(value).ok_or(())?;
        if value.is_empty() || !erpx_pos_product_ui::screens::pos_report_section_ok(&value) {
            return Err(());
        }
        section = Some(value);
    }
    Ok(section)
}

pub(super) fn pos_business_date_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if value.chars().count() != 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let number = |slice: &[u8]| {
        slice
            .iter()
            .fold(0_u32, |total, byte| total * 10 + u32::from(byte - b'0'))
    };
    let year = number(&bytes[0..4]);
    let month = number(&bytes[5..7]);
    let day = number(&bytes[8..10]);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    day > 0 && day <= max
}

pub(super) fn pos_arg_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 180
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

pub(super) fn pos_currency_ok(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

pub(super) fn pos_report_args(raw: &str) -> Option<(String, String, String)> {
    let bare = raw.split('#').next().unwrap_or_default();
    let query = bare.split_once('?').map(|(_, query)| query)?;
    let mut register = None;
    let mut shift = None;
    let mut currency = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pos_decode(key)?;
        let slot = match key.as_str() {
            "registerId" => &mut register,
            "shiftId" => &mut shift,
            "currency" => &mut currency,
            _ => continue,
        };
        if slot.is_some() {
            return None;
        }
        *slot = Some(pos_decode(value)?);
    }
    let register = register?;
    let shift = shift?;
    let currency = currency?;
    if !pos_arg_ok(&register) || !pos_arg_ok(&shift) || !pos_currency_ok(&currency) {
        return None;
    }
    Some((register, shift, currency))
}

pub(super) fn pos_receipts(row: &Row, raw: &str, id: &str, section: &str) -> Option<PosRecord> {
    if row.source_id.as_deref().is_some_and(|source| source != id) {
        return None;
    }
    let section = match pos_query_section(raw) {
        Ok(Some(queried)) if section.is_empty() => queried,
        Ok(Some(queried)) if section == queried => section.to_owned(),
        Ok(Some(_)) => return None,
        Ok(None) => section.to_owned(),
        Err(()) => return None,
    };
    if !pos_business_date_ok(id) {
        return None;
    }
    let (register, shift, currency) = pos_report_args(raw)?;
    Some(PosRecord::ReportReceipts(
        id.to_owned(),
        section,
        register,
        shift,
        currency,
    ))
}

pub(super) fn pos_day_report(row: &Row, raw: &str, id: &str, section: &str) -> Option<PosRecord> {
    if row.source_id.as_deref().is_some_and(|source| source != id) {
        return None;
    }
    let section = match pos_query_section(raw) {
        Ok(Some(queried)) if section.is_empty() => queried,
        Ok(Some(queried)) if section == queried => section.to_owned(),
        Ok(Some(_)) => return None,
        Ok(None) => section.to_owned(),
        Err(()) => return None,
    };
    Some(PosRecord::DayReport(id.to_owned(), section))
}

pub(super) fn pos_report_route(row: &Row, slug: &str, raw: &str, path: &str) -> Option<PosRecord> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.len() < base + 4
        || parts[1] != "holdings"
        || parts[2] != slug
        || parts[base] != "pos"
        || parts[base + 1] != "records"
        || parts[base + 2] != "pos_report"
        || parts.len() > base + 5
    {
        return None;
    }
    let id = parts[base + 3];
    if !record_id_ok(id) || id.contains("..") {
        return None;
    }
    let section = if parts.len() == base + 5 {
        parts[base + 4]
    } else {
        ""
    };
    if parts.len() == base + 5
        && (section.is_empty() || !erpx_pos_product_ui::screens::pos_report_section_ok(section))
    {
        return None;
    }
    pos_receipts(row, raw, id, section)
}

pub(super) fn pos_front_report_route(row: &Row, slug: &str, raw: &str, path: &str) -> Option<PosRecord> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 14
        || parts[1] != "front"
        || parts[2] != slug
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "front-desk"
        || parts[10] != "records"
        || parts[11] != "pos_report"
    {
        return None;
    }
    for segment in [parts[3], parts[4], parts[6], parts[8]] {
        if segment.trim() != segment || !record_id_ok(segment) {
            return None;
        }
    }
    if parts[4] != "pos" {
        return None;
    }
    let id = parts[12];
    if !record_id_ok(id) || id.contains("..") {
        return None;
    }
    let section = parts[13];
    if section.is_empty()
        || !erpx_pos_product_ui::screens::front_desk_record_ok("pos_day_report", section)
    {
        return None;
    }
    pos_receipts(row, raw, id, section)
}

pub(super) fn pos_record(row: &Row, slug: &str) -> Option<PosRecord> {
    if slug.is_empty() {
        return None;
    }
    let href = row.href.as_deref()?;
    let path = href.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/holdings/") {
        return pos_report_route(row, slug, href, path);
    }
    if path.starts_with("/front/") {
        return pos_front_report_route(row, slug, href, path);
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 5 || parts[0] != "" || parts[1] != "pos" || parts[2] != slug {
        return None;
    }
    let id = parts[4];
    if !record_id_ok(id) {
        return None;
    }
    if row.source_id.as_deref().is_some_and(|source| source != id) {
        return None;
    }
    match parts[3] {
        "ticket" => Some(PosRecord::Ticket(id.to_owned())),
        "sale" => Some(PosRecord::Sale(id.to_owned())),
        "shift" => Some(PosRecord::Shift(id.to_owned())),
        "receipt" => Some(PosRecord::Receipt(id.to_owned())),
        "day-report" => pos_day_report(row, href, id, ""),
        "initial-stock" | "initial-physical-stock" => {
            Some(PosRecord::InitialStock(id.to_owned()))
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PosEntry {
    Nav,
    BranchSale { branch: String },
    Unavailable,
}

pub(super) fn pos_entry(slug: &str, raw: Option<String>) -> PosEntry {
    let Some(raw) = raw else {
        return PosEntry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let branch_sale = parts.len() == 8
        && parts[1] == "front"
        && parts[5] == "branches"
        && parts[7] == "sale";
    if !branch_sale {
        return PosEntry::Nav;
    }
    let Some(decoded) = pct_decode(&raw) else {
        return PosEntry::Unavailable;
    };
    if !crate::front_access::valid_return_path(&raw) || !crate::safe_nav_href(&decoded) {
        return PosEntry::Unavailable;
    }
    if slug.is_empty() {
        return PosEntry::Unavailable;
    }
    let clean = |index: usize| -> Option<String> {
        let segment = pct_decode(parts.get(index)?)?;
        (record_id_ok(&segment) && !segment.contains('/')).then_some(segment)
    };
    if pct_decode(parts[2]).as_deref() != Some(slug)
        || pct_decode(parts[4]).as_deref() != Some("pos")
        || clean(3).is_none()
    {
        return PosEntry::Unavailable;
    }
    match clean(6) {
        Some(branch) => PosEntry::BranchSale { branch },
        None => PosEntry::Unavailable,
    }
}

pub(super) fn pos_raw_route() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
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
        setting("ERPX_POS_ROUTE")
    }
}

#[component]
pub(super) fn PosHomeView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PosHome(port.0, slug)
}

#[component]
pub(super) fn PosSaleListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::SaleList(port.0, slug)
}

#[component]
pub(super) fn PosTicketView(port: PosPort, id: String) -> Element {
    erpx_pos_product_ui::CashTicket(port.0, id)
}

#[component]
pub(super) fn PosShiftListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::ShiftList(port.0, slug)
}

#[component]
pub(super) fn PosSaleRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::SaleRecord(port.0, slug, id)
}

#[component]
pub(super) fn PosShiftRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::ShiftRecord(port.0, slug, id)
}

#[component]
pub(super) fn PosKitchenListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::KitchenList(port.0, slug)
}

#[component]
pub(super) fn PosHistoryListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::HistoryList(port.0, slug)
}

#[component]
pub(super) fn PosDayCloseListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::DayCloseList(port.0, slug)
}

#[component]
pub(super) fn PosSettingsListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::SettingsList(port.0, slug)
}

#[component]
pub(super) fn PosDayReportRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::DayReportRecord(port.0, slug, id, String::new())
}

#[component]
pub(super) fn PosReportReceiptsView(
    slug: String,
    date: String,
    register: String,
    shift: String,
    currency: String,
) -> Element {
    rsx! {
        section { class: "fx-card", aria_label: "POS report receipts",
            h2 { class: "fx-h2", "POS report receipts" }
            p { class: "fx-muted", "{date} · register {register} · shift {shift} · {currency}" }
            p { class: "fx-muted", "Receipts for this business date are unavailable here. The typed owner route record-details/pos_report/:id (posReportReceipts) has no POS port support yet, so no day-close record was loaded for this link in {slug}." }
        }
    }
}

#[component]
pub(super) fn PosInitialStockListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::InitialStockList(port.0, slug)
}

#[component]
pub(super) fn PosInitialStockRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::InitialStockRecord(port.0, slug, id)
}

#[component]
pub(super) fn PosRoomChargeReviewsView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::RoomChargeReviews(port.0, slug)
}

#[component]
pub(super) fn PosRoomChargeSubmitView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::RoomChargeSubmitPanel(port.0, slug)
}

#[component]
pub(super) fn PosProviderPaymentsView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::ProviderPayments(port.0, slug)
}

#[component]
pub(super) fn PosReceiptRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::ReceiptRecord(port.0, slug, id)
}

#[component]
pub(super) fn PosPendingTransfersView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PendingTransfers(port.0, slug)
}

#[component]
pub(super) fn PosReadinessView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PosReadiness(port.0, slug)
}

#[component]
pub(super) fn PosStartupView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PosStartup(port.0, slug)
}

#[component]
pub(super) fn PosPackageNoticeView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PosPackageNotice(port.0, slug)
}

#[component]
pub(super) fn PosFrontDeskRecordView(
    port: PosPort,
    slug: String,
    kind: String,
    id: String,
    section: String,
) -> Element {
    erpx_pos_product_ui::screens::FrontDeskRecord(port.0, slug, kind, id, section)
}

#[component]
pub(super) fn PosPanel(port: PosPort, slug: String, record: Option<PosRecord>) -> Element {
    let entry = pos_entry(&slug, pos_raw_route());
    let seeded_screen = match &entry {
        PosEntry::BranchSale { .. } => PosScreen::Sales,
        PosEntry::Nav | PosEntry::Unavailable => PosScreen::Home,
    };
    let mut screen = use_signal(|| seeded_screen);
    let mut seen_slug = use_signal(|| slug.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    if *seen_slug.read() != slug || *seen_entry.read() != entry {
        seen_slug.set(slug.clone());
        seen_entry.set(entry.clone());
        screen.set(seeded_screen);
    }
    if entry == PosEntry::Unavailable {
        return rsx! {
            section { class: "fx-card", aria_label: "Point of sale link unavailable",
                h2 { class: "fx-h2", "Link unavailable" }
                p { class: "fx-muted", "This link is unavailable. It may belong to another workspace, or you may not have access to this point of sale area." }
            }
        };
    }
    let mut sale_text = use_signal(String::new);
    let mut sale_id = use_signal(|| None::<String>);
    let mut shift_text = use_signal(String::new);
    let mut shift_id = use_signal(|| None::<String>);
    let mut day_text = use_signal(String::new);
    let mut day_id = use_signal(|| None::<String>);
    let mut stock_text = use_signal(String::new);
    let mut stock_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let sale_value = sale_text.read().clone();
    let shift_value = shift_text.read().clone();
    let day_value = day_text.read().clone();
    let stock_value = stock_text.read().clone();
    let sale = sale_id.read().clone();
    let shift = shift_id.read().clone();
    let day = day_id.read().clone();
    let stock = stock_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Point of sale",
            PosPackageNoticeView { port: port.clone(), slug: slug.clone() }
            nav { class: "fx-tiles", aria_label: "Point of sale screens",
                button {
                    class: if now == PosScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Home { "true" } else { "false" },
                    aria_label: "Open point of sale home",
                    onclick: move |_| screen.set(PosScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::Sales { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Sales { "true" } else { "false" },
                    aria_label: "Open sales",
                    onclick: move |_| screen.set(PosScreen::Sales),
                    span { class: "fx-tile-label", "Sales" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::Ticket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Ticket { "true" } else { "false" },
                    aria_label: "Open cash ticket",
                    onclick: move |_| screen.set(PosScreen::Ticket),
                    span { class: "fx-tile-label", "Ticket" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::Shifts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Shifts { "true" } else { "false" },
                    aria_label: "Open shifts",
                    onclick: move |_| screen.set(PosScreen::Shifts),
                    span { class: "fx-tile-label", "Shifts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::SaleRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::SaleRecord { "true" } else { "false" },
                    aria_label: "Open sale record",
                    onclick: move |_| screen.set(PosScreen::SaleRecord),
                    span { class: "fx-tile-label", "Sale record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::ShiftRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::ShiftRecord { "true" } else { "false" },
                    aria_label: "Open shift record",
                    onclick: move |_| screen.set(PosScreen::ShiftRecord),
                    span { class: "fx-tile-label", "Shift record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::Kitchen { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Kitchen { "true" } else { "false" },
                    aria_label: "Open kitchen",
                    onclick: move |_| screen.set(PosScreen::Kitchen),
                    span { class: "fx-tile-label", "Kitchen" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::History { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::History { "true" } else { "false" },
                    aria_label: "Open history",
                    onclick: move |_| screen.set(PosScreen::History),
                    span { class: "fx-tile-label", "History" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::DayClose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::DayClose { "true" } else { "false" },
                    aria_label: "Open day close",
                    onclick: move |_| screen.set(PosScreen::DayClose),
                    span { class: "fx-tile-label", "Day close" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::Settings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Settings { "true" } else { "false" },
                    aria_label: "Open settings",
                    onclick: move |_| screen.set(PosScreen::Settings),
                    span { class: "fx-tile-label", "Settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::DayReport { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::DayReport { "true" } else { "false" },
                    aria_label: "Open day report",
                    onclick: move |_| screen.set(PosScreen::DayReport),
                    span { class: "fx-tile-label", "Day report" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::InitialStock { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::InitialStock { "true" } else { "false" },
                    aria_label: "Open initial stock",
                    onclick: move |_| screen.set(PosScreen::InitialStock),
                    span { class: "fx-tile-label", "Initial stock" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::InitialStockRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::InitialStockRecord { "true" } else { "false" },
                    aria_label: "Open initial stock record",
                    onclick: move |_| screen.set(PosScreen::InitialStockRecord),
                    span { class: "fx-tile-label", "Initial stock record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::RoomCharges { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::RoomCharges { "true" } else { "false" },
                    aria_label: "Open room charges",
                    onclick: move |_| screen.set(PosScreen::RoomCharges),
                    span { class: "fx-tile-label", "Room charges" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::ProviderPayments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::ProviderPayments { "true" } else { "false" },
                    aria_label: "Open provider payments",
                    onclick: move |_| screen.set(PosScreen::ProviderPayments),
                    span { class: "fx-tile-label", "Provider payments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::Receipt { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Receipt { "true" } else { "false" },
                    aria_label: "Open receipt",
                    onclick: move |_| screen.set(PosScreen::Receipt),
                    span { class: "fx-tile-label", "Receipt" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::PendingTransfers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::PendingTransfers { "true" } else { "false" },
                    aria_label: "Open pending transfers",
                    onclick: move |_| screen.set(PosScreen::PendingTransfers),
                    span { class: "fx-tile-label", "Pending transfers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::Readiness { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Readiness { "true" } else { "false" },
                    aria_label: "Open readiness",
                    onclick: move |_| screen.set(PosScreen::Readiness),
                    span { class: "fx-tile-label", "Readiness" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == PosScreen::Startup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Startup { "true" } else { "false" },
                    aria_label: "Open startup",
                    onclick: move |_| screen.set(PosScreen::Startup),
                    span { class: "fx-tile-label", "Startup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                PosScreen::Home => rsx! {
                    PosHomeView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Sales => rsx! {
                    PosSaleListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Ticket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{sale_value}",
                            placeholder: "Sale id",
                            aria_label: "Sale id",
                            oninput: move |evt| sale_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&sale_value).is_none(),
                            onclick: move |_| sale_id.set(pos_id(&sale_text.read())),
                            "Open ticket"
                        }
                    }
                    if let Some(id) = &sale {
                        div { key: "{id}",
                            PosTicketView { port: port.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sale id to open the ticket." }
                    }
                },
                PosScreen::Shifts => rsx! {
                    PosShiftListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::SaleRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{sale_value}",
                            placeholder: "Sale id",
                            aria_label: "Sale id",
                            oninput: move |evt| sale_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&sale_value).is_none(),
                            onclick: move |_| sale_id.set(pos_id(&sale_text.read())),
                            "Open sale record"
                        }
                    }
                    if let Some(id) = &sale {
                        div { key: "{id}",
                            PosSaleRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sale id to open the sale record." }
                    }
                },
                PosScreen::ShiftRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{shift_value}",
                            placeholder: "Shift id",
                            aria_label: "Shift id",
                            oninput: move |evt| shift_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&shift_value).is_none(),
                            onclick: move |_| shift_id.set(pos_id(&shift_text.read())),
                            "Open shift record"
                        }
                    }
                    if let Some(id) = &shift {
                        div { key: "{id}",
                            PosShiftRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a shift id to open the shift record." }
                    }
                },
                PosScreen::Kitchen => rsx! {
                    PosKitchenListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::History => rsx! {
                    PosHistoryListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::DayClose => rsx! {
                    PosDayCloseListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Settings => rsx! {
                    PosSettingsListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::DayReport => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{day_value}",
                            placeholder: "Day close id",
                            aria_label: "Day close id",
                            oninput: move |evt| day_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&day_value).is_none(),
                            onclick: move |_| day_id.set(pos_id(&day_text.read())),
                            "Open day report"
                        }
                    }
                    if let Some(id) = &day {
                        div { key: "{id}",
                            PosDayReportRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a day close id to open the day report." }
                    }
                },
                PosScreen::InitialStock => rsx! {
                    PosInitialStockListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::InitialStockRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stock_value}",
                            placeholder: "Initial stock id",
                            aria_label: "Initial stock id",
                            oninput: move |evt| stock_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&stock_value).is_none(),
                            onclick: move |_| stock_id.set(pos_id(&stock_text.read())),
                            "Open initial stock record"
                        }
                    }
                    if let Some(id) = &stock {
                        div { key: "{id}",
                            PosInitialStockRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an initial stock id to open the initial stock record." }
                    }
                },
                PosScreen::RoomCharges => rsx! {
                    PosRoomChargeSubmitView { port: port.clone(), slug: slug.clone() }
                    PosRoomChargeReviewsView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::ProviderPayments => rsx! {
                    PosProviderPaymentsView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Receipt => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{sale_value}",
                            placeholder: "Sale id",
                            aria_label: "Sale id",
                            oninput: move |evt| sale_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&sale_value).is_none(),
                            onclick: move |_| sale_id.set(pos_id(&sale_text.read())),
                            "Open receipt"
                        }
                    }
                    if let Some(id) = &sale {
                        div { key: "{id}",
                            PosReceiptRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sale id to open the receipt." }
                    }
                },
                PosScreen::PendingTransfers => rsx! {
                    PosPendingTransfersView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Readiness => rsx! {
                    PosReadinessView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Startup => rsx! {
                    PosStartupView { port: port.clone(), slug: slug.clone() }
                },
            }
            match &record {
                Some(PosRecord::Ticket(id)) if !(now == PosScreen::Ticket && sale.as_ref() == Some(id)) => rsx! {
                    div { key: "pos-record-ticket-{id}",
                        PosTicketView { port: port.clone(), id: id.clone() }
                    }
                },
                Some(PosRecord::Sale(id)) if !(now == PosScreen::SaleRecord && sale.as_ref() == Some(id)) => rsx! {
                    div { key: "pos-record-sale-{id}",
                        PosFrontDeskRecordView { port: port.clone(), slug: slug.clone(), kind: "pos_sale".to_owned(), id: id.clone(), section: String::new() }
                    }
                },
                Some(PosRecord::Shift(id)) if !(now == PosScreen::ShiftRecord && shift.as_ref() == Some(id)) => rsx! {
                    div { key: "pos-record-shift-{id}",
                        PosFrontDeskRecordView { port: port.clone(), slug: slug.clone(), kind: "pos_shift".to_owned(), id: id.clone(), section: String::new() }
                    }
                },
                Some(PosRecord::Receipt(id)) if !(now == PosScreen::Receipt && sale.as_ref() == Some(id)) => rsx! {
                    div { key: "pos-record-receipt-{id}",
                        PosFrontDeskRecordView { port: port.clone(), slug: slug.clone(), kind: "pos_receipt".to_owned(), id: id.clone(), section: String::new() }
                    }
                },
                Some(PosRecord::DayReport(id, section)) if !(now == PosScreen::DayReport && day.as_ref() == Some(id)) => rsx! {
                    div { key: "pos-record-day-report-{id}",
                        PosFrontDeskRecordView { port: port.clone(), slug: slug.clone(), kind: "pos_day_report".to_owned(), id: id.clone(), section: section.clone() }
                    }
                },
                Some(PosRecord::ReportReceipts(date, _section, register, shift, currency)) => rsx! {
                    div { key: "pos-record-report-receipts-{date}",
                        PosReportReceiptsView { slug: slug.clone(), date: date.clone(), register: register.clone(), shift: shift.clone(), currency: currency.clone() }
                    }
                },
                Some(PosRecord::InitialStock(id)) if !(now == PosScreen::InitialStockRecord && stock.as_ref() == Some(id)) => rsx! {
                    div { key: "pos-record-initial-stock-{id}",
                        PosFrontDeskRecordView { port: port.clone(), slug: slug.clone(), kind: "pos_initial_stock".to_owned(), id: id.clone(), section: String::new() }
                    }
                },
                _ => rsx! {},
            }
        }
    }
}
