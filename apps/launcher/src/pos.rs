use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pos_product_ui::{
    CashTicket, DayCloseList, DayReportRecord, FrontDeskRecord, HistoryList, HttpPosPort,
    InitialStockList,
    InitialStockRecord, KitchenList, PendingTransfers, PosHome, PosPackageNotice, PosPort,
    PosReadiness, PosStartup, ProviderPayments, ReceiptRecord, RoomChargeReviews,
    RoomChargeSubmitPanel, SaleList, SaleRecord, SettingsList, ShiftList, ShiftRecord,
};
use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NOTICE, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap, go,
    launch_path, pick_still_valid, role_query, roles_revoked, visible_options,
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

pub(crate) fn foreign_front(path: &str, host: Option<&str>) -> bool {
    let Some(slug) = host.and_then(erpx_client::slug_for_host) else {
        return false;
    };
    let mut parts = path.split('/');
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(""), Some("front"), Some(holding), Some(_), Some("pos")) if holding != slug
    )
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
    Reports,
    Approvals,
    InitialStock,
    InitialStockRecord,
    RoomCharges,
    ProviderPayments,
    Receipt,
    PendingTransfers,
    Readiness,
    Startup,
    RoleChoice,
    Notifications,
}

impl Screen {
    fn all() -> [Screen; 21] {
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
            Screen::Reports,
            Screen::Approvals,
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
            Screen::Reports => "pos-reports",
            Screen::Approvals => "pos-approvals",
            Screen::InitialStock => "pos-initial-stock",
            Screen::InitialStockRecord => "pos-initial-stock-record",
            Screen::RoomCharges => "pos-room-charges",
            Screen::ProviderPayments => "pos-provider-payments",
            Screen::Receipt => "pos-receipt",
            Screen::PendingTransfers => "pos-pending-transfers",
            Screen::Readiness => "pos-readiness",
            Screen::Startup => "pos-startup",
            Screen::RoleChoice => "pos-role-choice",
            Screen::Notifications => "pos-notifications",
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
            Screen::Reports => "Reports",
            Screen::Approvals => "Approvals",
            Screen::InitialStock => "Initial stock",
            Screen::InitialStockRecord => "Initial stock record",
            Screen::RoomCharges => "Room charges",
            Screen::ProviderPayments => "Provider payments",
            Screen::Receipt => "Receipt",
            Screen::PendingTransfers => "Pending transfers",
            Screen::Readiness => "Readiness",
            Screen::Startup => "Startup",
            Screen::RoleChoice => "Work role",
            Screen::Notifications => "Notifications",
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

fn business_date_ok(value: &str) -> bool {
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

fn arg_ok(value: &str) -> bool {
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

fn currency_ok(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn query_part(value: &str) -> Option<String> {
    let hex = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex(*bytes.get(index + 1)?)?;
            let low = hex(*bytes.get(index + 2)?)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn report_args(raw: &str) -> Option<(String, String, String)> {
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
        let key = query_part(key)?;
        let slot = match key.as_str() {
            "registerId" => &mut register,
            "shiftId" => &mut shift,
            "currency" => &mut currency,
            _ => continue,
        };
        if slot.is_some() {
            return None;
        }
        *slot = Some(query_part(value)?);
    }
    let register = register?;
    let shift = shift?;
    let currency = currency?;
    if !arg_ok(&register) || !arg_ok(&shift) || !currency_ok(&currency) {
        return None;
    }
    Some((register, shift, currency))
}

fn receipts_query(id: String, section: String, raw: &str) -> Entry {
    let section = match crate::select::record_section_from_raw(raw, &["overview"]) {
        Ok(Some(queried)) if section.is_empty() => queried,
        Ok(Some(queried)) if section == queried => section,
        Ok(Some(_)) => return Entry::Unavailable,
        Ok(None) => section,
        Err(()) => return Entry::Unavailable,
    };
    if !business_date_ok(&id) {
        return Entry::Unavailable;
    }
    let Some((register, shift, currency)) = report_args(raw) else {
        return Entry::Unavailable;
    };
    Entry::Link(Link::ReportReceipts(
        id, section, register, shift, currency,
    ))
}

fn holdings_report_query(entry: Entry, raw: &str) -> Entry {
    match entry {
        Entry::Link(Link::DayReport(id, section)) => receipts_query(id, section, raw),
        Entry::Link(Link::Reports) => {
            match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(_) => Entry::Link(Link::Reports),
                Err(()) => Entry::Unavailable,
            }
        }
        Entry::Link(Link::Sales) => {
            match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(_) => Entry::Link(Link::Sales),
                Err(()) => Entry::Unavailable,
            }
        }
        Entry::Link(Link::Approvals) => {
            match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(_) => Entry::Link(Link::Approvals),
                Err(()) => Entry::Unavailable,
            }
        }
        Entry::Link(Link::ApprovalsShifts) => {
            match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(_) => Entry::Link(Link::ApprovalsShifts),
                Err(()) => Entry::Unavailable,
            }
        }
        Entry::Link(Link::FrontDesk(kind, id, section)) => {
            match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(_) => Entry::Link(Link::FrontDesk(kind, id, section)),
                Err(()) => Entry::Unavailable,
            }
        }
        Entry::Link(Link::History) => {
            match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(_) => Entry::Link(Link::History),
                Err(()) => Entry::Unavailable,
            }
        }
        Entry::Link(Link::Settings) => {
            match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(_) => Entry::Link(Link::Settings),
                Err(()) => Entry::Unavailable,
            }
        }
        Entry::Link(Link::InitialStock(id)) => {
            match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(_) => Entry::Link(Link::InitialStock(id)),
                Err(()) => Entry::Unavailable,
            }
        }
        other => other,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Kitchen,
    History,
    Ticket(String),
    Sale(String),
    Shift(String),
    Receipt(String),
    DayReport(String, String),
    ReportReceipts(String, String, String, String, String),
    Reports,
    Approvals,
    ApprovalsShifts,
    InitialStock(String),
    FrontDesk(String, String, String),
    RoleChoice(RoleEntry),
    Launch(RoleEntry),
    Notifications,
    Sales,
    Shifts,
    Settings,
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

fn launch_key(pair: &str) -> String {
    let key = pair.split('=').next().unwrap_or(pair);
    let decoded = query_part(key).unwrap_or_else(|| key.to_owned());
    decoded
        .replace('+', " ")
        .trim()
        .trim_start_matches('?')
        .trim()
        .to_ascii_lowercase()
}

fn launch_denied_in(part: &str) -> bool {
    let mut current = part.to_owned();
    for _ in 0..4 {
        if current
            .split(['&', ';', '?', '#'])
            .filter(|pair| !pair.is_empty())
            .any(|pair| {
                matches!(
                    launch_key(pair).as_str(),
                    "access_token"
                        | "access-token"
                        | "accesstoken"
                        | "actor"
                        | "actor_id"
                        | "actorid"
                        | "assignment"
                        | "assignment_id"
                        | "assignmentid"
                        | "api-key"
                        | "api_key"
                        | "apikey"
                        | "company"
                        | "company_id"
                        | "companyid"
                        | "error"
                        | "principal"
                        | "principalid"
                        | "refresh-token"
                        | "refresh_token"
                        | "refreshtoken"
                        | "role"
                        | "secret"
                        | "session-id"
                        | "session_id"
                        | "sessionid"
                        | "subject"
                        | "tenant"
                        | "tenantid"
                        | "token"
                        | "user"
                        | "user_id"
                        | "userid"
                )
            })
        {
            return true;
        }
        let Some(decoded) = query_part(&current) else {
            break;
        };
        if decoded == current {
            break;
        }
        current = decoded;
    }
    false
}

fn launch_loop(value: &str) -> bool {
    let path = value.split(['?', '#']).next().unwrap_or(value);
    let Some(decoded) = query_part(path) else {
        return true;
    };
    decoded
        .split('/')
        .any(|segment| segment == "launch" || segment == "choose-work-role")
}

fn launch_fully(value: &str) -> Option<String> {
    let mut current = value.to_owned();
    for _ in 0..8 {
        let decoded = query_part(&current)?;
        if decoded == current {
            return Some(decoded);
        }
        current = decoded;
    }
    None
}

fn launch_target_ok(slug: &str, value: &str) -> bool {
    if value.is_empty()
        || value.len() > 2000
        || !value.starts_with('/')
        || value.starts_with("//")
    {
        return false;
    }
    if value.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return false;
    }
    let Some(decoded) = query_part(value) else {
        return false;
    };
    if decoded.starts_with("//")
        || decoded
            .bytes()
            .any(|b| b == b'\\' || b < 0x20 || b == 0x7f)
    {
        return false;
    }
    let path = value.split(['?', '#']).next().unwrap_or(value);
    if path.contains('\\') {
        return false;
    }
    let bytes = path.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes[i + 1].to_ascii_lowercase();
            let lo = bytes[i + 2].to_ascii_lowercase();
            if (hi == b'2' && lo == b'f')
                || (hi == b'5' && lo == b'c')
                || ((hi == b'0' || hi == b'1') && bytes[i + 2].is_ascii_hexdigit())
            {
                return false;
            }
        }
        i += 1;
    }
    for segment in path.split('/') {
        let Some(decoded) = launch_fully(segment) else {
            return false;
        };
        if decoded == "." || decoded == ".." || decoded.bytes().any(|byte| {
            matches!(byte, b'/' | b'\\' | b'?' | b'#') || byte < 0x20 || byte == 0x7f
        }) {
            return false;
        }
    }
    let mut segments = path.split('/');
    if segments.next() != Some("")
        || !matches!(segments.next(), Some("pos" | "front" | "holdings"))
    {
        return false;
    }
    segments.next() == Some(slug)
}

fn launch_scope_ok(value: &str) -> bool {
    let path = value.split(['?', '#']).next().unwrap_or(value);
    let mut segments = path.split('/');
    if segments.next() != Some("") || segments.next() != Some("holdings") {
        return true;
    }
    if segments.next().is_none_or(|slug| slug.is_empty()) {
        return false;
    }
    let Some(rest) = segments.map(query_part).collect::<Option<Vec<String>>>() else {
        return false;
    };
    if rest
        .iter()
        .any(|segment| segment.contains('/') || segment.contains('\\'))
    {
        return false;
    }
    let slug_of = |index: usize| {
        rest.get(index)
            .is_some_and(|segment| !segment.is_empty() && segment.len() <= 128)
    };
    match rest.first().map(String::as_str) {
        Some("branches") => {
            slug_of(1)
                && (rest.get(2).map(String::as_str) != Some("departments") || slug_of(3))
        }
        Some("departments") => slug_of(1),
        _ => true,
    }
}

fn launch_pairs(value: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut parts: Vec<&str> = Vec::new();
    if let Some((_, query)) = value.split_once('?') {
        parts.push(query);
    }
    if let Some((_, fragment)) = value.split_once('#') {
        parts.push(fragment.split_once('?').map_or(fragment, |(_, query)| query));
    }
    for part in parts {
        let part = part.split('#').next().unwrap_or(part);
        for pair in part.split(['&', ';']).filter(|pair| !pair.is_empty()) {
            let value = pair.split_once('=').map_or("", |(_, value)| value);
            pairs.push((launch_key(pair), query_part(value).unwrap_or_default()));
        }
    }
    pairs
}

fn launch_next_ok(slug: &str, value: &str, depth: usize) -> bool {
    if !erpx_ui::valid_return_path(value)
        || !launch_target_ok(slug, value)
        || !launch_scope_ok(value)
        || launch_loop(value)
        || launch_denied_in(value)
    {
        return false;
    }
    let pairs = launch_pairs(value);
    if depth == 0 {
        return pairs.iter().all(|(key, _)| key != "next");
    }
    pairs
        .iter()
        .filter(|(key, _)| key == "next")
        .all(|(_, inner)| launch_next_ok(slug, inner, depth - 1))
}

fn launch_company_ok(company: &str) -> bool {
    !company.is_empty()
        && company.len() <= 128
        && company.trim() == company
        && !company.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

fn launch_params(query: &str) -> Option<(String, String, bool)> {
    let query = query.split('#').next().unwrap_or(query);
    let mut company: Option<String> = None;
    let mut next: Option<String> = None;
    let mut notice: Option<String> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = query_part(key)?;
        let value = query_part(value)?;
        match key.as_str() {
            "companyId" if company.is_none() => company = Some(value),
            "next" if next.is_none() => next = Some(value),
            "notice" if notice.is_none() => notice = Some(value),
            _ => {}
        }
    }
    Some((company?, next?, notice.as_deref() == Some(NOTICE)))
}

fn launch_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    if slug.is_empty() {
        return Entry::Unavailable;
    }
    let Some((company, next, changed)) = launch_params(query) else {
        return Entry::Unavailable;
    };
    if !launch_company_ok(&company) || !launch_next_ok(slug, &next, 4) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Launch(RoleEntry {
        company,
        next,
        changed,
    }))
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

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    if path == "/choose-work-role" {
        return role_entry_for(slug, query);
    }
    if path.starts_with("/choose-work-role/") {
        return Entry::Unavailable;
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
            if parts[2] != slug || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry_for(slug, query);
        }
        return holdings_report_query(entry_for_report(path, slug), &raw);
    }
    if front_access_login_claim(path) {
        return entry_for_front_access_login(path);
    }
    if front_asset_claim(path) {
        return Entry::Unavailable;
    }
    if path.starts_with("/front/") {
        let cashier_parts: Vec<&str> = path.split('/').collect();
        if cashier_parts.len() == 11
            && cashier_parts.get(5) == Some(&"holding")
            && (cashier_parts.get(6) == Some(&"cashier")
                || cashier_parts.get(6) == Some(&"front-desk"))
            && cashier_parts.get(7) == Some(&"records")
        {
            let section_ok = match crate::select::record_section_from_raw(&raw, &["overview"]) {
                Ok(None) => true,
                Ok(Some(queried)) => queried == cashier_parts[10],
                Err(()) => false,
            };
            if !section_ok {
                return Entry::Unavailable;
            }
        }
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
    if id.trim() != id || !id_ok(id) || id.contains("..") {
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
        "initial-stock" | "initial-physical-stock" => {
            Entry::Link(Link::InitialStock(id.to_owned()))
        }
        _ => Entry::Unavailable,
    }
}

fn day_report_query(entry: Entry, raw: &str) -> Entry {
    if let Entry::Link(Link::FrontDesk(kind, id, section)) = &entry {
        if kind == "pos_day_report" {
            return receipts_query(id.clone(), section.clone(), raw);
        }
    }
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
    if base == 3
        && parts.get(1) == Some(&"holdings")
        && parts.len() > base + 1
        && (parts[base] == "pos" || seg_alias(parts[base], "pos"))
        && (parts[base + 1] == "reports" || seg_alias(parts[base + 1], "reports"))
    {
        if parts.len() != base + 2
            || parts[base] != "pos"
            || parts[base + 1] != "reports"
            || slug.is_empty()
            || parts[2] != slug
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Reports);
    }
    if base == 3
        && parts.get(1) == Some(&"holdings")
        && parts.len() > base + 1
        && (parts[base] == "pos" || seg_alias(parts[base], "pos"))
        && (parts[base + 1] == "sales" || seg_alias(parts[base + 1], "sales"))
    {
        if parts.len() != base + 2
            || parts[base] != "pos"
            || parts[base + 1] != "sales"
            || slug.is_empty()
            || parts[2] != slug
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Sales);
    }
    if base == 3
        && parts.get(1) == Some(&"holdings")
        && parts.len() > base + 2
        && (parts[base] == "pos" || seg_alias(parts[base], "pos"))
        && (parts[base + 1] == "approvals" || seg_alias(parts[base + 1], "approvals"))
        && (parts[base + 2] == "shifts" || seg_alias(parts[base + 2], "shifts"))
    {
        if parts.len() != base + 3
            || parts[base] != "pos"
            || parts[base + 1] != "approvals"
            || parts[base + 2] != "shifts"
            || slug.is_empty()
            || parts[2] != slug
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::ApprovalsShifts);
    }
    if base == 3
        && parts.get(1) == Some(&"holdings")
        && parts.len() > base + 1
        && (parts[base] == "pos" || seg_alias(parts[base], "pos"))
        && (parts[base + 1] == "approvals" || seg_alias(parts[base + 1], "approvals"))
    {
        if parts.len() != base + 2
            || parts[base] != "pos"
            || parts[base + 1] != "approvals"
            || slug.is_empty()
            || parts[2] != slug
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Approvals);
    }
    if base == 3
        && parts.get(1) == Some(&"holdings")
        && parts.len() > base + 2
        && (parts[base] == "pos" || seg_alias(parts[base], "pos"))
        && (parts[base + 1] == "settings" || seg_alias(parts[base + 1], "settings"))
        && (parts[base + 2] == "initial-stock"
            || seg_alias(parts[base + 2], "initial-stock"))
    {
        if parts.len() != base + 4
            || parts[base] != "pos"
            || parts[base + 1] != "settings"
            || parts[base + 2] != "initial-stock"
            || slug.is_empty()
            || parts[2] != slug
        {
            return Entry::Unavailable;
        }
        let id = parts[base + 3];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::InitialStock(id.to_owned()));
    }
    if base == 3
        && parts.get(1) == Some(&"holdings")
        && parts.len() > base + 1
        && (parts[base] == "pos" || seg_alias(parts[base], "pos"))
        && (parts[base + 1] == "settings" || seg_alias(parts[base + 1], "settings"))
    {
        if parts.len() != base + 2
            || parts[base] != "pos"
            || parts[base + 1] != "settings"
            || slug.is_empty()
            || parts[2] != slug
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Settings);
    }
    if base == 3
        && parts.get(1) == Some(&"holdings")
        && parts.len() > base + 2
        && (parts[base] == "pos" || seg_alias(parts[base], "pos"))
        && (parts[base + 1] == "receipts" || seg_alias(parts[base + 1], "receipts"))
    {
        if !((parts.len() == base + 3)
            || (parts.len() == base + 4 && parts[base + 3] == "overview"))
            || parts[base] != "pos"
            || parts[base + 1] != "receipts"
            || slug.is_empty()
            || parts[2] != slug
        {
            return Entry::Unavailable;
        }
        let id = parts[base + 2];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::FrontDesk(
            "pos_sale".to_owned(),
            id.to_owned(),
            "overview".to_owned(),
        ));
    }
    if base == 3
        && parts.get(1) == Some(&"holdings")
        && parts.len() == base + 2
        && (parts[base] == "pos" || seg_alias(parts[base], "pos"))
        && (parts[base + 1] == "receipts" || seg_alias(parts[base + 1], "receipts"))
    {
        if parts[base] != "pos"
            || parts[base + 1] != "receipts"
            || slug.is_empty()
            || parts[2] != slug
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::History);
    }
    let pane_alias = parts
        .get(3)
        .is_some_and(|seg| seg_alias(seg, "@record"));
    let claim_base = if pane_alias { 4 } else { base };
    if parts.get(1) == Some(&"holdings")
        && parts.len() > claim_base + 2
        && (parts[claim_base] == "pos" || seg_alias(parts[claim_base], "pos"))
        && (parts[claim_base + 1] == "records"
            || seg_alias(parts[claim_base + 1], "records"))
        && (parts[claim_base + 2] == "pos_report"
            || seg_alias(parts[claim_base + 2], "pos_report"))
        && (pane_alias
            || seg_alias(parts[claim_base], "pos")
            || seg_alias(parts[claim_base + 1], "records")
            || seg_alias(parts[claim_base + 2], "pos_report"))
    {
        return Entry::Unavailable;
    }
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

fn seg_alias(seg: &str, want: &str) -> bool {
    seg != want && matches!(query_part(seg), Some(d) if d.trim().eq_ignore_ascii_case(want))
}

fn front_access_login_claim(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let decoded = |index: usize| parts.get(index).copied().and_then(query_part);
    let first = matches!(decoded(1), Some(seg) if seg.trim().eq_ignore_ascii_case("front-access"))
        || parts
            .get(1)
            .is_some_and(|seg| seg.trim().eq_ignore_ascii_case("front-access"));
    if first
        && (matches!(decoded(2), Some(seg) if seg.trim().eq_ignore_ascii_case("login"))
            || parts
                .get(2)
                .is_some_and(|seg| seg.trim().to_ascii_lowercase().starts_with("log"))
            || matches!(decoded(3), Some(seg) if seg.trim().eq_ignore_ascii_case("login")))
    {
        return true;
    }
    if path.to_ascii_lowercase().starts_with("/front-access/lo") {
        return true;
    }
    if let Some(decoded_path) = query_part(path) {
        let lowered = decoded_path.trim().to_ascii_lowercase();
        if lowered == "/front-access/login" || lowered.starts_with("/front-access/login/") {
            return true;
        }
    }
    false
}

fn entry_for_front_access_login(path: &str) -> Entry {
    if path == "/front-access/login" {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn front_asset_claim(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let asset = |seg: Option<&str>| {
        matches!(seg.and_then(query_part).as_deref(), Some("icon" | "manifest.webmanifest"))
            || matches!(
                seg.map(|value| value.trim().to_ascii_lowercase()).as_deref(),
                Some("icon" | "manifest.webmanifest")
            )
    };
    let first = matches!(parts.get(1).copied().and_then(query_part).as_deref(), Some(seg) if seg.trim().eq_ignore_ascii_case("front-access"))
        || parts
            .get(1)
            .is_some_and(|seg| seg.trim().eq_ignore_ascii_case("front-access"));
    if first && asset(parts.get(2).copied()) {
        return true;
    }
    let lowered = path.trim().to_ascii_lowercase();
    if lowered.starts_with("/front-access/icon") || lowered.starts_with("/front-access/manifest.webmanifest") {
        return true;
    }
    if let Some(decoded_path) = query_part(path) {
        let lowered = decoded_path.trim().to_ascii_lowercase();
        if lowered.starts_with("/front-access/icon") || lowered.starts_with("/front-access/manifest.webmanifest") {
            return true;
        }
    }
    false
}

fn entry_for_front_desk(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if let Some(seg) = parts.get(5).copied() {
        if matches!(seg, "icon" | "logo" | "apple-icon.png" | "manifest.webmanifest")
            || ["icon", "logo", "apple-icon.png", "manifest.webmanifest"]
                .iter()
                .any(|want| seg_alias(seg, want))
        {
            return Entry::Unavailable;
        }
    }
    if let Some(seg) = parts.get(5).copied() {
        if seg_alias(seg, "holding") {
            return Entry::Unavailable;
        }
    }
    let tail = if parts.last() == Some(&"") {
        parts.get(parts.len().saturating_sub(2)).copied()
    } else {
        parts.last().copied()
    };
    if let Some(seg) = tail {
        if seg_alias(seg, "kitchen") {
            return Entry::Unavailable;
        }
    }
    if tail == Some("kitchen") {
        return entry_for_kitchen(path.strip_suffix('/').unwrap_or(path), slug);
    }
    if parts.get(5) == Some(&"departments") && parts.len() == 7 {
        return entry_for_department(path, slug);
    }
    if parts.get(5) == Some(&"departments")
        && parts.len() == 8
        && parts.get(7) == Some(&"")
    {
        return entry_for_department(path.strip_suffix('/').unwrap_or(path), slug);
    }
    if parts.len() == 7
        && parts
            .get(5)
            .is_some_and(|seg| *seg == "branches" || seg_alias(seg, "branches"))
    {
        return entry_for_branch(path, slug);
    }
    if parts.len() == 8
        && parts.get(7) == Some(&"")
        && parts
            .get(5)
            .is_some_and(|seg| *seg == "branches" || seg_alias(seg, "branches"))
    {
        return entry_for_branch(path.strip_suffix('/').unwrap_or(path), slug);
    }
    if parts.get(5) == Some(&"cashier") {
        return entry_for_cashier(path, slug);
    }
    if parts.get(5) == Some(&"holding") && parts.get(6) == Some(&"cashier") {
        return entry_for_holding_cashier(path, slug);
    }
    if parts.get(5) == Some(&"holding") && parts.get(6) == Some(&"notifications") {
        return entry_for_holding_notifications(path, slug);
    }
    if parts.get(5) == Some(&"holding") && parts.get(6) == Some(&"front-desk") {
        return entry_for_holding_front_desk(path, slug);
    }
    if parts
        .get(5)
        .is_some_and(|seg| *seg == "holding" || seg_alias(seg, "holding"))
        && parts
            .get(6)
            .is_some_and(|seg| *seg == "front-desk" || seg_alias(seg, "front-desk"))
        && parts
            .get(7)
            .is_some_and(|seg| *seg == "records" || seg_alias(seg, "records"))
    {
        return Entry::Unavailable;
    }
    if let Some(seg) = parts.get(5).copied() {
        if seg_alias(seg, "history") {
            return Entry::Unavailable;
        }
    }
    if parts.get(5) == Some(&"history") {
        return entry_for_history(path, slug);
    }
    if matches!(
        parts.get(5).copied(),
        Some(
            "front-desk"
                | "guest-accounts"
                | "housekeeping"
                | "night-audit"
                | "notifications"
                | "reservations"
                | "rooms"
                | "sale"
                | "shifts"
                | "today"
        )
    ) {
        return entry_for_front_list(path, slug);
    }
    if let Some(seg) = parts.get(5).copied() {
        if [
            "front-desk",
            "guest-accounts",
            "housekeeping",
            "night-audit",
            "notifications",
            "reservations",
            "rooms",
            "sale",
            "shifts",
            "today",
        ]
        .iter()
        .any(|want| seg_alias(seg, want))
        {
            return Entry::Unavailable;
        }
    }
    if receipt_parts(&parts).is_some() {
        return entry_for_receipt(path, slug);
    }
    if parts.get(5) == Some(&"holding")
        && parts
            .get(6)
            .is_some_and(|seg| *seg == "rooms" || seg_alias(seg, "rooms"))
        && parts
            .get(7)
            .is_some_and(|seg| *seg == "records" || seg_alias(seg, "records"))
    {
        if slug.is_empty()
            || parts[2] != slug
            || parts.len() != 11
            || parts[6] != "rooms"
            || parts[7] != "records"
        {
            return Entry::Unavailable;
        }
        let company = parts[3];
        if company.trim() != company || !id_ok(company) || company.contains("..") {
            return Entry::Unavailable;
        }
        let kind = parts[8];
        if kind.trim() != kind || !id_ok(kind) || kind.contains("..") {
            return Entry::Unavailable;
        }
        let id = parts[9];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        let legacy_authorized = parts[4] == "pms"
            && parts[10] == "overview"
            && matches!(
                kind,
                "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
            );
        if legacy_authorized {
            return Entry::Nav;
        }
        return Entry::Unavailable;
    }
    if parts.len() == 11
        && (parts[5] == "branches" || seg_alias(parts[5], "branches"))
        && (parts[7] == "sale" || seg_alias(parts[7], "sale"))
        && (parts[8] == "receipts" || seg_alias(parts[8], "receipts"))
    {
        return Entry::Unavailable;
    }
    if parts.get(5) == Some(&"holding") && parts.len() == 7 {
        return entry_for_holding_list(path, slug);
    }
    if parts.get(5) == Some(&"holding") && parts.len() == 8 && parts.get(7) == Some(&"") {
        return Entry::Unavailable;
    }
    if parts.get(5) == Some(&"holding")
        && parts
            .get(6)
            .is_some_and(|seg| *seg == "guest-accounts" || seg_alias(seg, "guest-accounts"))
    {
        return entry_for_guest_records(path, slug, 6);
    }
    if parts.get(5) == Some(&"holding") {
        return entry_for_holding(path, slug);
    }
    if parts.get(5) == Some(&"branches") && parts.get(7) == Some(&"reservations") {
        return entry_for_reservations(path, slug);
    }
    if parts.get(5) == Some(&"departments") {
        if let Some(seg) = parts.get(7).copied() {
            if seg_alias(seg, "reservations") {
                return Entry::Unavailable;
            }
        }
    }
    if parts.get(7) == Some(&"reservations") {
        if let Some(seg) = parts.get(5).copied() {
            if seg_alias(seg, "departments") {
                return Entry::Unavailable;
            }
        }
    }
    if parts.get(5) == Some(&"departments") && parts.get(7) == Some(&"reservations") {
        return entry_for_reservations(path, slug);
    }
    if parts.get(5) == Some(&"branches") && parts.get(7) == Some(&"guest-accounts") {
        return entry_for_guest_accounts(path, slug);
    }
    let fam = |seg: Option<&&str>, want: &str| {
        seg.is_some_and(|seg| *seg == want || seg_alias(seg, want))
    };
    if fam(parts.get(5), "departments") && fam(parts.get(7), "guest-accounts") {
        return entry_for_guest_records(path, slug, 7);
    }
    if fam(parts.get(5), "branches")
        && fam(parts.get(7), "departments")
        && fam(parts.get(9), "guest-accounts")
    {
        return entry_for_guest_records(path, slug, 9);
    }
    if fam(parts.get(5), "branches") && fam(parts.get(7), "departments") {
        if parts.get(9).is_some_and(|seg| seg_alias(seg, "night-audit")) {
            return Entry::Unavailable;
        }
    }
    if parts.get(9) == Some(&"night-audit") {
        return entry_for_night_audit(path, slug);
    }
    if parts.get(5) == Some(&"departments") {
        if let Some(seg) = parts.get(7).copied() {
            if seg_alias(seg, "night-audit") {
                return Entry::Unavailable;
            }
        }
    }
    if parts.get(5) == Some(&"departments") && parts.get(7) == Some(&"night-audit") {
        return entry_for_night_audit(path, slug);
    }
    if parts.get(9) == Some(&"housekeeping") {
        return entry_for_housekeeping(path, slug);
    }
    if parts.get(5) == Some(&"branches") {
        if let Some(seg) = parts.get(7).copied() {
            if seg_alias(seg, "housekeeping") {
                return Entry::Unavailable;
            }
        }
    }
    if parts.get(5) == Some(&"branches") && parts.get(7) == Some(&"housekeeping") {
        return entry_for_housekeeping(path, slug);
    }
    if fam(parts.get(5), "departments")
        && fam(parts.get(7), "front-desk")
        && fam(parts.get(8), "records")
        && !(parts.get(5) == Some(&"departments")
            && parts.get(7) == Some(&"front-desk")
            && parts.get(8) == Some(&"records"))
    {
        return Entry::Unavailable;
    }
    if parts.get(5) == Some(&"departments")
        && parts.get(7) == Some(&"front-desk")
        && parts.get(8) == Some(&"records")
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 12 {
            return Entry::Unavailable;
        }
        for segment in [parts[3], parts[4], parts[6], parts[9]] {
            if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
                return Entry::Unavailable;
            }
        }
        let id = parts[10];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        let legacy_authorized = parts[4] == "pms"
            && parts[11] == "overview"
            && matches!(
                parts[9],
                "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
            );
        let owner_kind = if parts[9] == "pos_report" {
            "pos_day_report"
        } else {
            parts[9]
        };
        let pos_authorized = parts[4] == "pos"
            && !parts[11].is_empty()
            && erpx_pos_product_ui::screens::front_desk_record_ok(owner_kind, parts[11]);
        if legacy_authorized {
            return Entry::Nav;
        }
        if pos_authorized {
            return Entry::Link(Link::FrontDesk(
                owner_kind.to_owned(),
                id.to_owned(),
                parts[11].to_owned(),
            ));
        }
        return Entry::Unavailable;
    }
    if parts.get(1) == Some(&"front")
        && parts.get(5) == Some(&"branches")
        && parts.get(7) == Some(&"departments")
        && parts.get(9) == Some(&"rooms")
        && parts.get(10) == Some(&"records")
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 14 {
            return Entry::Unavailable;
        }
        for segment in [parts[3], parts[4], parts[6], parts[8], parts[11]] {
            if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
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
        return if authorized {
            Entry::Nav
        } else {
            Entry::Unavailable
        };
    }
    if fam(parts.get(5), "branches")
        && fam(parts.get(7), "departments")
        && parts
            .get(9)
            .is_some_and(|seg| *seg == "shifts" || seg_alias(seg, "shifts"))
    {
        return entry_for_branch_department_shifts(path, slug);
    }
    if fam(parts.get(5), "branches")
        && fam(parts.get(7), "departments")
        && parts
            .get(9)
            .is_some_and(|seg| *seg == "sale" || seg_alias(seg, "sale"))
    {
        return entry_for_branch_department_sale(path, slug);
    }
    if fam(parts.get(5), "departments")
        && parts
            .get(7)
            .is_some_and(|seg| *seg == "sale" || seg_alias(seg, "sale"))
    {
        return entry_for_department_sale(path, slug);
    }
    if fam(parts.get(5), "departments")
        && parts
            .get(7)
            .is_some_and(|seg| *seg == "shifts" || seg_alias(seg, "shifts"))
    {
        return entry_for_department_shifts(path, slug);
    }
    if fam(parts.get(5), "branches")
        && parts
            .get(7)
            .is_some_and(|seg| *seg == "sale" || seg_alias(seg, "sale"))
    {
        return entry_for_branch_sale(path, slug);
    }
    if fam(parts.get(5), "branches")
        && parts
            .get(7)
            .is_some_and(|seg| *seg == "shifts" || seg_alias(seg, "shifts"))
    {
        return entry_for_branch_shifts(path, slug);
    }
    if parts.len() < 11
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || !matches!(parts[9], "front-desk" | "cashier")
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
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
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

fn receipt_parts(parts: &[&str]) -> Option<(Vec<usize>, usize, usize)> {
    let claim = |seg: &str, want: &str| *seg == *want || seg_alias(seg, want);
    let lit = |index: usize, want: &str| parts.get(index).is_some_and(|seg| claim(seg, want));
    let tab_ok = |index: usize| {
        parts
            .get(index)
            .is_some_and(|seg| ["sale", "history", "shifts"].iter().any(|want| claim(seg, want)))
    };
    if parts.get(1) != Some(&"front") {
        return None;
    }
    match parts.get(5).copied() {
        Some(seg) if claim(seg, "holding") && tab_ok(6) && lit(7, "receipts") => {
            Some((vec![3], 6, 8))
        }
        Some(seg)
            if claim(seg, "branches") && lit(7, "departments") && tab_ok(9) && lit(10, "receipts") =>
        {
            Some((vec![3, 6, 8], 9, 11))
        }
        Some(seg) if claim(seg, "branches") && tab_ok(7) && lit(8, "receipts") => {
            Some((vec![3, 6], 7, 9))
        }
        Some(seg) if claim(seg, "departments") && tab_ok(7) && lit(8, "receipts") => {
            Some((vec![3, 6], 7, 9))
        }
        _ => None,
    }
}

fn entry_for_receipt(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let Some((scoped, tab, id)) = receipt_parts(&parts) else {
        return Entry::Unavailable;
    };
    if slug.is_empty() || parts.get(2) != Some(&slug) || parts.len() != id + 2 {
        return Entry::Unavailable;
    }
    for &index in &scoped {
        let segment = parts[index];
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
            return Entry::Unavailable;
        }
    }
    let receipt_id = parts[id];
    if receipt_id.trim() != receipt_id || !id_ok(receipt_id) || receipt_id.contains("..") {
        return Entry::Unavailable;
    }
    let section = parts[id + 1];
    let authorized = parts[4] == "pos"
        && matches!(parts[5], "holding" | "branches" | "departments")
        && (scoped.len() != 3 || parts[7] == "departments")
        && matches!(parts[tab], "sale" | "history" | "shifts")
        && parts[tab + 1] == "receipts"
        && !section.is_empty()
        && erpx_pos_product_ui::screens::front_desk_record_ok("pos_sale", section);
    if authorized {
        Entry::Link(Link::FrontDesk(
            "pos_sale".to_owned(),
            receipt_id.to_owned(),
            section.to_owned(),
        ))
    } else {
        Entry::Unavailable
    }
}

fn entry_for_kitchen(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let seg = |index: usize| parts.get(index).copied();
    let shaped = match parts.len() {
        6 => seg(5) == Some("kitchen"),
        7 => seg(5) == Some("holding") && seg(6) == Some("kitchen"),
        8 => {
            (seg(5) == Some("branches") || seg(5) == Some("departments"))
                && seg(7) == Some("kitchen")
        }
        10 => {
            seg(5) == Some("branches")
                && seg(7) == Some("departments")
                && seg(9) == Some("kitchen")
        }
        _ => false,
    };
    if !shaped || slug.is_empty() || seg(2) != Some(slug) {
        return Entry::Unavailable;
    }
    let mut scoped = vec![seg(3).unwrap_or_default()];
    if parts.len() == 8 {
        scoped.push(seg(6).unwrap_or_default());
    }
    if parts.len() == 10 {
        scoped.push(seg(6).unwrap_or_default());
        scoped.push(seg(8).unwrap_or_default());
    }
    if scoped
        .iter()
        .any(|segment| segment.trim() != *segment || !id_ok(segment) || segment.contains(".."))
    {
        return Entry::Unavailable;
    }
    if seg(4) == Some("pos") {
        Entry::Link(Link::Kitchen)
    } else {
        Entry::Unavailable
    }
}

fn entry_for_branch_department_shifts(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 10
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "shifts"
    {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[6], parts[8]] {
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
            return Entry::Unavailable;
        }
    }
    if parts[4] == "pos" {
        Entry::Link(Link::Shifts)
    } else {
        Entry::Unavailable
    }
}

fn entry_for_branch_department_sale(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 10
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "departments"
        || parts[9] != "sale"
    {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[6], parts[8]] {
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
            return Entry::Unavailable;
        }
    }
    if parts[4] == "pos" {
        Entry::Link(Link::Sales)
    } else {
        Entry::Unavailable
    }
}

fn entry_for_department_sale(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 8
        || parts[1] != "front"
        || parts[5] != "departments"
        || parts[7] != "sale"
    {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
            return Entry::Unavailable;
        }
    }
    if parts[4] == "pos" {
        Entry::Link(Link::Sales)
    } else {
        Entry::Unavailable
    }
}

fn entry_for_department_shifts(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 8
        || parts[1] != "front"
        || parts[5] != "departments"
        || parts[7] != "shifts"
    {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
            return Entry::Unavailable;
        }
    }
    if parts[4] == "pos" {
        Entry::Link(Link::Shifts)
    } else {
        Entry::Unavailable
    }
}

fn entry_for_branch_sale(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 8
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "sale"
    {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
            return Entry::Unavailable;
        }
    }
    if parts[4] == "pos" {
        Entry::Link(Link::Sales)
    } else {
        Entry::Unavailable
    }
}

fn entry_for_branch_shifts(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 8
        || parts[1] != "front"
        || parts[5] != "branches"
        || parts[7] != "shifts"
    {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    for segment in [parts[3], parts[6]] {
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
            return Entry::Unavailable;
        }
    }
    if parts[4] == "pos" {
        Entry::Link(Link::Shifts)
    } else {
        Entry::Unavailable
    }
}

fn entry_for_guest_accounts(path: &str, slug: &str) -> Entry {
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
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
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

fn entry_for_guest_records(path: &str, slug: &str, guest: usize) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == guest + 1 {
        return Entry::Nav;
    }
    if slug.is_empty() || parts.get(1) != Some(&"front") || parts.get(2) != Some(&slug) {
        return Entry::Unavailable;
    }
    let shaped = match guest {
        6 => parts.get(5) == Some(&"holding"),
        7 => parts.get(5) == Some(&"departments"),
        9 => parts.get(5) == Some(&"branches") && parts.get(7) == Some(&"departments"),
        _ => false,
    };
    if !shaped
        || parts.len() != guest + 5
        || parts[guest] != "guest-accounts"
        || parts[guest + 1] != "records"
    {
        return Entry::Unavailable;
    }
    let scoped: &[usize] = match guest {
        6 => &[3, 4],
        7 => &[3, 4, 6],
        _ => &[3, 4, 6, 8],
    };
    for &index in scoped.iter().chain(std::iter::once(&(guest + 2))) {
        let segment = parts[index];
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
            return Entry::Unavailable;
        }
    }
    let id = parts[guest + 3];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    let section = parts[guest + 4];
    if section.trim() != section || !id_ok(section) {
        return Entry::Unavailable;
    }
    let authorized = parts[4] == "pms"
        && section == "overview"
        && matches!(
            parts[guest + 2],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        );
    if authorized {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn entry_for_night_audit(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 10 {
        return Entry::Nav;
    }
    if parts.len() == 8 {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let dept = parts.len() == 12
        && parts[1] == "front"
        && parts[5] == "departments"
        && parts[7] == "night-audit"
        && parts[8] == "records";
    let branch = parts.len() == 14
        && parts[1] == "front"
        && parts[5] == "branches"
        && parts[7] == "departments"
        && parts[9] == "night-audit"
        && parts[10] == "records";
    if !dept && !branch {
        return Entry::Unavailable;
    }
    let (kind_idx, id_idx, sec_idx) = if dept { (9, 10, 11) } else { (11, 12, 13) };
    let scoped: &[usize] = if dept {
        &[3, 4, 6, 9]
    } else {
        &[3, 4, 6, 8, 11]
    };
    for &index in scoped {
        let segment = parts[index];
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
            return Entry::Unavailable;
        }
    }
    let id = parts[id_idx];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    let authorized = parts[4] == "pms"
        && parts[sec_idx] == "overview"
        && matches!(
            parts[kind_idx],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        );
    if authorized {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn entry_for_housekeeping(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.get(5) == Some(&"branches") && parts.get(7) == Some(&"housekeeping") {
        if parts.len() == 8 {
            return Entry::Nav;
        }
        if slug.is_empty() || parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts.len() != 12
            || parts[1] != "front"
            || parts[5] != "branches"
            || parts[7] != "housekeeping"
            || parts[8] != "records"
        {
            return Entry::Unavailable;
        }
        for segment in [parts[3], parts[4], parts[6], parts[9]] {
            if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
                return Entry::Unavailable;
            }
        }
        let id = parts[10];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        let authorized = parts[4] == "pms"
            && parts[11] == "overview"
            && matches!(
                parts[9],
                "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
            );
        return if authorized {
            Entry::Nav
        } else {
            Entry::Unavailable
        };
    }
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
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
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
        if segment.trim() != segment || !id_ok(segment) || segment.contains("..") {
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

fn entry_for_holding_cashier(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    if parts.len() == 7 {
        return if parts[4] == "pms" {
            Entry::Nav
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() != 11 || parts[7] != "records" {
        return Entry::Unavailable;
    }
    let id = parts[9];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    let legacy_authorized = parts[4] == "pms"
        && parts[10] == "overview"
        && matches!(
            parts[8],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        );
    if legacy_authorized {
        return Entry::Nav;
    }
    let owner_kind = if parts[8] == "pos_report" {
        "pos_day_report"
    } else {
        parts[8]
    };
    let pos_authorized = parts[4] == "pos"
        && !parts[10].is_empty()
        && erpx_pos_product_ui::screens::front_desk_record_ok(owner_kind, parts[10]);
    if pos_authorized {
        Entry::Link(Link::FrontDesk(
            owner_kind.to_owned(),
            id.to_owned(),
            parts[10].to_owned(),
        ))
    } else {
        Entry::Unavailable
    }
}

fn entry_for_holding_front_desk(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    if parts.len() == 7 {
        return if parts[4] == "pms" {
            Entry::Nav
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() != 11 || parts[6] != "front-desk" || parts[7] != "records" {
        return Entry::Unavailable;
    }
    let id = parts[9];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    let legacy_authorized = parts[4] == "pms"
        && parts[10] == "overview"
        && matches!(
            parts[8],
            "pms_record" | "pms_entry" | "pms_hotel_sources" | "pms_hotel_record"
        );
    if legacy_authorized {
        return Entry::Nav;
    }
    let owner_kind = if parts[8] == "pos_report" {
        "pos_day_report"
    } else {
        parts[8]
    };
    let pos_authorized = parts[4] == "pos"
        && !parts[10].is_empty()
        && erpx_pos_product_ui::screens::front_desk_record_ok(owner_kind, parts[10]);
    if pos_authorized {
        Entry::Link(Link::FrontDesk(
            owner_kind.to_owned(),
            id.to_owned(),
            parts[10].to_owned(),
        ))
    } else {
        Entry::Unavailable
    }
}

fn entry_for_cashier(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 6 {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    if parts[4] == "pms" {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn entry_for_holding_notifications(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 7 {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    if parts[4] == "pos" {
        Entry::Link(Link::Notifications)
    } else if parts[4] == "pms" {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn entry_for_history(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 6 || parts[1] != "front" || parts[5] != "history" {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    if parts[4] == "pos" {
        Entry::Link(Link::History)
    } else {
        Entry::Unavailable
    }
}

fn entry_for_front_list(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 6 || parts[1] != "front" {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    match (parts[4], parts[5]) {
        ("pos", "sale") => Entry::Link(Link::Sales),
        ("pos", "shifts") => Entry::Link(Link::Shifts),
        ("pos", "notifications") => Entry::Link(Link::Notifications),
        ("pms", "notifications") => Entry::Nav,
        (
            "pms",
            "front-desk" | "guest-accounts" | "housekeeping" | "night-audit" | "reservations"
            | "rooms" | "today",
        ) => Entry::Nav,
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_list(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 7 || parts[1] != "front" || parts[5] != "holding" {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    match (parts[4], parts[6]) {
        ("pos", "sale") => Entry::Link(Link::Sales),
        ("pos", "shifts") => Entry::Link(Link::Shifts),
        ("pos", "history") => Entry::Link(Link::History),
        (
            "pms",
            "front-desk" | "guest-accounts" | "housekeeping" | "night-audit" | "reservations"
            | "rooms" | "today",
        ) => Entry::Nav,
        _ => Entry::Unavailable,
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

fn entry_for_department(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 7 {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    let department = parts[6];
    if department.trim() != department || !id_ok(department) || department.contains("..") {
        return Entry::Unavailable;
    }
    if parts[4] == "pos" || parts[4] == "pms" {
        Entry::Nav
    } else {
        Entry::Unavailable
    }
}

fn entry_for_branch(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 7 || parts[5] != "branches" {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let company = parts[3];
    if company.trim() != company || !id_ok(company) || company.contains("..") {
        return Entry::Unavailable;
    }
    let branch = parts[6];
    if branch.trim() != branch || !id_ok(branch) || branch.contains("..") {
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
                Link::Kitchen => Screen::Kitchen,
                Link::History => Screen::History,
                Link::Ticket(_) => Screen::Ticket,
                Link::Sale(_) => Screen::SaleRecord,
                Link::Shift(_) => Screen::ShiftRecord,
                Link::Receipt(_) => Screen::Receipt,
                Link::DayReport(..) => Screen::DayReport,
                Link::ReportReceipts(..) => Screen::DayReport,
                Link::Reports => Screen::Reports,
                Link::Approvals => Screen::Approvals,
                Link::ApprovalsShifts => Screen::Shifts,
                Link::InitialStock(_) => Screen::InitialStockRecord,
                Link::FrontDesk(kind, ..) => front_screen(kind),
                Link::RoleChoice(_) => Screen::RoleChoice,
                Link::Launch(_) => Screen::RoleChoice,
                Link::Notifications => Screen::Notifications,
                Link::Sales => Screen::Sales,
                Link::Shifts => Screen::Shifts,
                Link::Settings => Screen::Settings,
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
fn NotificationsView(port: Port, slug: String) -> Element {
    let first = port.0.clone();
    let settings = use_resource(move || {
        let p = first.clone();
        async move { p.get_push_settings().await }
    });
    let got = settings.read().clone();
    let on_off = |on: bool| if on { "On" } else { "Off" }.to_owned();
    let mut lines: Vec<(String, String)> = Vec::new();
    let mut detail = String::new();
    match &got {
        Some(Ok(loaded)) => {
            lines.push((
                "Push available".to_owned(),
                on_off(loaded.available),
            ));
            lines.push(("Registered devices".to_owned(), loaded.device_count.to_string()));
            match &loaded.preferences {
                Some(preferences) => {
                    lines.push(("Alerts".to_owned(), on_off(preferences.enabled)));
                    lines.push(("Work".to_owned(), on_off(preferences.work_enabled)));
                    lines.push(("Mentions".to_owned(), on_off(preferences.mention_enabled)));
                    lines.push(("System".to_owned(), on_off(preferences.system_enabled)));
                    lines.push(("Calendar".to_owned(), on_off(preferences.calendar_enabled)));
                    lines.push(("Notices".to_owned(), on_off(preferences.notice_enabled)));
                    if let (Some(start), Some(end)) =
                        (preferences.quiet_start_minute, preferences.quiet_end_minute)
                    {
                        lines.push((
                            "Quiet hours".to_owned(),
                            format!("{start} to {end} minutes"),
                        ));
                    }
                }
                None => {
                    detail = "No notification preferences are set for this browser.".to_owned();
                }
            }
        }
        Some(Err(error)) => {
            detail = format!("Notification settings are unavailable in {slug}: {error}");
        }
        None => {
            detail = "Loading notification settings.".to_owned();
        }
    }
    rsx! {
        div { class: "pos-root",
            section { class: "pos-card", aria_label: "Notification settings",
                h2 { class: "pos-h2", "Notification settings" }
                p { class: "pos-muted", "Brief work alerts for this browser in {slug}. Open the ERPX Inbox to read details." }
                if !detail.is_empty() {
                    p { class: "pos-muted", "{detail}" }
                }
                for (label, value) in lines {
                    p { class: "pos-muted", "{label}: {value}" }
                }
            }
        }
    }
}

#[component]
fn DayReportView(port: Port, slug: String, id: String, section: String) -> Element {
    DayReportRecord(port.0, slug, id, section)
}

#[component]
fn ReportsView(port: Port, slug: String) -> Element {
    let first = port.0.clone();
    let settlements = use_resource(move || {
        let p = first.clone();
        async move { p.get_settlements().await }
    });
    let second = port.0.clone();
    let closes = use_resource(move || {
        let p = second.clone();
        async move { p.list_day_closes().await }
    });
    let got_settlements = settlements.read().clone();
    let got_closes = closes.read().clone();
    rsx! {
        div { class: "pos-root",
            section { class: "pos-card", aria_label: "Reports",
                h2 { class: "pos-h2", "Reports" }
                p { class: "pos-muted", "Provider settlements and day closes for {slug}." }
                h3 { class: "pos-h2", "Provider settlements" }
                match &got_settlements {
                    None => rsx! { p { class: "pos-muted", "Loading provider settlements." } },
                    Some(Err(error)) => rsx! {
                        p { class: "pos-muted", role: "alert", "Provider settlements are unavailable in {slug}: {error}" }
                    },
                    Some(Ok(page)) if page.settlements.is_empty() => rsx! {
                        p { class: "pos-muted", "No provider settlements in {slug}." }
                    },
                    Some(Ok(page)) => rsx! {
                        for row in page.settlements.clone() {
                            div { key: "settlement-{row.id}",
                                strong { "{row.kind} · {row.provider_id} · {row.state}" }
                                p { class: "pos-muted", "Amount {erpx_pos_product_ui::screens::money(row.amount_minor, &row.currency)} · Fees {erpx_pos_product_ui::screens::money(row.fee_minor, &row.currency)} · Version {row.version}" }
                                if let Some(journal_id) = &row.journal_id {
                                    p { class: "pos-muted", "Journal {journal_id}" }
                                }
                                if let Some(bank_transaction_id) = &row.bank_transaction_id {
                                    p { class: "pos-muted", "Bank transaction {bank_transaction_id}" }
                                }
                            }
                        }
                    },
                }
                h3 { class: "pos-h2", "Day closes" }
                match &got_closes {
                    None => rsx! { p { class: "pos-muted", "Loading day closes." } },
                    Some(Err(error)) => rsx! {
                        p { class: "pos-muted", role: "alert", "Day closes are unavailable in {slug}: {error}" }
                    },
                    Some(Ok(page)) if page.items.is_empty() => rsx! {
                        p { class: "pos-muted", "No day closes in {slug}." }
                    },
                    Some(Ok(page)) => rsx! {
                        for row in page.items.clone() {
                            div { key: "day-close-{row.id}",
                                strong { "{row.business_date} · {row.state} · {row.currency}" }
                                p { class: "pos-muted", "Branch {row.branch_id} · Prepared by {row.prepared_by} · Version {row.version}" }
                                if let Some(confirmed_by) = &row.confirmed_by {
                                    p { class: "pos-muted", "Confirmed by {confirmed_by}" }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[component]
fn ApprovalsView(port: Port, slug: String) -> Element {
    rsx! {
        RoomChargeReviewsView { port: port.clone(), slug: slug.clone() }
        HistoryView { port: port.clone(), slug: slug.clone() }
    }
}

#[component]
fn PosReportReceiptsView(
    slug: String,
    date: String,
    register: String,
    shift: String,
    currency: String,
) -> Element {
    rsx! {
        div { class: "pos-root",
            section { class: "pos-card", aria_label: "POS report receipts",
                h2 { class: "pos-h2", "POS report receipts" }
                p { class: "pos-muted", "{date} · register {register} · shift {shift} · {currency}" }
                p { class: "pos-muted", "Receipts for this business date are unavailable here. The typed owner route record-details/pos_report/:id (posReportReceipts) has no POS port support yet, so no day-close record was loaded for this link in {slug}." }
            }
        }
    }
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

fn role_stamp(context: &erpx_client::Context, user: Option<&str>) -> String {
    let revision = context.revision().to_string();
    let version = context.assignment_version().to_string();
    let mut stamp = String::new();
    for value in [
        context.company(),
        context.assignment(),
        revision.as_str(),
        version.as_str(),
        context.branch().unwrap_or_default(),
        context.department().unwrap_or_default(),
        user.unwrap_or_default(),
    ] {
        stamp.push_str(&value.len().to_string());
        stamp.push(':');
        stamp.push_str(value);
        stamp.push('|');
    }
    stamp
}

fn role_row_key(company: &str, option: &RoleOption) -> String {
    format!(
        "{company}\u{1f}{}\u{1f}{}\u{1f}{}",
        option.id, option.version, option.href
    )
}

#[component]
fn RoleChoiceView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let confirm_port = port.0.clone();
    let confirm_company = company.clone();
    let confirm_next = next.clone();
    let mut epoch = use_signal(|| 0u64);
    let mut pick = use_signal(|| None::<RoleOption>);
    let mut revision = use_signal(|| 0i64);
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let company_key = company.clone();
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            let held_pick = pick.read().clone();
            if held_pick.is_some() && !pick_still_valid(list, &company_key, held_pick.as_ref()) {
                pick.set(None);
            }
        }
    });
    let shown_options = match &got {
        Some(Ok(list)) => visible_options(list, &company),
        _ => Vec::new(),
    };
    let revoked = match &got {
        Some(Ok(list)) => roles_revoked(list, &company),
        _ => false,
    };
    let stamp = match &got {
        Some(Ok(list)) => list.revision,
        _ => 0,
    };
    let selected = pick.read().clone();
    let pick_valid = match &got {
        Some(Ok(list)) => pick_still_valid(list, &company, selected.as_ref()),
        _ => false,
    };
    rsx! {
        div { class: "pos-root",
            section { class: "pos-card", aria_label: "Choose a work role",
                h2 { class: "pos-h2", "Choose a work role" }
                p { class: "pos-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "pos-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "pos-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "pos-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "pos-muted", role: "alert", "{error}" }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "pos-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}",
                                strong { "{option.label}" }
                                button {
                                    class: "pos-btn pos-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
                                        revision.set(stamp);
                                        pick.set(Some(option.clone()));
                                        failure.set(String::new());
                                        done.set(None);
                                    },
                                    "Choose"
                                }
                            }
                        }
                    },
                }
                if let Some(option) = &selected {
                    strong { "{option.label}" }
                    if let Some(path) = done.read().clone() {
                        a { class: "pos-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "pos-btn",
                            type: "button",
                            onclick: move |_| {
                                let picked = match pick.read().clone() {
                                    Some(picked) => picked,
                                    None => return,
                                };
                                if !pick_valid {
                                    failure.set(CHANGED.to_owned());
                                    let next = *epoch.read();
                                    epoch.set(next.wrapping_add(1));
                                    pick.set(None);
                                    return;
                                }
                                failure.set(String::new());
                                match confirm_port.select(&picked.id, picked.version, *revision.read()) {
                                    Ok(_) => {
                                        let path = launch_path(&confirm_company, &confirm_next);
                                        go(&path);
                                        done.set(Some(path));
                                    }
                                    Err(RoleError::Conflict(_)) => {
                                        failure.set(CHANGED.to_owned());
                                        let next = *epoch.read();
                                        epoch.set(next.wrapping_add(1));
                                        pick.set(None);
                                    }
                                    Err(_) => failure.set(FAIL.to_owned()),
                                }
                            },
                            "Use this role"
                        }
                    }
                }
            }
        }
    }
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
        move || (scoped, None::<Arc<dyn PosPort>>, None::<Arc<dyn RolePort>>)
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
    let role_company = context.company().to_owned();
    let context_stamp = role_stamp(&context, actor_user.as_deref());
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() || current.2.is_none() {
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
        let role_http = HttpRolePort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            role_company.clone(),
            erpx_ui::live_transport(),
        );
        memo.set((
            Some(scope.clone()),
            Some(built),
            Some(Arc::new(role_http) as Arc<dyn RolePort>),
        ));
    }
    let port = memo.read().clone().1.expect("memoized pos port");
    let role_port: Arc<dyn RolePort> = memo.read().clone().2.expect("memoized role port");
    let entry = continued_entry(
        &stand.slug,
        entry_for(&stand.slug, raw_route(&stand.slug)),
        &role_company,
    );
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Kitchen) => Screen::Kitchen,
        Entry::Link(Link::History) => Screen::History,
        Entry::Link(Link::Ticket(_)) => Screen::Ticket,
        Entry::Link(Link::Sale(_)) => Screen::SaleRecord,
        Entry::Link(Link::Shift(_)) => Screen::ShiftRecord,
        Entry::Link(Link::Receipt(_)) => Screen::Receipt,
        Entry::Link(Link::DayReport(..)) => Screen::DayReport,
        Entry::Link(Link::ReportReceipts(..)) => Screen::DayReport,
        Entry::Link(Link::Reports) => Screen::Reports,
        Entry::Link(Link::Approvals) => Screen::Approvals,
        Entry::Link(Link::ApprovalsShifts) => Screen::Shifts,
        Entry::Link(Link::InitialStock(_)) => Screen::InitialStockRecord,
        Entry::Link(Link::FrontDesk(kind, ..)) => front_screen(kind),
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Link(Link::Launch(_)) => Screen::RoleChoice,
        Entry::Link(Link::Notifications) => Screen::Notifications,
        Entry::Link(Link::Sales) => Screen::Sales,
        Entry::Link(Link::Shifts) => Screen::Shifts,
        Entry::Link(Link::Settings) => Screen::Settings,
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
    let linked_receipts = match &entry {
        Entry::Link(Link::ReportReceipts(date, section, register, shift, currency)) => Some((
            date.clone(),
            section.clone(),
            register.clone(),
            shift.clone(),
            currency.clone(),
        )),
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
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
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
    let mut report_receipts = use_signal(|| linked_receipts.clone());
    let mut initial_text = use_signal(|| linked_initial_stock.clone().unwrap_or_default());
    let mut initial_id = use_signal(|| linked_initial_stock.clone());
    let mut front_link = use_signal(|| linked_front.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let mut seen_stamp = use_signal(|| context_stamp.clone());
    if seen_stamp.read().clone() != context_stamp {
        seen_stamp.set(context_stamp.clone());
        seen_entry.set(entry.clone());
        screen.set(linked_screen);
        ticket_text.set(linked_ticket.clone().unwrap_or_default());
        ticket_id.set(linked_ticket.clone());
        sale_text.set(linked_sale.clone().unwrap_or_default());
        sale_id.set(linked_sale.clone());
        shift_text.set(linked_shift.clone().unwrap_or_default());
        shift_id.set(linked_shift.clone());
        receipt_text.set(linked_receipt.clone().unwrap_or_default());
        receipt_id.set(linked_receipt.clone());
        day_report_text.set(
            linked_day_report
                .clone()
                .map(|(id, _)| id)
                .unwrap_or_default(),
        );
        day_report_id.set(linked_day_report.clone().map(|(id, _)| id));
        day_report_section.set(
            linked_day_report
                .clone()
                .map(|(_, section)| section)
                .unwrap_or_default(),
        );
        report_receipts.set(linked_receipts.clone());
        initial_text.set(linked_initial_stock.clone().unwrap_or_default());
        initial_id.set(linked_initial_stock.clone());
        front_link.set(linked_front.clone());
        if let Some((kind, id, _)) = &linked_front {
            match kind.as_str() {
                "pos_sale" => sale_text.set(id.clone()),
                "pos_shift" => shift_text.set(id.clone()),
                "pos_receipt" => receipt_text.set(id.clone()),
                "pos_initial_stock" => initial_text.set(id.clone()),
                _ => {}
            }
        }
    }
    let _seen_route = route_tick;
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                front_link.set(None);
                report_receipts.set(None);
                match link {
                    Some(Link::Reports) => {
                        day_report_text.set(String::new());
                        day_report_id.set(None);
                        day_report_section.set(String::new());
                    }
                    Some(Link::Kitchen) => {}
                    Some(Link::Approvals) => {}
                    Some(Link::ApprovalsShifts) => {}
                    Some(Link::Sales) => {}
                    Some(Link::Shifts) => {}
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
                        report_receipts.set(None);
                        day_report_text.set(id.clone());
                        day_report_id.set(Some(id));
                        day_report_section.set(section);
                    }
                    Some(Link::ReportReceipts(date, section, register, shift, currency)) => {
                        day_report_text.set(date.clone());
                        day_report_id.set(None);
                        day_report_section.set(section.clone());
                        report_receipts.set(Some((date, section, register, shift, currency)));
                    }
                    Some(Link::InitialStock(id)) => {
                        initial_text.set(id.clone());
                        initial_id.set(Some(id));
                    }
                    Some(Link::FrontDesk(kind, id, section)) => {
                        match kind.as_str() {
                            "pos_sale" => {
                                sale_text.set(id.clone());
                                sale_id.set(None);
                            }
                            "pos_shift" => {
                                shift_text.set(id.clone());
                                shift_id.set(None);
                            }
                            "pos_receipt" => {
                                receipt_text.set(id.clone());
                                receipt_id.set(None);
                            }
                            "pos_initial_stock" => {
                                initial_text.set(id.clone());
                                initial_id.set(None);
                            }
                            _ => {}
                        }
                        front_link.set(Some((kind, id, section)));
                    }
                    Some(Link::RoleChoice(_)) => {}
                    Some(Link::Launch(_)) => {}
                    Some(Link::Notifications) => {}
                    Some(Link::History) => {}
                    Some(Link::Settings) => {}
                    None => {}
                }
            }
        }
    });
    let seen_now = seen_entry.read().clone();
    let followed = if seen_now != entry {
        follow(&seen_now, &entry)
    } else {
        None
    };
    let active = match &followed {
        Some((target, _)) => *target,
        None => *screen.read(),
    };
    let mut open_ticket = ticket_id.read().clone();
    let open_sale = sale_id.read().clone();
    let open_shift = shift_id.read().clone();
    let mut open_day_report = day_report_id.read().clone();
    let mut open_day_report_section = day_report_section.read().clone();
    let open_initial = initial_id.read().clone();
    let open_receipt = receipt_id.read().clone();
    let mut open_front = front_link.read().clone();
    let mut open_sale = open_sale.or_else(|| front_id(&open_front, "pos_sale"));
    let mut open_shift = open_shift.or_else(|| front_id(&open_front, "pos_shift"));
    let mut open_receipt = open_receipt.or_else(|| front_id(&open_front, "pos_receipt"));
    let mut open_initial = open_initial.or_else(|| front_id(&open_front, "pos_initial_stock"));
    let mut open_receipts = report_receipts.read().clone();
    if let Some((_, link)) = &followed {
        open_front = None;
        open_receipts = None;
        match link {
            Some(Link::Ticket(id)) => open_ticket = Some(id.clone()),
            Some(Link::Sale(id)) => open_sale = Some(id.clone()),
            Some(Link::Shift(id)) => open_shift = Some(id.clone()),
            Some(Link::Receipt(id)) => open_receipt = Some(id.clone()),
            Some(Link::DayReport(id, section)) => {
                open_day_report = Some(id.clone());
                open_day_report_section = section.clone();
            }
            Some(Link::ReportReceipts(date, section, register, shift, currency)) => {
                open_day_report = None;
                open_day_report_section = section.clone();
                open_receipts = Some((
                    date.clone(),
                    section.clone(),
                    register.clone(),
                    shift.clone(),
                    currency.clone(),
                ));
            }
            Some(Link::InitialStock(id)) => open_initial = Some(id.clone()),
            Some(Link::FrontDesk(kind, id, section)) => {
                open_front = Some((kind.clone(), id.clone(), section.clone()));
                match kind.as_str() {
                    "pos_sale" => open_sale = Some(id.clone()),
                    "pos_shift" => open_shift = Some(id.clone()),
                    "pos_receipt" => open_receipt = Some(id.clone()),
                    "pos_initial_stock" => open_initial = Some(id.clone()),
                    _ => {}
                }
            }
            Some(Link::Reports) => {
                open_day_report = None;
                open_day_report_section = String::new();
            }
            Some(Link::Kitchen)
            | Some(Link::Approvals)
            | Some(Link::ApprovalsShifts)
            | Some(Link::History)
            | Some(Link::RoleChoice(_))
            | Some(Link::Launch(_))
            | Some(Link::Notifications)
            | Some(Link::Sales)
            | Some(Link::Shifts)
            | Some(Link::Settings)
            | None => {}
        }
    }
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
            div { key: "{slug}-pos-shifts-{context_stamp}",
                ShiftsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ShiftRecord => rsx! {
            { lookup("Shift record", "Open shift record", shift_text, shift_id) }
            if let Some(id) = &open_shift {
                div { key: "{slug}-pos-shift-record-{context_stamp}-{id}",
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
            if let Some((date, _section, register, shift, currency)) = &open_receipts {
                div { key: "{slug}-pos-report-receipts-{date}-{register}-{shift}-{currency}",
                    PosReportReceiptsView { slug: slug.clone(), date: date.clone(), register: register.clone(), shift: shift.clone(), currency: currency.clone() }
                }
            } else {
                { lookup("Day report", "Open day report", day_report_text, day_report_id) }
                if let Some(id) = &open_day_report {
                    div { key: "{slug}-pos-day-report-{id}-{open_day_report_section}",
                        DayReportView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_day_report_section.clone() }
                    }
                }
            }
        },
        Screen::Reports => rsx! {
            div { key: "{slug}-pos-reports",
                ReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Approvals => rsx! {
            div { key: "{slug}-pos-approvals",
                ApprovalsView { port: view.clone(), slug: slug.clone() }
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
        Screen::Notifications => rsx! {
            div { key: "{Screen::Notifications.key()}-{slug}",
                NotificationsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == role_company => rsx! {
                    div { key: "{Screen::RoleChoice.key()}-{context_stamp}-{role.company}-{role.next}-{role.changed}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        section { class: "pos-card", aria_label: "Point of sale work role link unavailable",
                            h2 { class: "pos-h2", "Work role link unavailable" }
                            p { class: "pos-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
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
        Entry, Gate, Link, Screen, arg_ok, business_date_ok, clean_id, continued_entry,
        currency_ok, entry_for, follow, gate, id_ok, port_scope, role_row_key, role_stamp, stamp,
        stamp_user,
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
        assert_eq!(all.len(), 21);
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
            entry_for("acme", Some("/pos/acme/sale/a..b".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/ticket/..".to_owned())),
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
        assert_eq!(
            entry_for(
                "acme",
                Some("/pos/acme/initial-physical-stock/i-2?tab=lines".to_owned())
            ),
            Entry::Link(Link::InitialStock("i-2".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/pos/acme/initial-physical-stock/i-2".to_owned())
            ),
            Entry::Unavailable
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
        let physical = entry_for(
            "acme",
            Some("/pos/acme/initial-physical-stock/i-2".to_owned()),
        );
        assert_eq!(
            follow(&nav, &physical),
            Some((
                Screen::InitialStockRecord,
                Some(Link::InitialStock("i-2".to_owned()))
            ))
        );
        assert_eq!(follow(&physical, &physical), None);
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
                Some(
                    "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/pos/records/pos_report/2026-01-01?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                String::new(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB&tab=lines"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/holdings/northstar/pos/records/pos_report/2026-01-02/overview?registerId=reg-9&shiftId=sh-9&currency=USD#lines"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-02".to_owned(),
                "overview".to_owned(),
                "reg-9".to_owned(),
                "sh-9".to_owned(),
                "USD".to_owned()
            ))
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
            Some(
                "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&nav, &overview),
            Some((
                Screen::DayReport,
                Some(Link::ReportReceipts(
                    "2026-01-01".to_owned(),
                    "overview".to_owned(),
                    "reg-1".to_owned(),
                    "sh-1".to_owned(),
                    "THB".to_owned()
                ))
            ))
        );
        let bare = entry_for(
            "acme",
            Some(
                "/holdings/acme/pos/records/pos_report/2026-01-01?registerId=reg-1&shiftId=sh-1&currency=THB"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&overview, &bare),
            Some((
                Screen::DayReport,
                Some(Link::ReportReceipts(
                    "2026-01-01".to_owned(),
                    String::new(),
                    "reg-1".to_owned(),
                    "sh-1".to_owned(),
                    "THB".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&overview, &overview), None);
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_report(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("pos_report_section_ok(section)"));
        assert!(production.contains("DayReportRecord(port.0, slug, id, section)"));
        assert!(!production.contains("DayReportRecord(port.0, slug, id, String::new())"));
        assert!(production.contains("fn receipts_query(id: String, section: String, raw: &str) -> Entry"));
        assert!(production.contains("Link::ReportReceipts("));
        assert!(production.contains("record-details/pos_report/:id"));
    }

    #[test]
    fn pos_reports_holdings_link_opens_reports_screen_and_fails_closed() {
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pos/reports".to_owned())),
            Entry::Link(Link::Reports)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/reports?tab=sale".to_owned())
            ),
            Entry::Link(Link::Reports)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/reports?record%53ection=over%76iew".to_owned())
            ),
            Entry::Link(Link::Reports)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/pos/reports?section=overview#recordSection=history"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Reports)
        );
        for route in [
            "/holdings/other/pos/reports",
            "/holdings//pos/reports",
            "/holdings/ac%6de/pos/reports",
            "/holdings/acme/%70os/reports",
            "/holdings/acme/pos/%72eports",
            "/holdings/acme/pos/Reports",
            "/holdings/acme/pos/reports/",
            "/holdings/acme/pos/reports/overview",
            "/holdings/acme/pos/reports/history",
            "/holdings/acme/pos/reports?recordSection=history",
            "/holdings/acme/pos/reports?recordSection=Overview",
            "/holdings/acme/pos/reports?recordSection=",
            "/holdings/acme/pos/reports?recordSection=%zz",
            "/holdings/acme/pos/reports?recordSection=overview&section=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//pos/reports".to_owned())),
            Entry::Unavailable
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let reports = entry_for("acme", Some("/holdings/acme/pos/reports".to_owned()));
        assert_eq!(
            follow(&nav, &reports),
            Some((Screen::Reports, Some(Link::Reports)))
        );
        assert_eq!(follow(&reports, &reports), None);
        let record = entry_for("acme", Some("/pos/acme/day-report/2026-01-01".to_owned()));
        assert_eq!(
            follow(&record, &reports),
            Some((Screen::Reports, Some(Link::Reports)))
        );
        assert_eq!(
            follow(&reports, &record),
            Some((
                Screen::DayReport,
                Some(Link::DayReport("2026-01-01".to_owned(), String::new()))
            ))
        );
        let rejected = entry_for(
            "acme",
            Some("/holdings/acme/pos/reports/history".to_owned()),
        );
        assert_eq!(follow(&reports, &rejected), None);
        assert_eq!(
            follow(&rejected, &reports),
            Some((Screen::Reports, Some(Link::Reports)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        let effect_at = production.find("use_effect(move || {").expect("effect");
        let body = &production[effect_at..];
        let arm = body.find("Some(Link::Reports) => {").expect("reports effect arm");
        let arm_end = body[arm..]
            .find("Some(Link::Kitchen)")
            .expect("next effect arm")
            + arm;
        assert!(body[arm..arm_end].contains("day_report_id.set(None);"));
        assert!(production.contains("Link::Reports => Screen::Reports"));
        assert!(production.contains("Entry::Link(Link::Reports) => Screen::Reports"));
        assert!(!production.contains("Link::Reports => Screen::DayReport"));
        assert!(!production.contains("Entry::Link(Link::Reports) => Screen::DayReport"));
        assert!(production.contains("fn ReportsView(port: Port, slug: String) -> Element"));
        assert!(production.contains("p.get_settlements().await"));
        assert!(production.contains("p.list_day_closes().await"));
        assert!(production.contains("ReportsView { port: view.clone(), slug: slug.clone() }"));
        assert_eq!(
            erpx_pos_product_ui::screens::money(10_700, "THB"),
            "107.00 THB"
        );
        assert_eq!(erpx_pos_product_ui::screens::money(250, "THB"), "2.50 THB");
        assert!(production.contains("screens::money(row.amount_minor, &row.currency)"));
        assert!(production.contains("screens::money(row.fee_minor, &row.currency)"));
        assert!(!production.contains("Amount {row.amount_minor}"));
        assert!(!production.contains("Fees {row.fee_minor}"));
    }

    #[test]
    fn pos_sales_holdings_link_opens_sales_screen_and_fails_closed() {
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pos/sales".to_owned())),
            Entry::Link(Link::Sales)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/sales?record%53ection=over%76iew".to_owned())
            ),
            Entry::Link(Link::Sales)
        );
        for route in [
            "/holdings/other/pos/sales",
            "/holdings//pos/sales",
            "/holdings/ac%6de/pos/sales",
            "/holdings/acme/%70os/sales",
            "/holdings/acme/pos/%73ales",
            "/holdings/acme/pos/Sales",
            "/holdings/acme/pos/sales/",
            "/holdings/acme/pos/sales/overview",
            "/holdings/acme/pos/sales?recordSection=history",
            "/holdings/acme/pos/sales?recordSection=Overview",
            "/holdings/acme/pos/sales?recordSection=",
            "/holdings/acme/pos/sales?recordSection=%zz",
            "/holdings/acme/pos/sales?recordSection=overview&section=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//pos/sales".to_owned())),
            Entry::Unavailable
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let sales = entry_for("acme", Some("/holdings/acme/pos/sales".to_owned()));
        assert_eq!(
            follow(&nav, &sales),
            Some((Screen::Sales, Some(Link::Sales)))
        );
        assert_eq!(follow(&sales, &sales), None);
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("Entry::Link(Link::Sales) => Screen::Sales"));
        assert!(production.contains("SalesView { port: view.clone(), slug: slug.clone() }"));
        assert!(production.contains("fn SalesView(port: Port, slug: String) -> Element"));
    }

    #[test]
    fn pos_approvals_holdings_link_opens_approvals_screen_and_fails_closed() {
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pos/approvals".to_owned())),
            Entry::Link(Link::Approvals)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/approvals?tab=history&queue=approval".to_owned())
            ),
            Entry::Link(Link::Approvals)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/approvals?record%53ection=over%76iew".to_owned())
            ),
            Entry::Link(Link::Approvals)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/approvals?section=overview#recordSection=history".to_owned())
            ),
            Entry::Link(Link::Approvals)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/approvals/shifts".to_owned())
            ),
            Entry::Link(Link::ApprovalsShifts)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/approvals/shifts?tab=shifts&queue=approval".to_owned())
            ),
            Entry::Link(Link::ApprovalsShifts)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pos/approvals/shifts?record%53ection=over%76iew".to_owned())
            ),
            Entry::Link(Link::ApprovalsShifts)
        );
        for route in [
            "/holdings/other/pos/approvals/shifts",
            "/holdings//pos/approvals/shifts",
            "/holdings/ac%6de/pos/approvals/shifts",
            "/holdings/acme/%70os/approvals/shifts",
            "/holdings/acme/pos/%61pprovals/shifts",
            "/holdings/acme/pos/approvals/%73hifts",
            "/holdings/acme/pos/approvals/Shifts",
            "/holdings/acme/pos/approvals/shifts/",
            "/holdings/acme/pos/approvals/shift",
            "/holdings/acme/pos/approvals/shifts/extra",
            "/holdings/acme/pos/approvals/shifts?recordSection=history",
            "/holdings/acme/pos/approvals/shifts?recordSection=Overview",
            "/holdings/acme/pos/approvals/shifts?recordSection=",
            "/holdings/acme/pos/approvals/shifts?recordSection=%zz",
            "/holdings/acme/pos/approvals/shifts?recordSection=overview&section=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//pos/approvals/shifts".to_owned())),
            Entry::Unavailable
        );
        let shifts_approvals = entry_for(
            "acme",
            Some("/holdings/acme/pos/approvals/shifts?tab=shifts&queue=approval".to_owned()),
        );
        assert_eq!(
            follow(
                &entry_for("acme", Some("/pos/acme".to_owned())),
                &shifts_approvals
            ),
            Some((Screen::Shifts, Some(Link::ApprovalsShifts)))
        );
        assert_eq!(follow(&shifts_approvals, &shifts_approvals), None);
        let plain_approvals =
            entry_for("acme", Some("/holdings/acme/pos/approvals".to_owned()));
        assert_eq!(
            follow(&plain_approvals, &shifts_approvals),
            Some((Screen::Shifts, Some(Link::ApprovalsShifts)))
        );
        assert_eq!(
            follow(&shifts_approvals, &plain_approvals),
            Some((Screen::Approvals, Some(Link::Approvals)))
        );
        for route in [
            "/holdings/other/pos/approvals",
            "/holdings//pos/approvals",
            "/holdings/ac%6de/pos/approvals",
            "/holdings/acme/%70os/approvals",
            "/holdings/acme/pos/%61pprovals",
            "/holdings/acme/pos/Approvals",
            "/holdings/acme/pos/approvals/",
            "/holdings/acme/pos/approvals/history",
            "/holdings/acme/pos/approvals?recordSection=history",
            "/holdings/acme/pos/approvals?recordSection=Overview",
            "/holdings/acme/pos/approvals?recordSection=",
            "/holdings/acme/pos/approvals?recordSection=%zz",
            "/holdings/acme/pos/approvals?recordSection=overview&section=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//pos/approvals".to_owned())),
            Entry::Unavailable
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let approvals = entry_for("acme", Some("/holdings/acme/pos/approvals".to_owned()));
        assert_eq!(
            follow(&nav, &approvals),
            Some((Screen::Approvals, Some(Link::Approvals)))
        );
        assert_eq!(follow(&approvals, &approvals), None);
        let record = entry_for("acme", Some("/pos/acme/day-report/2026-01-01".to_owned()));
        assert_eq!(
            follow(&record, &approvals),
            Some((Screen::Approvals, Some(Link::Approvals)))
        );
        assert_eq!(
            follow(&approvals, &record),
            Some((
                Screen::DayReport,
                Some(Link::DayReport("2026-01-01".to_owned(), String::new()))
            ))
        );
        let rejected = entry_for(
            "acme",
            Some("/holdings/acme/pos/approvals/history".to_owned()),
        );
        assert_eq!(follow(&approvals, &rejected), None);
        assert_eq!(
            follow(&rejected, &approvals),
            Some((Screen::Approvals, Some(Link::Approvals)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("Link::Approvals => Screen::Approvals"));
        assert!(production.contains("Entry::Link(Link::Approvals) => Screen::Approvals"));
        assert!(!production.contains("Link::Approvals => Screen::History"));
        assert!(!production.contains("Entry::Link(Link::Approvals) => Screen::History"));
        assert!(production.contains("Link::ApprovalsShifts => Screen::Shifts"));
        assert!(production.contains("Entry::Link(Link::ApprovalsShifts) => Screen::Shifts"));
        assert!(!production.contains("Link::ApprovalsShifts => Screen::Approvals"));
        assert!(!production.contains("Entry::Link(Link::ApprovalsShifts) => Screen::Approvals"));
        assert!(production.contains("fn ApprovalsView(port: Port, slug: String) -> Element"));
        assert!(production.contains("RoomChargeReviewsView { port: port.clone(), slug: slug.clone() }"));
        assert!(production.contains("ApprovalsView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn holdings_receipt_link_opens_sale_overview_and_fails_closed() {
        let linked = Entry::Link(Link::FrontDesk(
            "pos_sale".to_owned(),
            "r-1".to_owned(),
            "overview".to_owned(),
        ));
        for route in [
            "/holdings/acme/pos/receipts/r-1",
            "/holdings/acme/pos/receipts/r-1?tab=history&detailKind=pos_sale&detailId=r-1",
            "/holdings/acme/pos/receipts/r-1?recordSection=overview",
            "/holdings/acme/pos/receipts/r-1?record%53ection=over%76iew",
            "/holdings/acme/pos/receipts/r-1?tab=history#lines",
            "/holdings/acme/pos/receipts/r-1/overview",
            "/holdings/acme/pos/receipts/r-1/overview?tab=history&detailKind=pos_sale&detailId=r-1",
            "/holdings/acme/pos/receipts/r-1/overview?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), linked, "{route}");
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/pos/receipts/r-9".to_owned())
            ),
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-9".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/pos/receipts".to_owned())),
            Entry::Link(Link::History)
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&linked, &linked), None);
        assert_eq!(follow(&linked, &nav), Some((Screen::Home, None)));
        for route in [
            "/holdings/other/pos/receipts/r-1",
            "/holdings//pos/receipts/r-1",
            "/holdings/ac%6de/pos/receipts/r-1",
            "/holdings/acme/%70os/receipts/r-1",
            "/holdings/acme/pos/%72eceipts/r-1",
            "/holdings/acme/pos/Receipts/r-1",
            "/holdings/acme/pos/receipts/r-1/",
            "/holdings/acme/pos/receipts/",
            "/holdings/acme/pos/receipts/r-1/details",
            "/holdings/acme/pos/receipts/r-1/Overview",
            "/holdings/acme/pos/receipts/r-1/over%76iew",
            "/holdings/acme/pos/receipts/r-1/overview/extra",
            "/holdings/acme/pos/receipts/r%2F1",
            "/holdings/acme/pos/receipts/%2e%2e",
            "/holdings/acme/pos/receipts/a..b",
            "/holdings/acme/pos/receipts/has space",
            "/holdings/acme/pos/receipts/r-1?recordSection=history",
            "/holdings/acme/pos/receipts/r-1?recordSection=Overview",
            "/holdings/acme/pos/receipts/r-1?recordSection=",
            "/holdings/acme/pos/receipts/r-1?recordSection=%zz",
            "/holdings/acme/pos/receipts/r-1?recordSection=overview&section=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//pos/receipts/r-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pos/receipts/{}",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        let rejected =
            entry_for("acme", Some("/holdings/acme/pos/receipts/r-1/details".to_owned()));
        assert_eq!(follow(&linked, &rejected), None);
        assert_eq!(
            follow(&rejected, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("seg_alias(parts[base + 1], \"receipts\")"));
        assert!(production.contains("fn holdings_report_query(entry: Entry, raw: &str) -> Entry"));
    }

    #[test]
    fn holdings_initial_stock_record_link_opens_record_and_fails_closed() {
        let linked = Entry::Link(Link::InitialStock("i-1".to_owned()));
        for route in [
            "/holdings/acme/pos/settings/initial-stock/i-1",
            "/holdings/acme/pos/settings/initial-stock/i-1?recordSection=overview",
            "/holdings/acme/pos/settings/initial-stock/i-1?record%53ection=over%76iew",
            "/holdings/acme/pos/settings/initial-stock/i-1?tab=settings#lines",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), linked, "{route}");
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/pos/settings/initial-stock/i-9".to_owned())
            ),
            Entry::Link(Link::InitialStock("i-9".to_owned()))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::InitialStockRecord,
                Some(Link::InitialStock("i-1".to_owned()))
            ))
        );
        assert_eq!(follow(&linked, &linked), None);
        assert_eq!(follow(&linked, &nav), Some((Screen::Home, None)));
        for route in [
            "/holdings/other/pos/settings/initial-stock/i-1",
            "/holdings//pos/settings/initial-stock/i-1",
            "/holdings/ac%6de/pos/settings/initial-stock/i-1",
            "/holdings/acme/%70os/settings/initial-stock/i-1",
            "/holdings/acme/pos/%73ettings/initial-stock/i-1",
            "/holdings/acme/pos/Settings/initial-stock/i-1",
            "/holdings/acme/pos/settings/%69nitial-stock/i-1",
            "/holdings/acme/pos/settings/Initial-Stock/i-1",
            "/holdings/acme/pos/settings/initial-stock",
            "/holdings/acme/pos/settings/initial-stock/",
            "/holdings/acme/pos/settings/initial-stock/i-1/",
            "/holdings/acme/pos/settings/initial-stock/i-1/overview",
            "/holdings/acme/pos/settings/initial-stock/i%2F1",
            "/holdings/acme/pos/settings/initial-stock/%2e%2e",
            "/holdings/acme/pos/settings/initial-stock/a..b",
            "/holdings/acme/pos/settings/initial-stock/has space",
            "/holdings/acme/pos/settings/initial-stock/i-1?recordSection=history",
            "/holdings/acme/pos/settings/initial-stock/i-1?recordSection=Overview",
            "/holdings/acme/pos/settings/initial-stock/i-1?recordSection=",
            "/holdings/acme/pos/settings/initial-stock/i-1?recordSection=%zz",
            "/holdings/acme/pos/settings/initial-stock/i-1?recordSection=overview&section=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//pos/settings/initial-stock/i-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/pos/settings/initial-stock/{}",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/holdings/acme/pos/settings/initial-stock".to_owned()),
        );
        assert_eq!(follow(&linked, &rejected), None);
        assert_eq!(
            follow(&rejected, &linked),
            Some((
                Screen::InitialStockRecord,
                Some(Link::InitialStock("i-1".to_owned()))
            ))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("seg_alias(parts[base + 2], \"initial-stock\")"));
        assert!(production.contains("Entry::Link(Link::InitialStock(_)) => Screen::InitialStockRecord"));
        assert!(production.contains("fn InitialStockRecordView(port: Port, slug: String, id: String) -> Element"));
    }

    #[test]
    fn pos_receipts_and_settings_holdings_links_open_screens_and_fail_closed() {
        for (route, linked) in [
            ("/holdings/acme/pos/receipts", Entry::Link(Link::History)),
            (
                "/holdings/acme/pos/receipts?tab=history",
                Entry::Link(Link::History),
            ),
            (
                "/holdings/acme/pos/receipts?record%53ection=over%76iew",
                Entry::Link(Link::History),
            ),
            (
                "/holdings/acme/pos/receipts?section=overview#recordSection=history",
                Entry::Link(Link::History),
            ),
            ("/holdings/acme/pos/settings", Entry::Link(Link::Settings)),
            (
                "/holdings/acme/pos/settings?tab=settings",
                Entry::Link(Link::Settings),
            ),
            (
                "/holdings/acme/pos/settings?record%53ection=over%76iew",
                Entry::Link(Link::Settings),
            ),
            (
                "/holdings/acme/pos/settings?section=overview#recordSection=history",
                Entry::Link(Link::Settings),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), linked, "{route}");
        }
        assert_eq!(
            entry_for("northstar", Some("/holdings/northstar/pos/receipts".to_owned())),
            Entry::Link(Link::History)
        );
        assert_eq!(
            entry_for("northstar", Some("/holdings/northstar/pos/settings".to_owned())),
            Entry::Link(Link::Settings)
        );
        for route in [
            "/holdings/other/pos/receipts",
            "/holdings//pos/receipts",
            "/holdings/ac%6de/pos/receipts",
            "/holdings/acme/%70os/receipts",
            "/holdings/acme/pos/%72eceipts",
            "/holdings/acme/pos/Receipts",
            "/holdings/acme/pos/receipts?recordSection=history",
            "/holdings/acme/pos/receipts?recordSection=Overview",
            "/holdings/acme/pos/receipts?recordSection=",
            "/holdings/acme/pos/receipts?recordSection=%zz",
            "/holdings/acme/pos/receipts?recordSection=overview&section=overview",
            "/holdings/other/pos/settings",
            "/holdings//pos/settings",
            "/holdings/ac%6de/pos/settings",
            "/holdings/acme/%70os/settings",
            "/holdings/acme/pos/%73ettings",
            "/holdings/acme/pos/Settings",
            "/holdings/acme/pos/settings/",
            "/holdings/acme/pos/settings/overview",
            "/holdings/acme/pos/settings?recordSection=history",
            "/holdings/acme/pos/settings?recordSection=Overview",
            "/holdings/acme/pos/settings?recordSection=",
            "/holdings/acme/pos/settings?recordSection=%zz",
            "/holdings/acme/pos/settings?recordSection=overview&section=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//pos/receipts".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//pos/settings".to_owned())),
            Entry::Unavailable
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let receipts = entry_for("acme", Some("/holdings/acme/pos/receipts".to_owned()));
        assert_eq!(
            follow(&nav, &receipts),
            Some((Screen::History, Some(Link::History)))
        );
        assert_eq!(follow(&receipts, &receipts), None);
        let settings = entry_for("acme", Some("/holdings/acme/pos/settings".to_owned()));
        assert_eq!(
            follow(&nav, &settings),
            Some((Screen::Settings, Some(Link::Settings)))
        );
        assert_eq!(follow(&settings, &settings), None);
        assert_eq!(
            follow(&receipts, &settings),
            Some((Screen::Settings, Some(Link::Settings)))
        );
        let rejected =
            entry_for("acme", Some("/holdings/acme/pos/settings/overview".to_owned()));
        assert_eq!(follow(&settings, &rejected), None);
        assert_eq!(
            follow(&rejected, &settings),
            Some((Screen::Settings, Some(Link::Settings)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("seg_alias(parts[base + 1], \"settings\")"));
        assert!(production.contains("fn holdings_report_query(entry: Entry, raw: &str) -> Entry"));
        assert!(production.contains("Link::Settings => Screen::Settings"));
        assert!(production.contains("Entry::Link(Link::Settings) => Screen::Settings"));
        assert!(production.contains("fn SettingsView(port: Port, slug: String) -> Element"));
        assert!(production.contains("SettingsView { port: view.clone(), slug: slug.clone() }"));
        assert!(production.contains("fn HistoryView(port: Port, slug: String) -> Element"));
        assert!(production.contains("HistoryView { port: view.clone(), slug: slug.clone() }"));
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
            "/holdings/acme/%70os/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/%72ecords/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/records/pos%5Freport/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
            "/holdings/acme/POS/records/Pos_Report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
            "/holdings/acme/%40record/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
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
            Some(
                "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                    .to_owned(),
            ),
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
                Some(Link::ReportReceipts(
                    "2026-01-01".to_owned(),
                    "overview".to_owned(),
                    "reg-1".to_owned(),
                    "sh-1".to_owned(),
                    "THB".to_owned()
                ))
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
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/pms/records/pos_report/r-1/overview".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/%70os/records/other_kind/r-1/overview".to_owned())
            ),
            Entry::Nav
        );
        let denied = entry_for(
            "",
            Some("/holdings//pos/records/pos_report/r-1/overview".to_owned()),
        );
        assert_eq!(follow(&overview, &denied), None);
        assert_eq!(
            follow(&denied, &overview),
            Some((
                Screen::DayReport,
                Some(Link::ReportReceipts(
                    "2026-01-01".to_owned(),
                    "overview".to_owned(),
                    "reg-1".to_owned(),
                    "sh-1".to_owned(),
                    "THB".to_owned()
                ))
            ))
        );
    }

    #[test]
    fn pos_report_record_pane_section_opens_only_for_the_scoped_holding() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned(),
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/pos/records/pos_report/2026-01-01?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned(),
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                String::new(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB&tab=lines#top"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB&recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let pane = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&nav, &pane),
            Some((
                Screen::DayReport,
                Some(Link::ReportReceipts(
                    "2026-01-01".to_owned(),
                    "overview".to_owned(),
                    "reg-1".to_owned(),
                    "sh-1".to_owned(),
                    "THB".to_owned()
                ))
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
            "/holdings/acme/@record/%70os/records/pos_report/r-1/overview",
            "/holdings/acme/@record/pos/records/pos%5Freport/r-1/overview",
            "/holdings/acme/@RECORD/pos/records/pos_report/r-1/overview",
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
                Some(Link::ReportReceipts(
                    "2026-01-01".to_owned(),
                    "overview".to_owned(),
                    "reg-1".to_owned(),
                    "sh-1".to_owned(),
                    "THB".to_owned()
                ))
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
        assert!(mount.contains("PosReportReceiptsView { slug: slug.clone(), date: date.clone(), register: register.clone(), shift: shift.clone(), currency: currency.clone() }"));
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
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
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
    fn department_only_front_desk_pos_records_open_and_foreign_scope_fails_closed() {
        for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            let route = format!(
                "/front/acme/co-acme/pms/departments/operations/front-desk/records/{kind}/r-1/overview"
            );
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{kind}");
        }
        for kind in ["pos_sale", "pos_shift", "pos_receipt", "pos_initial_stock"] {
            let route = format!(
                "/front/acme/co-acme/pos/departments/operations/front-desk/records/{kind}/r-1/overview"
            );
            assert_eq!(
                entry_for("acme", Some(route)),
                Entry::Link(Link::FrontDesk(
                    kind.to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                )),
                "{kind}"
            );
        }
        let linked = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/overview"
                    .to_owned(),
            ),
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/overview?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/departments/operations/front-desk".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/operations/front-desk".to_owned())
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pms_record/r-1/overview",
            "/front/acme/co-acme/erp/departments/operations/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_bogus/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/details",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/Overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/over%76iew",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/overview?recordSection=overview&recordSection=overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_report/r-1/overview",
            "/front/other/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/overview",
            "/front//co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/overview",
            "/front/acme//pos/departments/operations/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/a..b/pos/departments/operations/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/%70os/departments/operations/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/depart%6dents/operations/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/departments//front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/departments/a..b/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/%66ront-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/%72ecords/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r%2F1/overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/a..b/overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/has space/overview",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/",
            "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/overview/extra",
            "/front/acme/co-acme/pms/departments/operations/front-desk/records/pms_record/r-1/details",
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
                    "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(
                    "/front//co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let denied = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/departments/operations/front-desk/records/pos_sale/r-1/details"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&nav, &denied), None);
        assert_eq!(follow(&denied, &nav), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("front_desk_record_ok(owner_kind, parts[11])"));
    }

    #[test]
    fn department_rooms_pos_records_fail_closed() {
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/rooms/records/pms_entry/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        let denied = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(denied, Entry::Unavailable);
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(follow(&nav, &denied), None);
        assert_eq!(follow(&denied, &nav), Some((Screen::Home, None)));
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/rooms"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pms/branches/main/departments/operations/rooms/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/rooms/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/rooms/records/pms_bogus/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/rooms/records/pms_record/r-1/details",
            "/front/other/co-acme/pms/branches/main/departments/operations/rooms/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_bogus/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/details",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/Overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/over%76iew",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_report/r-1/overview",
            "/front/other/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/overview",
            "/front//co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r%2F1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/a..b/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/overview/extra",
            "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/",
            "/front/acme/co-acme/pos/branches//departments/operations/rooms/records/pos_sale/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        let denied = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/rooms/records/pos_sale/r-1/details"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&nav, &denied), None);
        assert_eq!(follow(&denied, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn department_cashier_pos_records_open_and_foreign_scope_fails_closed() {
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/cashier/records/pms_entry/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        let linked = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(
            linked,
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/cashier"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pms/branches/main/departments/operations/cashier/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/cashier/records/pms_record/r-1/details",
            "/front/acme/co-acme/erp/branches/main/departments/operations/cashier/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_bogus/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/details",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/Overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/over%76iew",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_report/r-1/overview",
            "/front/other/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/overview",
            "/front//co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r%2F1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/a..b/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/overview/extra",
            "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/",
            "/front/acme/co-acme/pos/branches//departments/operations/cashier/records/pos_sale/r-1/overview",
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
                    "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        let denied = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/cashier/records/pos_sale/r-1/details"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&nav, &denied), None);
        assert_eq!(follow(&denied, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn department_pos_home_opens_pos_home_and_foreign_scope_fails_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for route in [
            "/front/acme/co-acme/pos/departments/operations",
            "/front/acme/co-acme/pos/departments/operations?tab=sale#top",
            "/front/acme/co-acme/pms/departments/operations",
            "/front/acme/co-acme/pos/departments/operations/",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Nav,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/front/northstar/co-acme/pos/departments/operations".to_owned())
            ),
            Entry::Nav
        );
        let home = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/departments/operations".to_owned()),
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let denied = entry_for(
            "acme",
            Some("/front/other/co-acme/pos/departments/operations".to_owned()),
        );
        assert_eq!(denied, Entry::Unavailable);
        assert_eq!(follow(&nav, &denied), None);
        assert_eq!(follow(&denied, &home), Some((Screen::Home, None)));
        for route in [
            "/front/other/co-acme/pos/departments/operations",
            "/front//co-acme/pos/departments/operations",
            "/front/acme//pos/departments/operations",
            "/front/acme/co acme/pos/departments/operations",
            "/front/acme/co%2Facme/pos/departments/operations",
            "/front/acme/a..b/pos/departments/operations",
            "/front/acme/co-acme/erp/departments/operations",
            "/front/acme/co-acme/POS/departments/operations",
            "/front/acme/co-acme/%70os/departments/operations",
            "/front/acme/co-acme/pos/departments/",
            "/front/other/co-acme/pos/departments/operations/",
            "/front/other/co-acme/pos/departments/kitchen",
            "/front/other/co-acme/pos/departments/kitchen/",
            "/front/acme/co-acme/pos/departments/kitchen",
            "/front/acme/co-acme/pos/departments/kitchen/",
            "/front/acme/co-acme/pos/departments/KITCHEN/",
            "/front/acme/co-acme/pms/departments/kitchen",
            "/front/acme/co-acme/pms/departments/kitchen/",
            "/front/acme/co-acme/erp/departments/kitchen",
            "/front/acme/co-acme/erp/departments/kitchen/",
            "/front/acme/co-acme/erp/departments/operations/",
            "/front/acme/co-acme/pos/departments/has space",
            "/front/acme/co-acme/pos/departments/a..b",
            "/front/acme/co-acme/pos/departments/op%2Ferations",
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
                    "/front/acme/{}/pos/departments/operations",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pos/departments/{}",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pos/departments/operations".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_department(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(5) == Some(&\"departments\") && parts.len() == 7"));
        assert!(production.contains("Entry::Nav => Some((Screen::Home, None))"));
    }

    #[test]
    fn branch_pos_home_opens_pos_home_and_foreign_scope_fails_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for route in [
            "/front/acme/co-acme/pos/branches/main",
            "/front/acme/co-acme/pos/branches/main?tab=sale#top",
            "/front/acme/co-acme/pms/branches/main",
            "/front/acme/co-acme/pos/branches/main/",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Nav,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/front/northstar/co-acme/pos/branches/main".to_owned())
            ),
            Entry::Nav
        );
        let home = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/branches/main".to_owned()),
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let denied = entry_for(
            "acme",
            Some("/front/other/co-acme/pos/branches/main".to_owned()),
        );
        assert_eq!(denied, Entry::Unavailable);
        assert_eq!(follow(&nav, &denied), None);
        assert_eq!(follow(&denied, &home), Some((Screen::Home, None)));
        for route in [
            "/front/other/co-acme/pos/branches/main",
            "/front//co-acme/pos/branches/main",
            "/front/acme//pos/branches/main",
            "/front/acme/co acme/pos/branches/main",
            "/front/acme/co%2Facme/pos/branches/main",
            "/front/acme/a..b/pos/branches/main",
            "/front/acme/co-acme/erp/branches/main",
            "/front/acme/co-acme/POS/branches/main",
            "/front/acme/co-acme/%70os/branches/main",
            "/front/acme/co-acme/pos/branches/",
            "/front/other/co-acme/pos/branches/main/",
            "/front/other/co-acme/pos/branches/kitchen",
            "/front/other/co-acme/pos/branches/kitchen/",
            "/front/acme/co-acme/pos/branches/kitchen",
            "/front/acme/co-acme/pos/branches/kitchen/",
            "/front/acme/co-acme/pos/branches/KITCHEN/",
            "/front/acme/co-acme/pms/branches/kitchen",
            "/front/acme/co-acme/pms/branches/kitchen/",
            "/front/acme/co-acme/erp/branches/kitchen",
            "/front/acme/co-acme/erp/branches/kitchen/",
            "/front/acme/co-acme/erp/branches/main/",
            "/front/acme/co-acme/pos/branches/has space",
            "/front/acme/co-acme/pos/branches/a..b",
            "/front/acme/co-acme/pos/branches/%2e%2e",
            "/front/acme/co-acme/pos/branches/ma%69n",
            "/front/acme/co-acme/pos/branches/ma%2Fin",
            "/front/acme/co-acme/pos/Branches/main",
            "/front/acme/co-acme/pos/%62ranches/main",
            "/front/acme/co-acme/pos/Branches/main/",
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
                    "/front/acme/{}/pos/branches/main",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/co-acme/pos/branches/{}",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pos/branches/main".to_owned())
            ),
            Entry::Unavailable
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_branch(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("Entry::Nav => Some((Screen::Home, None))"));
    }

    #[test]
    fn front_desk_pos_report_link_opens_day_report_overview() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB&recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB&tab=lines#top"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/front/northstar/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/2026-01-02/overview?registerId=reg-9&shiftId=sh-9&currency=USD"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-02".to_owned(),
                "overview".to_owned(),
                "reg-9".to_owned(),
                "sh-9".to_owned(),
                "USD".to_owned()
            ))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let linked = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                    .to_owned()
            ),
        );
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::DayReport,
                Some(Link::ReportReceipts(
                    "2026-01-01".to_owned(),
                    "overview".to_owned(),
                    "reg-1".to_owned(),
                    "sh-1".to_owned(),
                    "THB".to_owned()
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
                Some(Link::ReportReceipts(
                    "2026-01-01".to_owned(),
                    "overview".to_owned(),
                    "reg-1".to_owned(),
                    "sh-1".to_owned(),
                    "THB".to_owned()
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
        assert!(!production.contains("front_matches(&open_front, \"pos_day_report\", id)"));
        assert!(production.contains("kind == \"pos_day_report\""));
    }

    #[test]
    fn department_history_receipt_link_opens_sale_overview_and_fails_closed() {
        let route = "/front/acme/co-acme/pos/departments/operations/history/receipts/r-1/overview";
        let linked = entry_for("acme", Some(route.to_owned()));
        assert_eq!(
            linked,
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/front/northstar/co-acme/pos/departments/operations/history/receipts/r-9/overview?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-9".to_owned(),
                "overview".to_owned()
            ))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&linked, &linked), None);
        assert_eq!(follow(&linked, &nav), Some((Screen::Home, None)));
        for route in [
            "/front/other/co-acme/pos/departments/operations/history/receipts/r-1/overview",
            "/front/acme/co-acme/pms/departments/operations/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/r-1/details",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/r-1/Overview",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/r-1/",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/r%2F1/overview",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/a..b/overview",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/has space/overview",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/r-1",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/r-1/overview/extra",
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
                "/front/acme/co-acme/pos/departments/operations/history/receipts/r-1/details"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&linked, &rejected), None);
        assert_eq!(
            follow(&rejected, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
    }

    #[test]
    fn receipt_links_open_sale_overview_across_location_prefixes_and_fail_closed() {
        for tab in ["sale", "history", "shifts"] {
            for route in [
                format!("/front/acme/co-acme/pos/holding/{tab}/receipts/r-1/overview"),
                format!("/front/acme/co-acme/pos/branches/main/{tab}/receipts/r-1/overview"),
                format!(
                    "/front/acme/co-acme/pos/departments/operations/{tab}/receipts/r-1/overview"
                ),
                format!(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/{tab}/receipts/r-1/overview"
                ),
            ] {
                assert_eq!(
                    entry_for("acme", Some(route.clone())),
                    Entry::Link(Link::FrontDesk(
                        "pos_sale".to_owned(),
                        "r-1".to_owned(),
                        "overview".to_owned()
                    )),
                    "{route}"
                );
            }
        }
        for route in [
            "/front/acme/co-acme/pos/departments/operations/history/receipts/night-audit/overview",
            "/front/acme/co-acme/pos/departments/operations/history/receipts/housekeeping/overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/night-audit/overview",
        ] {
            let id = route.rsplit('/').nth(1).expect("receipt id");
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Link(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    id.to_owned(),
                    "overview".to_owned()
                )),
                "{route}"
            );
        }
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let holding = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/holding/sale/receipts/r-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &holding),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&holding, &holding), None);
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview?recordSection=overview"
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
            "/front/other/co-acme/pos/holding/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/holding/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/details",
            "/front/acme/co-acme/pos/holding/sale/receipts/r-1/",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/",
            "/front/acme/co-acme/pos/branches/main/departments/operations/shifts/receipts/r-1/",
            "/front/acme/co-acme/pos/holding/shifts/receipts/r-1",
            "/front/acme/co-acme/pos/branches/main/departments/operations/sale/receipts/r-1/overview/extra",
            "/front/acme/co-acme/pos/holding/history/receipts/a..b/overview",
            "/front/acme/co-acme/pos/branches//sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/holding/HISTORY/receipts/r-1/overview",
            "/front/acme/co-acme/pos/holding/SALE/receipts/r-1/overview",
            "/front/acme/co-acme/pos/HOLDING/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/holding/sale/RECEIPTS/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/HISTORY/receipts/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
    }

    #[test]
    fn canonical_branch_history_receipt_scope_decoding_and_activation() {
        let linked = Entry::Link(Link::FrontDesk(
            "pos_sale".to_owned(),
            "r-1".to_owned(),
            "overview".to_owned(),
        ));
        for route in [
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview?recordSection=overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview?record%53ection=over%76iew",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), linked, "{route}");
        }
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&linked, &linked), None);
        for route in [
            "/front/other/co-acme/pos/branches/main/history/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/history/receipts/r-1/overview",
            "/front/acme/co-acme/%70os/branches/main/history/receipts/r-1/overview",
            "/front/ac%6de/co-acme/pos/branches/main/history/receipts/r-1/overview",
            "/front/acme/a..b/pos/branches/main/history/receipts/r-1/overview",
            "/front/acme/../pos/branches/main/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/a..b/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/../history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/ma%69n/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/%62ranches/main/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/hist%6fry/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/history/receipt%73/r-1/overview",
            "/front/acme/co-acme/pos/branches//history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r%2F1/overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/%2e%2e/overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/a..b/overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/details",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/Overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/over%76iew",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/%6fverview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview?recordSection=details",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview?recordSection=over%zz",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview?section=overview&recordSection=overview",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview/extra",
            "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/overview/",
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
                "/front/acme/co-acme/pos/branches/main/history/receipts/r-1/details"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&linked, &rejected), None);
        assert_eq!(
            follow(&rejected, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
    }

    #[test]
    fn canonical_branch_sale_receipt_scope_decoding_and_activation() {
        let linked = Entry::Link(Link::FrontDesk(
            "pos_sale".to_owned(),
            "r-1".to_owned(),
            "overview".to_owned(),
        ));
        for route in [
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview?recordSection=overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview?record%53ection=over%76iew",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), linked, "{route}");
        }
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&linked, &linked), None);
        for route in [
            "/front/other/co-acme/pos/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/POS/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/%70os/branches/main/sale/receipts/r-1/overview",
            "/front/ac%6de/co-acme/pos/branches/main/sale/receipts/r-1/overview",
            "/front/acme/a..b/pos/branches/main/sale/receipts/r-1/overview",
            "/front/acme/../pos/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/a..b/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/../sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/ma%69n/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/%62ranches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/Branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/BRANCHES/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/sa%6ce/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/SALE/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/Sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/sale%20/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipt%73/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/sale/Receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/sale/RECEIPTS/r-1/overview",
            "/front/acme/co-acme/pos/branches//sale/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r%2F1/overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/%2e%2e/overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/a..b/overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/details",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/Overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/over%76iew",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/%6fverview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview?recordSection=details",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview?recordSection=over%zz",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview?section=overview&recordSection=overview",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview/extra",
            "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview/",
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
                "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/details"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&linked, &rejected), None);
        assert_eq!(
            follow(&rejected, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
    }

    #[test]
    fn canonical_branch_department_history_receipt_scope_decoding_and_activation() {
        let linked = Entry::Link(Link::FrontDesk(
            "pos_sale".to_owned(),
            "r-1".to_owned(),
            "overview".to_owned(),
        ));
        for route in [
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/overview?recordSection=overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/overview?record%53ection=over%76iew",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), linked, "{route}");
        }
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        for route in [
            "/front/other/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/history/receipts/r-1/overview",
            "/front/acme/a..b/pos/branches/main/departments/operations/history/receipts/r-1/overview",
            "/front/acme/../pos/branches/main/departments/operations/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/a..b/departments/operations/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/../departments/operations/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/a..b/history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/../history/receipts/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/details",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/Overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/over%76iew",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/%6fverview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r%2F1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/%2e%2e/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/overview?recordSection=details",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/overview?recordSection=over%zz",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/overview?section=overview&recordSection=overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1",
            "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/overview/extra",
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
                "/front/acme/co-acme/pos/branches/main/departments/operations/history/receipts/r-1/details"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&linked, &rejected), None);
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("segment.contains(\"..\")"));
    }

    #[test]
    fn canonical_department_shifts_receipt_decoding_scope_and_activation() {
        let linked = Entry::Link(Link::FrontDesk(
            "pos_sale".to_owned(),
            "r-1".to_owned(),
            "overview".to_owned(),
        ));
        for route in [
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1/overview?recordSection=overview",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1/overview?record%53ection=over%76iew",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), linked, "{route}");
        }
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(follow(&linked, &linked), None);
        for route in [
            "/front/other/co-acme/pos/departments/operations/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pms/departments/operations/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/%70os/departments/operations/shifts/receipts/r-1/overview",
            "/front/ac%6de/co-acme/pos/departments/operations/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pos/department%73/operations/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pos/departments/operation%73/shifts/receipts/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/shift%73/receipts/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipt%73/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r%2F1/overview",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1/details",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1/Overview",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1/over%76iew",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1",
            "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1/overview/extra",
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
                "/front/acme/co-acme/pos/departments/operations/shift%73/receipts/r-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&linked, &rejected), None);
        assert_eq!(
            follow(&rejected, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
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
            "/front/acme/co-acme/pos/branches/a..b/departments/operations/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/a..b/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/a..b/front-desk/records/pos_sale/r-1/overview",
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
    fn record_id_change_in_same_mount_renders_new_detail_before_effect() {
        let first = entry_for("acme", Some("/pos/acme/receipt/r-1".to_owned()));
        let second = entry_for("acme", Some("/pos/acme/receipt/r-2".to_owned()));
        let target = Link::Receipt("r-2".to_owned());
        assert_eq!(
            follow(&first, &second),
            Some((Screen::Receipt, Some(target)))
        );
        let front_first = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/s-1/overview"
                    .to_owned(),
            ),
        );
        let front_second = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/s-2/overview"
                    .to_owned(),
            ),
        );
        let target = Link::FrontDesk(
            "pos_sale".to_owned(),
            "s-2".to_owned(),
            "overview".to_owned(),
        );
        assert_eq!(
            follow(&front_first, &front_second),
            Some((Screen::SaleRecord, Some(target)))
        );
        let source = include_str!("pos.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[source.find("pub fn PosStandalone").expect("mount")..tests_at];
        let effect_at = mount.find("use_effect(move || {").expect("effect");
        let followed_at = mount
            .find("let followed = if seen_now != entry")
            .expect("followed");
        let active_at = mount.find("let active = match &followed").expect("active");
        assert!(effect_at < followed_at && followed_at < active_at);
        assert!(mount.contains("Some(Link::Receipt(id)) => open_receipt = Some(id.clone()),"));
        assert!(mount.contains("\"pos_receipt\" => open_receipt = Some(id.clone()),"));
    }

    #[test]
    fn work_role_link_change_in_same_mount_remounts_choice_view() {
        let first = entry_for(
            "acme",
            Some("/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fpos%2Fsales".to_owned()),
        );
        let second = entry_for(
            "acme",
            Some(
                "/holdings/acme/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fpos%2Fsales&notice=access-changed"
                    .to_owned(),
            ),
        );
        let target = Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/pos/sales".to_owned(),
            changed: true,
        });
        assert_eq!(
            follow(&first, &second),
            Some((Screen::RoleChoice, Some(target)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains(
            "key: \"{Screen::RoleChoice.key()}-{context_stamp}-{role.company}-{role.next}-{role.changed}\""
        ));
    }

    #[test]
    fn role_stamp_changes_on_any_authorized_context_switch() {
        let base = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let stamp = role_stamp(&base, Some("u-1"));
        assert_eq!(stamp, role_stamp(&base, Some("u-1")));
        for switched in [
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
                Some("north".to_owned()),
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
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context"),
        ] {
            assert_ne!(stamp, role_stamp(&switched, Some("u-1")));
        }
        assert_ne!(stamp, role_stamp(&base, Some("u-2")));
        assert_ne!(stamp, role_stamp(&base, None));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("let context_stamp = role_stamp(&context, actor_user.as_deref());"));
        assert!(production.contains(
            "key: \"{Screen::RoleChoice.key()}-{context_stamp}-{role.company}-{role.next}-{role.changed}\""
        ));
    }

    #[test]
    fn register_session_mounts_reset_on_company_context_switch() {
        let acme = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let other = erpx_client::Context::new(
            "co-other",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            role_stamp(&acme, Some("u-1")),
            role_stamp(&other, Some("u-1"))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("key: \"{slug}-pos-shifts-{context_stamp}\""));
        assert!(production
            .contains("key: \"{slug}-pos-shift-record-{context_stamp}-{id}\""));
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
                Some(
                    "/holdings/acme/pos/records/pos_report/2026-01-01?registerId=reg-1&shiftId=sh-1&currency=THB&record%53ection=over%76iew"
                        .to_owned(),
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB&recordSection=overview"
                        .to_owned(),
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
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
    fn pos_report_receipts_require_business_date_and_typed_args() {
        assert!(business_date_ok("2024-02-29"));
        assert!(business_date_ok("2000-02-29"));
        assert!(!business_date_ok("2026-02-29"));
        assert!(!business_date_ok("1900-02-29"));
        assert!(!business_date_ok("2026-02-30"));
        assert!(!business_date_ok("2026-04-31"));
        assert!(!business_date_ok("2026-01-32"));
        assert!(!business_date_ok("2026-13-01"));
        assert!(!business_date_ok("2026-1-01"));
        assert!(!business_date_ok("r-1"));
        assert!(arg_ok("reg-1"));
        assert!(arg_ok(&"x".repeat(180)));
        assert!(!arg_ok(""));
        assert!(!arg_ok(&"x".repeat(181)));
        assert!(currency_ok("THB"));
        assert!(!currency_ok("thb"));
        assert!(!currency_ok("TH"));
        let receipts = Link::ReportReceipts(
            "2024-02-29".to_owned(),
            "overview".to_owned(),
            "reg-1".to_owned(),
            "sh-1".to_owned(),
            "THB".to_owned(),
        );
        let valid = entry_for(
            "acme",
            Some(
                "/holdings/acme/pos/records/pos_report/2024-02-29/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                    .to_owned(),
            ),
        );
        assert_eq!(valid, Entry::Link(receipts.clone()));
        assert_ne!(
            valid,
            Entry::Link(Link::DayReport(
                "2024-02-29".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/pos/records/pos_report/2026-01-01/overview?register%49d=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned(),
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned(),
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        for route in [
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&currency=THB",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=&shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=%20&currency=THB",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&registerId=reg-2&shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB&currency=USD",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=%zz&shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=thb",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=TH",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THBA",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=T1B",
            "/holdings/acme/pos/records/pos_report/2026-02-29/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/records/pos_report/2026-04-31/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/records/pos_report/r-1/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/records/pos_report/dc-1/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
            "/holdings/acme/pos/records/pos_report/2026-01-01/overview#registerId=reg-1&shiftId=sh-1&currency=THB",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/2026-01-01/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_report/dc-1/overview?registerId=reg-1&shiftId=sh-1&currency=THB",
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
                    "/holdings/acme/pos/records/pos_report/2026-01-01/overview?registerId={}&shiftId=sh-1&currency=THB",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/pos/acme/day-report/dc-1".to_owned())),
            Entry::Link(Link::DayReport("dc-1".to_owned(), String::new()))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &valid),
            Some((Screen::DayReport, Some(receipts)))
        );
        assert_eq!(follow(&valid, &valid), None);
    }

    #[test]
    fn leaving_receipts_link_clears_stale_receipts_panel() {
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        let effect_at = production.find("use_effect(move || {").expect("effect");
        let body = &production[effect_at..];
        assert!(body.contains("front_link.set(None);\n                report_receipts.set(None);"));
        let receipts_arm = body.find("Some(Link::ReportReceipts(").expect("receipts arm");
        let reset = body.find("report_receipts.set(Some(").expect("receipts reset");
        assert!(receipts_arm < reset);
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let valid = entry_for(
            "acme",
            Some(
                "/holdings/acme/pos/records/pos_report/2024-02-29/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&valid, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn front_desk_link_clears_stale_manual_lookup() {
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        let effect_at = production.find("use_effect(move || {").expect("effect");
        let body = &production[effect_at..];
        let arm = body.find("Some(Link::FrontDesk(").expect("front arm");
        let set_link = body
            .find("front_link.set(Some((kind, id, section)))")
            .expect("front set");
        assert!(arm < set_link);
        let arm_body = &body[arm..set_link];
        for (kind, text, picked) in [
            ("\"pos_sale\"", "sale_text.set(id.clone())", "sale_id.set(None)"),
            (
                "\"pos_shift\"",
                "shift_text.set(id.clone())",
                "shift_id.set(None)",
            ),
            (
                "\"pos_receipt\"",
                "receipt_text.set(id.clone())",
                "receipt_id.set(None)",
            ),
            (
                "\"pos_initial_stock\"",
                "initial_text.set(id.clone())",
                "initial_id.set(None)",
            ),
        ] {
            assert!(arm_body.contains(kind), "{kind}");
            let text_at = arm_body.find(text).expect(text);
            let picked_at = arm_body.find(picked).expect(picked);
            assert!(text_at < picked_at, "{text}");
        }
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let front_sale = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/front-desk/records/pos_sale/r-2/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&nav, &front_sale),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-2".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
    }

    #[test]
    fn branch_switch_clears_stale_selection_and_preserves_shell_receipt_sale_identity() {
        let main = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview"
                    .to_owned(),
            ),
        );
        let east = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/east/sale/receipts/r-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            main,
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(east, main);
        assert_eq!(follow(&main, &east), None);
        let main_context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let east_context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("east".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            role_stamp(&main_context, Some("u-1")),
            role_stamp(&east_context, Some("u-1"))
        );
        let source = include_str!("pos.rs");
        let start = source.find("pub fn PosStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let mut seen_stamp = use_signal(|| context_stamp.clone());"));
        assert!(mount.contains("seen_stamp.read().clone() != context_stamp"));
        assert!(mount.contains("seen_entry.set(entry.clone());"));
        assert!(mount.contains("sale_id.set(linked_sale.clone());"));
        assert!(mount.contains("front_link.set(linked_front.clone());"));
        assert!(mount.contains("\"pos_sale\" => sale_text.set(id.clone()),"));
        let sync_at = mount.find("let mut seen_stamp").expect("stamp sync");
        let effect_at = mount.find("use_effect").expect("route effect");
        assert!(sync_at < effect_at);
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
            "/front/acme/co-acme/pms/branches/a..b/reservations/records/pms_record/r-1/overview",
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
    fn department_reservations_pms_owned_links_stay_nav_and_other_claims_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/departments/front-desk/reservations".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/departments/front-desk/reservations".to_owned())
            ),
            Entry::Nav
        );
        for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            let route = format!(
                "/front/acme/co-acme/pms/departments/front-desk/reservations/records/{kind}/r-1/overview"
            );
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{kind}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/overview?tab=lines"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pos/departments/front-desk/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/departments/front-desk/reservations/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/departments/a..b/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/has space/overview",
            "/front/other/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/overview",
            "/front//co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/%70ms/departments/front-desk/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/depart%6dents/front-desk/reservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/departments/front-desk/%72eservations/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/departments/front-desk/reservations/records/pms_record/r-1/overview?recordSection=overview",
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
                    "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(
                    "/front//co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let owned = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/departments/front-desk/reservations/records/pms_record/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&nav, &owned), None);
        let rejected = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/departments/front-desk/reservations/records/pms_record/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production
            .contains("fn entry_for_reservations(path: &str, slug: &str) -> Entry"));
        assert!(production.contains(
            "parts.get(5) == Some(&\"departments\") && parts.get(7) == Some(&\"reservations\")"
        ));
        assert!(production.contains("\"pms_hotel_record\""));
    }

    #[test]
    fn branch_guest_accounts_pms_owned_links_stay_nav_and_other_claims_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/branches/main/guest-accounts".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/branches/main/guest-accounts".to_owned())
            ),
            Entry::Nav
        );
        for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            let route = format!(
                "/front/acme/co-acme/pms/branches/main/guest-accounts/records/{kind}/r-1/overview"
            );
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{kind}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/overview?tab=lines"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pos/branches/main/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/guest-accounts/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/a..b/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/has space/overview",
            "/front/other/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/overview",
            "/front//co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/erp/branches/main/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches//guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/guest-accounts/records/pms_record/r-1/overview?recordSection=overview",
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
                    "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(
                    "/front//co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let owned = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&sale, &owned), Some((Screen::Home, None)));
        let rejected = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/branches/main/guest-accounts/records/pms_record/r-1/details"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&sale, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production
            .contains("fn entry_for_guest_accounts(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(7) == Some(&\"guest-accounts\")"));
        assert!(production.contains("\"pms_hotel_record\""));
    }

    #[test]
    fn nested_guest_accounts_records_links_route_by_app_and_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let shapes: [&str; 3] = [
            "/front/acme/co-acme/{app}/holding/guest-accounts",
            "/front/acme/co-acme/{app}/departments/operations/guest-accounts",
            "/front/acme/co-acme/{app}/branches/main/departments/operations/guest-accounts",
        ];
        for shape in shapes {
            for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
                let route = shape.replace("{app}", "pms") + &format!("/records/{kind}/r-1/overview");
                assert_eq!(entry_for("acme", Some(route.clone())), Entry::Nav, "{route}");
            }
            let valid = shape.replace("{app}", "pms") + "/records/pms_record/r-1/overview";
            for route in [
                shape.replace("{app}", "pms") + "/records/pos_sale/r-1/overview",
                shape.replace("{app}", "pos") + "/records/pms_record/r-1/overview",
                shape.replace("{app}", "pos") + "/records/pos_sale/r-1/overview",
                shape.replace("{app}", "pms") + "/records/pms_booking_refund/r-1/overview",
                shape.replace("{app}", "pms") + "/records/pms_counter_refund/r-1/overview",
                shape.replace("{app}", "pms") + "/records/pos_receipt/r-1/overview",
                shape.replace("{app}", "pms") + "/records/pms_record/r-1/details",
                shape.replace("{app}", "pms") + "/records/pms_record/r-1/Overview",
                shape.replace("{app}", "pms") + "/records/pms_record/r-1/over%76iew",
                shape.replace("{app}", "pms") + "/records/pms_record/r-1/",
                shape.replace("{app}", "pms") + "/records/pms_record/r-1",
                shape.replace("{app}", "pms") + "/records/pms_record/r-1/overview/extra",
                shape.replace("{app}", "pms") + "/records/pms_record/r%2F1/overview",
                shape.replace("{app}", "pms") + "/records/pms_record/a..b/overview",
                shape.replace("{app}", "pms") + "/records/pms_record/has space/overview",
                shape.replace("{app}", "erp") + "/records/pms_record/r-1/overview",
                valid.replace("guest-accounts", "guest%2Daccounts"),
                valid.replace("guest-accounts", "GUEST-ACCOUNTS"),
                valid.replace("acme/co-acme", "other/co-acme"),
            ] {
                assert_eq!(
                    entry_for("acme", Some(route.clone())),
                    Entry::Unavailable,
                    "{route}"
                );
            }
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "{}/records/pms_record/{}/overview",
                        shape.replace("{app}", "pms"),
                        "x".repeat(101)
                    ))
                ),
                Entry::Unavailable
            );
        }
        for route in [
            "/front/acme/co-acme/pms/departments/operations/guest-accounts",
            "/front/acme/co-acme/pos/departments/operations/guest-accounts",
            "/front/acme/co-acme/pms/branches/main/departments/operations/guest-accounts",
            "/front/acme/co-acme/pos/branches/main/departments/operations/guest-accounts",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), Entry::Nav, "{route}");
        }
        for route in [
            "/front/acme/co-acme/pms/holdin%67/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/department%73/operations/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/departments//guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/guest%2Daccounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches//departments/operations/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/department%73/operations/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments//guest-accounts/records/pms_record/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/holding/guest-accounts/records/pms_record/r-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        for route in [
            "/front/acme/co-acme/pms/holding/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/departments/operations/guest-accounts/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/guest-accounts/records/pms_record/r-1/overview",
        ] {
            let owned = entry_for("acme", Some(route.to_owned()));
            assert_eq!(follow(&sale, &owned), Some((Screen::Home, None)), "{route}");
        }
        let rejected = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/holding/guest-accounts/records/pos_sale/r-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&sale, &rejected), None);
        let owned = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/departments/operations/guest-accounts/records/pms_record/r-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_guest_records(path: &str, slug: &str, guest: usize) -> Entry"));
        assert!(production.contains("entry_for_guest_records(path, slug, 6)"));
        assert!(production.contains("entry_for_guest_records(path, slug, 7)"));
        assert!(production.contains("entry_for_guest_records(path, slug, 9)"));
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
            "/front/acme/co-acme/pos/branches/main/departments/operations/night%2Daudit/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night%2Daudit/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/Night-Audit/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/branch%65s/main/department%73/operations/night%2Daudit/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/Branches/main/Departments/operations/Night-Audit/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/night-audit/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/a..b/departments/operations/night-audit/records/pms_record/r-1/overview",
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
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/departments/operations/night-audit"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/departments/operations/night-audit/records/pms_record/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pos/departments/operations/night-audit/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/departments/operations/night-audit/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/departments/operations/night-audit/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/departments/operations/night-audit/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/departments/operations/Night-Audit/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/departments/operations/night-audit/records/pms_record/r-1/overview/extra",
            "/front/other/co-acme/pms/departments/operations/night-audit/records/pms_record/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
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
        assert!(production.contains("seg_alias(seg, \"night-audit\")"));
        assert!(production.contains("fam(parts.get(5), \"branches\")"));
        assert!(production.contains("\"pms_hotel_record\""));
    }

    #[test]
    fn department_housekeeping_pms_owned_links_stay_nav_and_pos_claims_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/branches/main/departments/operations/housekeeping"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            let route = format!(
                "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/{kind}/r-1/overview"
            );
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{kind}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/overview?tab=lines"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pos/branches/main/departments/operations/housekeeping/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/departments/operations/housekeeping/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pos_sale/r-1/overview?recordSection=overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/a..b/departments/operations/housekeeping/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/has space/overview",
            "/front/other/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/overview",
            "/front//co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches//departments/operations/housekeeping/records/pms_record/r-1/overview",
            "/front/acme/co-acme/erp/branches/main/departments/operations/housekeeping/records/pms_record/r-1/overview",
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
                    "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(
                    "/front//co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let owned = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/branches/main/departments/operations/housekeeping/records/pms_record/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&sale, &owned), Some((Screen::Home, None)));
        let rejected = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/housekeeping/records/pos_sale/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&sale, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_housekeeping(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(9) == Some(&\"housekeeping\")"));
        assert!(production.contains("\"pms_hotel_record\""));
    }

    #[test]
    fn branch_housekeeping_pms_owned_links_stay_nav_and_pos_claims_fail_closed() {
        for route in [
            "/front/acme/co-acme/pms/branches/main/housekeeping",
            "/front/acme/co-acme/pos/branches/main/housekeeping",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Nav,
                "{route}"
            );
        }
        for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            let route = format!(
                "/front/acme/co-acme/pms/branches/main/housekeeping/records/{kind}/r-1/overview"
            );
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{kind}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/overview?tab=lines"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pos/branches/main/housekeeping/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/housekeeping/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pos_report/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pos_sale/r-1/overview?recordSection=overview",
            "/front/acme/co-acme/pos/branches/main/%68ousekeeping/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/Housekeeping/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/branches/main/housekeeping%20/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/r-1",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/branches/a..b/housekeeping/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/has space/overview",
            "/front/other/co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/overview",
            "/front//co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/branches//housekeeping/records/pms_record/r-1/overview",
            "/front/acme/co-acme/erp/branches/main/housekeeping/records/pms_record/r-1/overview",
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
                    "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(
                    "/front//co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let owned = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/branches/main/housekeeping/records/pms_record/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&sale, &owned), Some((Screen::Home, None)));
        let rejected = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/housekeeping/records/pos_sale/r-1/overview"
                    .to_owned()
            ),
        );
        assert_eq!(follow(&sale, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("parts.get(7) == Some(&\"housekeeping\")"));
        assert!(production.contains("seg_alias(seg, \"housekeeping\")"));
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
            Entry::Link(Link::Sales)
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

    #[test]
    fn holding_front_lists_route_by_app_and_fail_closed_on_foreign_scope() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for (route, want) in [
            (
                "/front/acme/co-acme/pos/holding/sale",
                Entry::Link(Link::Sales),
            ),
            (
                "/front/acme/co-acme/pos/holding/shifts",
                Entry::Link(Link::Shifts),
            ),
            (
                "/front/acme/co-acme/pos/holding/history",
                Entry::Link(Link::History),
            ),
            (
                "/front/acme/co-acme/pos/holding/kitchen",
                Entry::Link(Link::Kitchen),
            ),
            (
                "/front/acme/co-acme/pms/rooms",
                Entry::Nav,
            ),
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), want, "{route}");
        }
        for tab in [
            "front-desk",
            "guest-accounts",
            "housekeeping",
            "night-audit",
            "reservations",
            "rooms",
            "today",
        ] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!("/front/acme/co-acme/pms/holding/{tab}"))
                ),
                Entry::Nav,
                "{tab}"
            );
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!("/front/acme/co-acme/pos/holding/{tab}"))
                ),
                Entry::Unavailable,
                "{tab}"
            );
        }
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let sales = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/holding/sale".to_owned()),
        );
        assert_eq!(
            follow(&nav, &sales),
            Some((Screen::Sales, Some(Link::Sales)))
        );
        assert_eq!(follow(&sales, &sales), None);
        for route in [
            "/front/other/co-acme/pos/holding/sale",
            "/front//co-acme/pos/holding/sale",
            "/front/acme//pos/holding/sale",
            "/front/acme/co acme/pos/holding/sale",
            "/front/acme/co%2Facme/pos/holding/sale",
            "/front/acme/a..b/pos/holding/sale",
            "/front/acme/co-acme/pms/holding/sale",
            "/front/acme/co-acme/erp/holding/sale",
            "/front/acme/co-acme/POS/holding/sale",
            "/front/acme/co-acme/%70os/holding/sale",
            "/front/acme/co-acme/pos/holding/sal%65",
            "/front/acme/co-acme/pos/holding/SALE",
            "/front/acme/co-acme/pos/holdin%67/history",
            "/front/acme/co-acme/pos/HOLDING/history",
            "/front/acme/co-acme/pos/holding/sale/",
            "/front/acme/co-acme/pos/holding/bogus",
            "/front/acme/co-acme/pms/holding/front%2ddesk",
            "/front/acme/co-acme/pms/holding/rooms/",
            "/front/acme/co-acme/pos/rooms",
            "/front/acme/co-acme/pms/holding/kitchen",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("", Some("/front//co-acme/pos/holding/sale".to_owned())),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/holding/rooms".to_owned()),
        );
        assert_eq!(follow(&sales, &rejected), None);
        assert_eq!(
            follow(&rejected, &sales),
            Some((Screen::Sales, Some(Link::Sales)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_holding_list(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(5) == Some(&\"holding\") && parts.len() == 7"));
    }

    #[test]
    fn holding_rooms_records_route_by_product_and_fail_closed() {
        for kind in [
            "pms_record",
            "pms_entry",
            "pms_hotel_sources",
            "pms_hotel_record",
        ] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/front/acme/co-acme/pms/holding/rooms/records/{kind}/r-1/overview"
                    ))
                ),
                Entry::Nav,
                "{kind}"
            );
        }
        let rooms = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pms/holding/rooms/records/pms_record/r-1/overview"
                    .to_owned(),
            ),
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(follow(&nav, &rooms), None);
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        assert_eq!(follow(&sale, &rooms), Some((Screen::Home, None)));
        for route in [
            "/front/acme/co-acme/pos/holding/rooms/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pos/holding/rooms/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/holding/rooms/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_bogus/r-1/overview",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_record/r-1",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/holding/rooms/records",
            "/front/other/co-acme/pms/holding/rooms/records/pms_record/r-1/overview",
            "/front//co-acme/pms/holding/rooms/records/pms_record/r-1/overview",
            "/front/acme//pms/holding/rooms/records/pms_record/r-1/overview",
            "/front/acme/a..b/pms/holding/rooms/records/pms_record/r-1/overview",
            "/front/acme/co-acme/%70ms/holding/rooms/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/holding/%72ooms/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/holding/rooms/%72ecords/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/holding/rooms/records/pms%5frecord/r-1/overview",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/holding/rooms/records/pms_record/a..b/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pms/holding/rooms/records/pms_record/r-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/holding/rooms/records/pos_sale/r-1/overview".to_owned()),
        );
        assert_eq!(follow(&rooms, &rejected), None);
        assert_eq!(follow(&rejected, &rooms), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("seg_alias(seg, \"rooms\")"));
        assert!(production.contains("seg_alias(seg, \"records\")"));
    }

    #[test]
    fn holding_notifications_link_opens_typed_screen_and_fails_closed_on_foreign_scope() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/holding/notifications".to_owned())
            ),
            Entry::Link(Link::Notifications)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/holding/notifications?tab=updates#top".to_owned())
            ),
            Entry::Link(Link::Notifications)
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/front/northstar/co-acme/pos/holding/notifications".to_owned())
            ),
            Entry::Link(Link::Notifications)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/notifications".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(Screen::Notifications.key(), "pos-notifications");
        assert_eq!(Screen::Notifications.label(), "Notifications");
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let owned = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/holding/notifications".to_owned()),
        );
        assert_eq!(
            follow(&sale, &owned),
            Some((Screen::Notifications, Some(Link::Notifications)))
        );
        assert_eq!(follow(&owned, &owned), None);
        for route in [
            "/front/other/co-acme/pos/holding/notifications",
            "/front//co-acme/pos/holding/notifications",
            "/front/acme//pos/holding/notifications",
            "/front/acme/co acme/pos/holding/notifications",
            "/front/acme/co%2Facme/pos/holding/notifications",
            "/front/acme/../pos/holding/notifications",
            "/front/acme/a..b/pos/holding/notifications",
            "/front/acme/co-acme/erp/holding/notifications",
            "/front/acme/co-acme/POS/holding/notifications",
            "/front/acme/co-acme/%70os/holding/notifications",
            "/front/acme/co-acme//holding/notifications",
            "/front/acme/co-acme/pos/holding/notifications/",
            "/front/acme/co-acme/pos/holding/notifications/extra",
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
                    "/front/acme/{}/pos/holding/notifications",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pos/holding/notifications".to_owned())),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/other/co-acme/pos/holding/notifications".to_owned()),
        );
        assert_eq!(follow(&sale, &rejected), None);
        assert_eq!(
            follow(&rejected, &owned),
            Some((Screen::Notifications, Some(Link::Notifications)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_holding_notifications(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(6) == Some(&\"notifications\")"));
        assert!(production.contains("NotificationsView { port: view.clone(), slug: slug.clone() }"));
        assert!(production.contains("p.get_push_settings().await"));
    }

    #[test]
    fn holding_cashier_pos_records_open_and_pms_stays_nav_foreign_fails_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/cashier".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/cashier?tab=shifts#top".to_owned())
            ),
            Entry::Nav
        );
        for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            let route = format!(
                "/front/acme/co-acme/pms/holding/cashier/records/{kind}/r-1/overview"
            );
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{kind}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r-1/overview?tab=folio"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for kind in ["pos_sale", "pos_shift", "pos_receipt", "pos_initial_stock"] {
            let route = format!(
                "/front/acme/co-acme/pos/holding/cashier/records/{kind}/r-1/overview"
            );
            assert_eq!(
                entry_for("acme", Some(route)),
                Entry::Link(Link::FrontDesk(
                    kind.to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                )),
                "{kind}"
            );
        }
        let linked = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/holding/cashier/records/pos_sale/r-1/overview"
                    .to_owned(),
            ),
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/holding/cashier/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        for route in [
            "/front/acme/co-acme/pos/holding/cashier",
            "/front/acme/co-acme/erp/holding/cashier",
            "/front/acme/co-acme/PMS/holding/cashier",
            "/front/acme/co-acme/%70ms/holding/cashier",
            "/front/other/co-acme/pms/holding/cashier",
            "/front//co-acme/pms/holding/cashier",
            "/front/acme//pms/holding/cashier",
            "/front/acme/co acme/pms/holding/cashier",
            "/front/acme/co%2Facme/pms/holding/cashier",
            "/front/acme/a..b/pms/holding/cashier",
            "/front/acme/co-acme/pms/holding/cashier/",
            "/front/acme/co-acme/pms/holding/cashier/extra",
            "/front/acme/co-acme/pos/holding/cashier/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r-1",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/has space/overview",
            "/front/other/co-acme/pms/holding/cashier/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/holding/cashier/records/pms_record/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/holding/cashier/records/pos_sale/r-1/details",
            "/front/acme/co-acme/pos/holding/cashier/records/pos_sale/r-1/Overview",
            "/front/acme/co-acme/pos/holding/cashier/records/pos_sale/r-1/over%76iew",
            "/front/acme/co-acme/pos/holding/cashier/records/pos_bogus/r-1/overview",
            "/front/acme/co-acme/pos/holding/cashier/records/pos_report/r-1/overview",
            "/front/other/co-acme/pos/holding/cashier/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/holding/cashier/records/pos_sale/r-1/overview?recordSection=history",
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
                    "/front/acme/co-acme/pms/holding/cashier/records/pms_record/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/{}/pms/holding/cashier",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/holding/cashier".to_owned())),
            Entry::Unavailable
        );
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let owned = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/holding/cashier".to_owned()),
        );
        assert_eq!(follow(&sale, &owned), Some((Screen::Home, None)));
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/holding/cashier".to_owned()),
        );
        assert_eq!(follow(&sale, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_holding_cashier(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(6) == Some(&\"cashier\")"));
        assert!(production.contains("\"pms_hotel_record\""));
        assert!(production.contains(
            "erpx_pos_product_ui::screens::front_desk_record_ok(owner_kind, parts[10])"
        ));
    }

    #[test]
    fn holding_front_desk_pos_records_open_and_pms_stays_nav_foreign_fails_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/front-desk".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/holding/front-desk?tab=folio#top".to_owned())
            ),
            Entry::Nav
        );
        for kind in ["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"] {
            let route = format!(
                "/front/acme/co-acme/pms/holding/front-desk/records/{kind}/r-1/overview"
            );
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{kind}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/r-1/overview?tab=folio"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for kind in ["pos_sale", "pos_shift", "pos_receipt", "pos_initial_stock"] {
            let route = format!(
                "/front/acme/co-acme/pos/holding/front-desk/records/{kind}/r-1/overview"
            );
            assert_eq!(
                entry_for("acme", Some(route)),
                Entry::Link(Link::FrontDesk(
                    kind.to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                )),
                "{kind}"
            );
        }
        let linked = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/holding/front-desk/records/pos_sale/r-1/overview"
                    .to_owned(),
            ),
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::SaleRecord,
                Some(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned()
                ))
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/holding/front-desk/records/pos_report/2026-01-01/overview?registerId=reg-1&shiftId=sh-1&currency=THB"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ReportReceipts(
                "2026-01-01".to_owned(),
                "overview".to_owned(),
                "reg-1".to_owned(),
                "sh-1".to_owned(),
                "THB".to_owned()
            ))
        );
        for route in [
            "/front/acme/co-acme/pos/holding/front-desk",
            "/front/acme/co-acme/erp/holding/front-desk",
            "/front/acme/co-acme/PMS/holding/front-desk",
            "/front/acme/co-acme/%70ms/holding/front-desk",
            "/front/other/co-acme/pms/holding/front-desk",
            "/front//co-acme/pms/holding/front-desk",
            "/front/acme//pms/holding/front-desk",
            "/front/acme/co acme/pms/holding/front-desk",
            "/front/acme/co%2Facme/pms/holding/front-desk",
            "/front/acme/a..b/pms/holding/front-desk",
            "/front/acme/co-acme/pms/holding/front-desk/",
            "/front/acme/co-acme/pms/holding/front-desk/extra",
            "/front/acme/co-acme/pos/holding/front-desk/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/r-1/details",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/r-1/Overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/r-1/over%76iew",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/r-1/",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/r-1",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/r-1/overview/extra",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/r%2F1/overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/a..b/overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/has space/overview",
            "/front/other/co-acme/pms/holding/front-desk/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/holding/front-desk/records/pos_sale/r-1/details",
            "/front/acme/co-acme/pos/holding/front-desk/records/pos_sale/r-1/Overview",
            "/front/acme/co-acme/pos/holding/front-desk/records/pos_sale/r-1/over%76iew",
            "/front/acme/co-acme/pos/holding/front-desk/records/pos_bogus/r-1/overview",
            "/front/acme/co-acme/pos/holding/front-desk/records/pos_report/r-1/overview",
            "/front/other/co-acme/pos/holding/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/holding/front-desk/records/pos_sale/r-1/overview?recordSection=history",
            "/front/acme/co-acme/pos/%68olding/front-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/holding/%66ront-desk/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pos/holding/front-desk/%72ecords/pos_sale/r-1/overview",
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
                    "/front/acme/co-acme/pms/holding/front-desk/records/pms_record/{}/overview",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/front/acme/{}/pms/holding/front-desk",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/holding/front-desk".to_owned())),
            Entry::Unavailable
        );
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let owned = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/holding/front-desk".to_owned()),
        );
        assert_eq!(follow(&sale, &owned), Some((Screen::Home, None)));
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/holding/front-desk".to_owned()),
        );
        assert_eq!(follow(&sale, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_holding_front_desk(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(6) == Some(&\"front-desk\")"));
    }

    #[test]
    fn cashier_pms_owned_stays_nav_and_pos_or_foreign_claims_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/cashier".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pms/cashier?tab=shifts#top".to_owned())
            ),
            Entry::Nav
        );
        for route in [
            "/front/acme/co-acme/pos/cashier",
            "/front/acme/co-acme/erp/cashier",
            "/front/acme/co-acme/PMS/cashier",
            "/front/acme/co-acme/%70ms/cashier",
            "/front/acme/co-acme//cashier",
            "/front/other/co-acme/pms/cashier",
            "/front/%61cme/co-acme/pms/cashier",
            "/front//co-acme/pms/cashier",
            "/front/acme//pms/cashier",
            "/front/acme/co acme/pms/cashier",
            "/front/acme/co%2Facme/pms/cashier",
            "/front/acme/a..b/pms/cashier",
            "/front/acme/co-acme/pms/cashier/",
            "/front/acme/co-acme/pms/cashier/extra",
            "/front/acme/co-acme/pos/cashier/records/pos_sale/r-1/overview",
            "/front/acme/co-acme/pms/cashier/records/pms_record/r-1/overview",
            "/front/acme/co-acme/pms/cashier/records/pms_record/r-1/details",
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
                Some(format!("/front/acme/{}/pms/cashier", "x".repeat(101)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/cashier".to_owned())),
            Entry::Unavailable
        );
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        let owned = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/cashier".to_owned()),
        );
        assert_eq!(follow(&sale, &owned), Some((Screen::Home, None)));
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/cashier".to_owned()),
        );
        assert_eq!(follow(&sale, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_cashier(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(5) == Some(&\"cashier\")"));
    }

    #[test]
    fn front_kitchen_links_open_typed_kitchen_and_foreign_scope_fails_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for route in [
            "/front/acme/co-acme/pos/kitchen",
            "/front/acme/co-acme/pos/kitchen?tab=kitchen#top",
            "/front/acme/co-acme/pos/holding/kitchen",
            "/front/acme/co-acme/pos/branches/main/kitchen",
            "/front/acme/co-acme/pos/departments/operations/kitchen",
            "/front/acme/co-acme/pos/branches/main/departments/operations/kitchen",
            "/front/acme/co-acme/pos/kitchen/",
            "/front/acme/co-acme/pos/holding/kitchen/",
            "/front/acme/co-acme/pos/branches/main/kitchen/",
            "/front/acme/co-acme/pos/departments/operations/kitchen/",
            "/front/acme/co-acme/pos/branches/main/departments/operations/kitchen/",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Link(Link::Kitchen),
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/front/northstar/co-acme/pos/branches/main/kitchen".to_owned())
            ),
            Entry::Link(Link::Kitchen)
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let kitchen = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/kitchen".to_owned()),
        );
        assert_eq!(
            follow(&nav, &kitchen),
            Some((Screen::Kitchen, Some(Link::Kitchen)))
        );
        assert_eq!(follow(&kitchen, &kitchen), None);
        assert_eq!(follow(&kitchen, &nav), Some((Screen::Home, None)));
        for route in [
            "/front/other/co-acme/pos/kitchen",
            "/front//co-acme/pos/kitchen",
            "/front/acme//pos/kitchen",
            "/front/acme/co acme/pos/kitchen",
            "/front/acme/co%2Facme/pos/kitchen",
            "/front/acme/a..b/pos/kitchen",
            "/front/acme/co-acme/pms/kitchen",
            "/front/acme/co-acme/erp/kitchen",
            "/front/acme/co-acme/POS/kitchen",
            "/front/acme/co-acme/%70os/kitchen",
            "/front/acme/co-acme/pos/kitch%65n",
            "/front/acme/co-acme/pos/KITCHEN",
            "/front/acme/co-acme/pos/branches/main/kitche%6e",
            "/front/acme/co-acme/pos/branches//kitchen",
            "/front/acme/co-acme/pos/branches/has space/kitchen",
            "/front/acme/co-acme/pos/branches/a..b/kitchen",
            "/front/acme/co-acme/pos/departments//kitchen",
            "/front/acme/co-acme/pos/branches/kitchen",
            "/front/acme/co-acme/pos/branches/kitchen/",
            "/front/acme/co-acme/pos/branches/KITCHEN",
            "/front/acme/co-acme/pos/branches/KITCHEN/",
            "/front/acme/co-acme/pos/departments/kitchen",
            "/front/acme/co-acme/pos/departments/kitchen/",
            "/front/acme/co-acme/pos/branches/main/departments/kitchen",
            "/front/acme/co-acme/pos/branches/main/departments/kitchen/",
            "/front/acme/co-acme/pms/branches/kitchen/",
            "/front/acme/co-acme/pms/departments/kitchen/",
            "/front/acme/co-acme/pms/kitchen/",
            "/front/other/co-acme/pos/branches/main/kitchen/",
            "/front/other/co-acme/pos/departments/operations/kitchen/",
            "/front/other/co-acme/pos/branches/kitchen/",
            "/front/acme/co-acme/pos/holding/branches/main/kitchen",
            "/front/acme/co-acme/pos/branches/main/departments/operations/kitchen/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                if route.ends_with("/extra") {
                    Entry::Nav
                } else {
                    Entry::Unavailable
                },
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/front/acme/{}/pos/kitchen", "x".repeat(101)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pos/kitchen".to_owned())),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/other/co-acme/pos/kitchen".to_owned()),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(
            follow(&rejected, &kitchen),
            Some((Screen::Kitchen, Some(Link::Kitchen)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_kitchen(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("tail == Some(\"kitchen\")"));
        assert!(production.contains("Link::Kitchen => Screen::Kitchen"));
        assert!(production.contains("KitchenList(port.0, slug)"));
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fpos%2Fsales";
        let role = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/pos/sales".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            role.clone()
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
                next: "/holdings/acme/pos/sales".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-northstar".to_owned(),
                next: "/holdings/northstar/home".to_owned(),
                changed: false,
            }))
        );
        for raw in [
            "/choose-work-role".to_owned(),
            "/choose-work-role?companyId=co-acme".to_owned(),
            "/choose-work-role?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/choose-work-role?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fchoose-work-role".to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
            format!("/pos/acme/choose-work-role?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed work role link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/choose-work-role?companyId=co-acme&next={next}&extra=1#frag"
                ))
            ),
            role.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(&Entry::Nav, &role),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/pos/sales".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &role), None);
        assert_eq!(
            follow(&role, &Entry::Nav),
            Some((Screen::Home, None))
        );
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "pos-role-choice");
        assert_eq!(Screen::RoleChoice.label(), "Work role");
        let option = crate::role_choice::RoleOption {
            id: "as-1".to_owned(),
            version: 2,
            label: "Owner".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        assert_ne!(
            role_row_key("co-acme", &option),
            role_row_key("co-other", &option)
        );
        let source = include_str!("pos.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("role.next.split('/').nth(2) != Some(slug)"));
        let start = source.find("pub fn PosStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("role.company == role_company"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("gate");
        let company_at = mount
            .find("let role_company = context.company().to_owned();")
            .expect("role company");
        let role_at = mount.find("role.company == role_company").expect("role gate");
        assert!(gate_at < company_at && company_at < role_at);
    }

    #[test]
    fn front_history_link_opens_typed_history_and_fails_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/history".to_owned())
            ),
            Entry::Link(Link::History)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/history?tab=history#top".to_owned())
            ),
            Entry::Link(Link::History)
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/front/northstar/co-acme/pos/history".to_owned())
            ),
            Entry::Link(Link::History)
        );
        assert_eq!(Screen::History.key(), "pos-history");
        assert_eq!(Screen::History.label(), "History");
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let history = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/history".to_owned()),
        );
        assert_eq!(
            follow(&nav, &history),
            Some((Screen::History, Some(Link::History)))
        );
        assert_eq!(follow(&history, &history), None);
        assert_eq!(follow(&history, &nav), Some((Screen::Home, None)));
        for route in [
            "/front/other/co-acme/pos/history",
            "/front//co-acme/pos/history",
            "/front/acme//pos/history",
            "/front/acme/co acme/pos/history",
            "/front/acme/co%2Facme/pos/history",
            "/front/%61cme/co-acme/pos/history",
            "/front/acme/../pos/history",
            "/front/acme/a..b/pos/history",
            "/front/acme/co-acme/pms/history",
            "/front/acme/co-acme/erp/history",
            "/front/acme/co-acme/POS/history",
            "/front/acme/co-acme/%70os/history",
            "/front/acme/co-acme/pos/history/",
            "/front/acme/co-acme/pos/histor%79",
            "/front/acme/co-acme/pos/%68istory",
            "/front/acme/co-acme/pos/HISTORY",
            "/front/acme/co-acme/pos/History",
            "/front/acme/co-acme/pos/history/overview",
            "/front/acme/co-acme/pos/history/receipts/r-1/overview",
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
                Some(format!("/front/acme/{}/pos/history", "x".repeat(101)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pos/history".to_owned())),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/other/co-acme/pos/history".to_owned()),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(
            follow(&rejected, &history),
            Some((Screen::History, Some(Link::History)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_history(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("parts.get(5) == Some(&\"history\")"));
        assert!(production.contains("Link::History => Screen::History"));
        assert!(production.contains("Entry::Link(Link::History) => Screen::History"));
        assert!(production.contains("HistoryList(port.0, slug)"));
    }

    #[test]
    fn front_sale_shifts_notifications_lists_open_typed_screens_and_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/sale".to_owned())
            ),
            Entry::Link(Link::Sales)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/sale?tab=sale#top".to_owned())
            ),
            Entry::Link(Link::Sales)
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/front/northstar/co-acme/pos/sale".to_owned())
            ),
            Entry::Link(Link::Sales)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/shifts".to_owned())
            ),
            Entry::Link(Link::Shifts)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/shifts?tab=shifts#top".to_owned())
            ),
            Entry::Link(Link::Shifts)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/front/acme/co-acme/pos/notifications".to_owned())
            ),
            Entry::Link(Link::Notifications)
        );
        assert_eq!(Screen::Sales.key(), "pos-sales");
        assert_eq!(Screen::Sales.label(), "Sales");
        assert_eq!(Screen::Shifts.key(), "pos-shifts");
        assert_eq!(Screen::Shifts.label(), "Shifts");
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let sales = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/sale".to_owned()),
        );
        assert_eq!(
            follow(&nav, &sales),
            Some((Screen::Sales, Some(Link::Sales)))
        );
        assert_eq!(follow(&sales, &sales), None);
        let shifts = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/shifts".to_owned()),
        );
        assert_eq!(
            follow(&sales, &shifts),
            Some((Screen::Shifts, Some(Link::Shifts)))
        );
        let notes = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/notifications".to_owned()),
        );
        assert_eq!(
            follow(&shifts, &notes),
            Some((Screen::Notifications, Some(Link::Notifications)))
        );
        for route in [
            "/front/other/co-acme/pos/sale",
            "/front//co-acme/pos/sale",
            "/front/acme//pos/sale",
            "/front/acme/co acme/pos/sale",
            "/front/acme/co%2Facme/pos/sale",
            "/front/%61cme/co-acme/pos/sale",
            "/front/acme/../pos/sale",
            "/front/acme/a..b/pos/sale",
            "/front/acme/co-acme/pms/sale",
            "/front/acme/co-acme/erp/sale",
            "/front/acme/co-acme/POS/sale",
            "/front/acme/co-acme/%70os/sale",
            "/front/acme/co-acme//sale",
            "/front/acme/co-acme/pos/sale/",
            "/front/acme/co-acme/pos/sale/s-1",
            "/front/acme/co-acme/pos/sa%6ce",
            "/front/acme/co-acme/pos/SALE",
            "/front/acme/co-acme/pos/Sale",
            "/front/other/co-acme/pos/shifts",
            "/front/acme/co-acme/pms/shifts",
            "/front/acme/co-acme/POS/shifts",
            "/front/acme/co-acme/%70os/shifts",
            "/front/acme/co-acme/pos/shifts/",
            "/front/acme/co-acme/pos/shift%73",
            "/front/acme/co-acme/pos/SHIFTS",
            "/front/other/co-acme/pos/notifications",
            "/front/acme/co-acme/erp/notifications",
            "/front/acme/co-acme/POS/notifications",
            "/front/acme/co-acme/%70os/notifications",
            "/front/acme/co-acme/pos/notifications/",
            "/front/acme/co-acme/pos/notifications/extra",
            "/front/acme/co-acme/pos/notification%73",
            "/front/acme/co-acme/pos/NOTIFICATIONS",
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
                Some(format!("/front/acme/{}/pos/sale", "x".repeat(101)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pos/sale".to_owned())),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/sale".to_owned()),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(
            follow(&rejected, &sales),
            Some((Screen::Sales, Some(Link::Sales)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_front_list(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("Link::Sales => Screen::Sales"));
        assert!(production.contains("Link::Shifts => Screen::Shifts"));
        assert!(production.contains("Entry::Link(Link::Sales) => Screen::Sales"));
        assert!(production.contains("Entry::Link(Link::Shifts) => Screen::Shifts"));
        assert!(production.contains("SalesView { port: view.clone(), slug: slug.clone() }"));
        assert!(production.contains("ShiftsView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn front_branch_department_shifts_list_opens_typed_shifts_and_fails_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for route in [
            "/front/acme/co-acme/pos/branches/main/departments/operations/shifts",
            "/front/acme/co-acme/pos/branches/main/departments/operations/shifts?tab=shifts#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Link(Link::Shifts),
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/front/northstar/co-acme/pos/branches/main/departments/operations/shifts"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Shifts)
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let shifts = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/shifts"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&nav, &shifts),
            Some((Screen::Shifts, Some(Link::Shifts)))
        );
        assert_eq!(follow(&shifts, &shifts), None);
        for route in [
            "/front/other/co-acme/pos/branches/main/departments/operations/shifts",
            "/front/acme/co-acme/pms/branches/main/departments/operations/shifts",
            "/front/acme/co-acme/erp/branches/main/departments/operations/shifts",
            "/front/acme/co-acme/POS/branches/main/departments/operations/shifts",
            "/front/acme/co-acme/%70os/branches/main/departments/operations/shifts",
            "/front/acme/a..b/pos/branches/main/departments/operations/shifts",
            "/front/acme/co-acme/pos/branches/a..b/departments/operations/shifts",
            "/front/acme/co-acme/pos/branches/../departments/operations/shifts",
            "/front/acme/co-acme/pos/branches/has space/departments/operations/shifts",
            "/front/acme/co-acme/pos/branches/main/departments/a..b/shifts",
            "/front/acme/co-acme/pos/branches/main/departments/has space/shifts",
            "/front/acme/co-acme/pos/%62ranches/main/departments/operations/shifts",
            "/front/acme/co-acme/pos/branches/main/department%73/operations/shifts",
            "/front/acme/co-acme/pos/branches/main/departments/operations/shift%73",
            "/front/acme/co-acme/pos/branches/main/departments/operations/SHIFTS",
            "/front/acme/co-acme/pos/branches/main/departments/operations/shifts/",
            "/front/acme/co-acme/pos/branches/main/departments/operations/shifts/extra",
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
                    "/front/acme/{}/pos/branches/main/departments/operations/shifts",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pos/branches/main/departments/operations/shifts".to_owned())
            ),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/operations/shifts".to_owned()),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(
            follow(&rejected, &shifts),
            Some((Screen::Shifts, Some(Link::Shifts)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_branch_department_shifts(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("entry_for_branch_department_shifts(path, slug)"));
        assert!(production.contains("Link::Shifts => Screen::Shifts"));
        assert!(production.contains("ShiftsView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn front_branch_department_sale_list_opens_typed_sales_and_fails_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for route in [
            "/front/acme/co-acme/pos/branches/main/departments/operations/sale",
            "/front/acme/co-acme/pos/branches/main/departments/operations/sale?tab=sale#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Link(Link::Sales),
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/front/northstar/co-acme/pos/branches/main/departments/operations/sale"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Sales)
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let sales = entry_for(
            "acme",
            Some(
                "/front/acme/co-acme/pos/branches/main/departments/operations/sale"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&nav, &sales),
            Some((Screen::Sales, Some(Link::Sales)))
        );
        assert_eq!(follow(&sales, &sales), None);
        for route in [
            "/front/other/co-acme/pos/branches/main/departments/operations/sale",
            "/front/acme/co-acme/pms/branches/main/departments/operations/sale",
            "/front/acme/co-acme/erp/branches/main/departments/operations/sale",
            "/front/acme/co-acme/POS/branches/main/departments/operations/sale",
            "/front/acme/co-acme/%70os/branches/main/departments/operations/sale",
            "/front/acme/a..b/pos/branches/main/departments/operations/sale",
            "/front/acme/co-acme/pos/branches/a..b/departments/operations/sale",
            "/front/acme/co-acme/pos/branches/../departments/operations/sale",
            "/front/acme/co-acme/pos/branches/has space/departments/operations/sale",
            "/front/acme/co-acme/pos/branches/main/departments/a..b/sale",
            "/front/acme/co-acme/pos/branches/main/departments/has space/sale",
            "/front/acme/co-acme/pos/%62ranches/main/departments/operations/sale",
            "/front/acme/co-acme/pos/branches/main/department%73/operations/sale",
            "/front/acme/co-acme/pos/branches/main/departments/operations/sal%65",
            "/front/acme/co-acme/pos/branches/main/departments/operations/SALE",
            "/front/acme/co-acme/pos/branches/main/departments/operations/sale/",
            "/front/acme/co-acme/pos/branches/main/departments/operations/sale/extra",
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
                    "/front/acme/{}/pos/branches/main/departments/operations/sale",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pos/branches/main/departments/operations/sale".to_owned())
            ),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/departments/operations/sale".to_owned()),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(
            follow(&rejected, &sales),
            Some((Screen::Sales, Some(Link::Sales)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_branch_department_sale(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("entry_for_branch_department_sale(path, slug)"));
        assert!(production.contains("Link::Sales => Screen::Sales"));
        assert!(production.contains("SalesView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn front_department_sale_list_opens_typed_sales_and_fails_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for route in [
            "/front/acme/co-acme/pos/departments/operations/sale",
            "/front/acme/co-acme/pos/departments/operations/sale?tab=sale#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Link(Link::Sales),
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/front/northstar/co-acme/pos/departments/operations/sale".to_owned())
            ),
            Entry::Link(Link::Sales)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/front/acme/co-acme/pos/departments/operations/sale/receipts/r-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::FrontDesk(
                "pos_sale".to_owned(),
                "r-1".to_owned(),
                "overview".to_owned()
            ))
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let sales = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/departments/operations/sale".to_owned()),
        );
        assert_eq!(
            follow(&nav, &sales),
            Some((Screen::Sales, Some(Link::Sales)))
        );
        assert_eq!(follow(&sales, &sales), None);
        for route in [
            "/front/other/co-acme/pos/departments/operations/sale",
            "/front/acme/co-acme/pms/departments/operations/sale",
            "/front/acme/co-acme/erp/departments/operations/sale",
            "/front/acme/co-acme/POS/departments/operations/sale",
            "/front/acme/co-acme/%70os/departments/operations/sale",
            "/front/acme/a..b/pos/departments/operations/sale",
            "/front/acme/co-acme/pos/departments/a..b/sale",
            "/front/acme/co-acme/pos/departments/has space/sale",
            "/front/acme/co-acme/pos/%64epartments/operations/sale",
            "/front/acme/co-acme/pos/department%73/operations/sale",
            "/front/acme/co-acme/pos/departments/operations/sal%65",
            "/front/acme/co-acme/pos/departments/operations/SALE",
            "/front/acme/co-acme/pos/departments/operations/sale/",
            "/front/acme/co-acme/pos/departments/operations/sale/extra",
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
                    "/front/acme/{}/pos/departments/operations/sale",
                    "x".repeat(101)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/front//co-acme/pos/departments/operations/sale".to_owned())
            ),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/departments/operations/sale".to_owned()),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(
            follow(&rejected, &sales),
            Some((Screen::Sales, Some(Link::Sales)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_department_sale(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("entry_for_department_sale(path, slug)"));
        assert!(production.contains("fn entry_for_branch_department_sale(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("Link::Sales => Screen::Sales"));
        assert!(production.contains("SalesView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn front_branch_and_department_scope_lists_open_typed_links_and_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for (route, want) in [
            (
                "/front/acme/co-acme/pos/departments/operations/shifts",
                Entry::Link(Link::Shifts),
            ),
            (
                "/front/acme/co-acme/pos/branches/main/sale",
                Entry::Link(Link::Sales),
            ),
            (
                "/front/acme/co-acme/pos/branches/main/shifts",
                Entry::Link(Link::Shifts),
            ),
            (
                "/front/acme/co-acme/pos/departments/operations/shifts?tab=shifts#top",
                Entry::Link(Link::Shifts),
            ),
            (
                "/front/acme/co-acme/pos/branches/main/sale?tab=sale#top",
                Entry::Link(Link::Sales),
            ),
            (
                "/front/acme/co-acme/pos/departments/operations/shifts/receipts/r-1/overview",
                Entry::Link(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned(),
                )),
            ),
            (
                "/front/acme/co-acme/pos/branches/main/sale/receipts/r-1/overview",
                Entry::Link(Link::FrontDesk(
                    "pos_sale".to_owned(),
                    "r-1".to_owned(),
                    "overview".to_owned(),
                )),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), want, "{route}");
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/front/northstar/co-acme/pos/branches/main/shifts".to_owned())
            ),
            Entry::Link(Link::Shifts)
        );
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let shifts = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/departments/operations/shifts".to_owned()),
        );
        assert_eq!(
            follow(&nav, &shifts),
            Some((Screen::Shifts, Some(Link::Shifts)))
        );
        assert_eq!(follow(&shifts, &shifts), None);
        for route in [
            "/front/other/co-acme/pos/departments/operations/shifts",
            "/front/acme/co-acme/pms/departments/operations/shifts",
            "/front/acme/co-acme/erp/departments/operations/shifts",
            "/front/acme/co-acme/POS/departments/operations/shifts",
            "/front/acme/co-acme/%70os/departments/operations/shifts",
            "/front/acme/a..b/pos/departments/operations/shifts",
            "/front/acme/co-acme/pos/departments/a..b/shifts",
            "/front/acme/co-acme/pos/departments/has space/shifts",
            "/front/acme/co-acme/pos/%64epartments/operations/shifts",
            "/front/acme/co-acme/pos/departments/operations/shift%73",
            "/front/acme/co-acme/pos/departments/operations/SHIFTS",
            "/front/acme/co-acme/pos/departments/operations/shifts/",
            "/front/acme/co-acme/pos/departments/operations/shifts/extra",
            "/front/other/co-acme/pos/branches/main/sale",
            "/front/acme/co-acme/pms/branches/main/sale",
            "/front/acme/co-acme/erp/branches/main/shifts",
            "/front/acme/co-acme/POS/branches/main/shifts",
            "/front/acme/co-acme/%70os/branches/main/sale",
            "/front/acme/co-acme/pos/branches/a..b/sale",
            "/front/acme/co-acme/pos/branches/has space/shifts",
            "/front/acme/co-acme/pos/%62ranches/main/shifts",
            "/front/acme/co-acme/pos/branches/main/sal%65",
            "/front/acme/co-acme/pos/branches/main/SALE",
            "/front/acme/co-acme/pos/branches/main/shifts/",
            "/front/acme/co-acme/pos/branches/main/sale/extra",
            "/front/acme/co-acme/pms/branches/main/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/departments/operations/sale/receipts/r-1/overview",
            "/front/acme/co-acme/pms/branches/main/departments/operations/sale/receipts/r-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/branches/main/sale".to_owned()),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(
            follow(&rejected, &shifts),
            Some((Screen::Shifts, Some(Link::Shifts)))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_department_shifts(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("entry_for_department_shifts(path, slug)"));
        assert!(production.contains("fn entry_for_branch_sale(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("entry_for_branch_sale(path, slug)"));
        assert!(production.contains("fn entry_for_branch_shifts(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("entry_for_branch_shifts(path, slug)"));
        assert!(production.contains("Link::Shifts => Screen::Shifts"));
        assert!(production.contains("SalesView { port: view.clone(), slug: slug.clone() }"));
        assert!(production.contains("ShiftsView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn front_pms_owned_lists_stay_nav_and_pos_claims_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for seg in [
            "front-desk",
            "guest-accounts",
            "housekeeping",
            "night-audit",
            "notifications",
            "reservations",
            "today",
        ] {
            let route = format!("/front/acme/co-acme/pms/{seg}");
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{seg}");
            let route = format!("/front/acme/co-acme/pms/{seg}?tab=open#top");
            assert_eq!(entry_for("acme", Some(route)), Entry::Nav, "{seg}");
            let route = format!("/front/northstar/co-acme/pms/{seg}");
            assert_eq!(
                entry_for("northstar", Some(route)),
                Entry::Nav,
                "{seg}"
            );
        }
        let nav = entry_for("acme", Some("/pos/acme".to_owned()));
        let owned = entry_for(
            "acme",
            Some("/front/acme/co-acme/pms/front-desk".to_owned()),
        );
        assert_eq!(follow(&nav, &owned), None);
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        assert_eq!(follow(&sale, &owned), Some((Screen::Home, None)));
        for seg in [
            "front-desk",
            "guest-accounts",
            "housekeeping",
            "night-audit",
            "reservations",
            "today",
        ] {
            let route = format!("/front/acme/co-acme/pos/{seg}");
            assert_eq!(
                entry_for("acme", Some(route)),
                Entry::Unavailable,
                "{seg}"
            );
        }
        for route in [
            "/front/other/co-acme/pms/front-desk",
            "/front//co-acme/pms/front-desk",
            "/front/acme//pms/front-desk",
            "/front/acme/co acme/pms/front-desk",
            "/front/acme/co%2Facme/pms/front-desk",
            "/front/%61cme/co-acme/pms/front-desk",
            "/front/acme/../pms/front-desk",
            "/front/acme/a..b/pms/front-desk",
            "/front/acme/co-acme/erp/front-desk",
            "/front/acme/co-acme/PMS/front-desk",
            "/front/acme/co-acme/%70ms/front-desk",
            "/front/acme/co-acme//front-desk",
            "/front/acme/co-acme/pms/front-desk/",
            "/front/acme/co-acme/pms/front-desk/extra",
            "/front/acme/co-acme/pms/front%2ddesk",
            "/front/acme/co-acme/pms/FRONT-DESK",
            "/front/acme/co-acme/pms/guest-accounts/",
            "/front/acme/co-acme/pms/guest%2daccounts",
            "/front/acme/co-acme/pms/GUEST-ACCOUNTS",
            "/front/acme/co-acme/pms/housekeeping/",
            "/front/acme/co-acme/pms/%68ousekeeping",
            "/front/acme/co-acme/pms/HOUSEKEEPING",
            "/front/acme/co-acme/pms/night-audit/",
            "/front/acme/co-acme/pms/night%2daudit",
            "/front/acme/co-acme/pms/NIGHT-AUDIT",
            "/front/acme/co-acme/pms/reservations/",
            "/front/acme/co-acme/pms/reservation%73",
            "/front/acme/co-acme/pms/RESERVATIONS",
            "/front/acme/co-acme/pms/today/",
            "/front/acme/co-acme/pms/toda%79",
            "/front/acme/co-acme/pms/TODAY",
            "/front/acme/co-acme/pms/notifications/",
            "/front/acme/co-acme/pms/NOTIFICATIONS",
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
                Some(format!("/front/acme/{}/pms/today", "x".repeat(101)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/front//co-acme/pms/today".to_owned())),
            Entry::Unavailable
        );
        let rejected = entry_for(
            "acme",
            Some("/front/acme/co-acme/pos/today".to_owned()),
        );
        assert_eq!(follow(&nav, &rejected), None);
        assert_eq!(follow(&rejected, &owned), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn entry_for_front_list(path: &str, slug: &str) -> Entry"));
        assert!(production.contains("(\"pms\", \"notifications\") => Entry::Nav"));
        assert!(production.contains("\"pms\",\n            \"front-desk\""));
    }

    #[test]
    fn front_access_login_link_is_the_anonymous_entry_and_variants_fail_closed() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for slug in ["acme", "northstar", ""] {
            for raw in [
                "/front-access/login",
                "/front-access/login?next=%2Fhome",
                "/front-access/login?next=%2Fhome&reason=expired#top",
            ] {
                assert_eq!(
                    entry_for(slug, Some(raw.to_owned())),
                    Entry::Nav,
                    "{slug} {raw}"
                );
            }
        }
        let login = entry_for("acme", Some("/front-access/login".to_owned()));
        let sale = entry_for("acme", Some("/pos/acme/sale/s-1".to_owned()));
        assert_eq!(follow(&sale, &login), Some((Screen::Home, None)));
        assert_eq!(follow(&login, &login), None);
        for route in [
            "/front-access/login/",
            "/front-access/login/extra",
            "/front-access/loginx",
            "/front-access/log%zzin",
            "/front-access/%6cogin",
            "/front-access/lo%67in",
            "/front-access/LOGIN",
            "/front-access/Login",
            "/FRONT-ACCESS/login",
            "/Front-Access/Login",
            "/%66ront-access/login",
            "/front%2daccess/login",
            "/front-access%2flogin",
            "/front-access%2flogin/",
            "/front-access//login",
            "/front-access/login%2fextra",
            "/front-access/login%20",
            "/front-access/login ",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        let rejected = entry_for("acme", Some("/front-access/login/extra".to_owned()));
        assert_eq!(follow(&login, &rejected), None);
        assert_eq!(follow(&rejected, &login), Some((Screen::Home, None)));
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn front_access_login_claim(path: &str) -> bool"));
        assert!(production.contains("fn entry_for_front_access_login(path: &str) -> Entry"));
        assert!(production.contains("path == \"/front-access/login\""));
    }

    #[test]
    fn launch_continues_once_to_the_scoped_pos_target_and_denies_cross_holding() {
        let raw = "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fs-1";
        let launched = entry_for("acme", Some(raw.to_owned()));
        assert_eq!(
            continued_entry("acme", launched.clone(), "co-acme"),
            Entry::Link(Link::Sale("s-1".to_owned()))
        );
        assert_eq!(
            continued_entry("acme", launched, "co-other"),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/pos/acme/sale/s-1".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            continued_entry(
                "acme",
                entry_for(
                    "acme",
                    Some(
                        "/launch?companyId=co-acme&next=%2Ffront%2Facme%2Fco-acme%2Fpos%2Fsale"
                            .to_owned()
                    )
                ),
                "co-acme"
            ),
            Entry::Link(Link::Sales)
        );
        assert_eq!(
            continued_entry(
                "acme",
                entry_for(
                    "acme",
                    Some(
                        "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fpos%2Freports"
                            .to_owned()
                    )
                ),
                "co-acme"
            ),
            Entry::Link(Link::Reports)
        );
        assert_eq!(
            continued_entry(
                "acme",
                entry_for(
                    "acme",
                    Some(
                        "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fs-1&next=%2Fpos%2Fother%2Fsale%2Fs-9"
                            .to_owned()
                    )
                ),
                "co-acme"
            ),
            Entry::Link(Link::Sale("s-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fs-1&notice=access-changed"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Launch(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/pos/acme/sale/s-1".to_owned(),
                changed: true,
            }))
        );
        for route in [
            "/launch",
            "/launch?companyId=co-acme",
            "/launch?next=%2Fpos%2Facme%2Fsale%2Fs-1",
            "/launch?companyId=co-acme&next=%2Fpos%2Fother%2Fsale%2Fs-1",
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fpos%2Facme",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fpos%2Facme",
            "/launch?companyId=co-acme&next=%2Flaunch%3FcompanyId%3Dco-acme",
            "/launch/extra?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fs-1",
            "/launch?companyId=co%20acme&next=%2Fpos%2Facme%2Fsale%2Fs-1",
            "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fs%zz",
            "/launch?companyId=co-acme&next=%2Fevil%2Facme%2Fsale%2Fs-1",
            "/launch?companyId=co-acme&next=%2Ffront%2Fother%2Fco-acme%2Fpos%2Fsale",
            "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fs-1%3Ftoken%3Dsecret",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fpos%2Freports%3Ftoken%3Dsecret",
            "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fs-1%3F%2574oken%3Dsecret",
            "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fchoose-work-role",
            "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2F..",
            "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2F%252e%252e",
            "/launch?companyId=co-acme&next=%2Fpos%252facme%252fsale%252fs-1",
            "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fs-1%5Cx",
            "/launch?companyId=co-acme&next=%2Fpos%2Facme%2Fsale%2Fs-1%3Fnext%3D%2Fpos%2Fother%2Fsale%2Fs-9",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%3Fnext%3D%2Flaunch",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("", Some(raw.to_owned())),
            Entry::Unavailable
        );
        let denied = entry_for(
            "acme",
            Some("/launch?companyId=co-acme&next=%2Fpos%2Fother%2Fsale%2Fs-1".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &denied), None);
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn launch_entry_for(slug: &str, query: Option<&str>) -> Entry"));
        assert!(production.contains("fn launch_params(query: &str) -> Option<(String, String, bool)>"));
        assert!(production.contains("fn launch_next_ok(slug: &str, value: &str, depth: usize) -> bool"));
        assert!(production.contains("fn continued_entry(slug: &str, entry: Entry, company: &str) -> Entry"));
        assert!(production.contains("path == \"/launch\""));
    }

    #[test]
    fn front_brand_asset_paths_fail_closed_without_a_home_fallback() {
        for route in [
            "/front-access/icon/192",
            "/front-access/icon/512",
            "/front-access/icon/999",
            "/front-access/icon",
            "/front-access/manifest.webmanifest",
            "/front-access/manifest.webmanifest/extra",
            "/front-access/ICON/192",
            "/front-access/%69con/192",
            "/front/acme/co-acme/pos/icon/192",
            "/front/acme/co-acme/pos/icon/512",
            "/front/acme/co-acme/pos/icon/999",
            "/front/acme/co-acme/pos/apple-icon.png",
            "/front/acme/co-acme/pos/logo",
            "/front/acme/co-acme/pos/manifest.webmanifest",
            "/front/acme/co-acme/pms/icon/192",
            "/front/other/co-acme/pos/logo",
            "/front/acme/co-acme/pos/%6cogo",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/front-access".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/front-access/login".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/front/acme/co-acme/pos/sale".to_owned())),
            Entry::Link(Link::Sales)
        );
        let denied = entry_for("acme", Some("/front/acme/co-acme/pos/logo".to_owned()));
        assert_eq!(follow(&Entry::Nav, &denied), None);
        assert_eq!(
            follow(&denied, &Entry::Nav),
            Some((Screen::Home, None))
        );
        let source = include_str!("pos.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn front_asset_claim(path: &str) -> bool"));
        assert!(production.contains("\"apple-icon.png\""));
        assert!(production.contains("\"manifest.webmanifest\""));
    }
}
