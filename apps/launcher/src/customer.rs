use std::sync::Arc;

use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap,
    current_option, go, landing_path, launch_path, pick_still_valid, role_query, roles_revoked,
    select_and_store_validated, visible_options,
};
use dioxus::prelude::*;
use erpx_client::Transport as _;
use erpx_customer_product_ui::{
    BookingPanel, BookingPort, CustomerDuplicates, CustomerHomeWithPorts, CustomerList,
    CustomerNotes, CustomerPort, CustomerPublicRoute, CustomerRecord, CustomerRouteUnavailable,
    DocList, DocRecord, DupReview, HomePorts, HttpBookingPort, HttpCustomerPort,
    HttpLegalPortalPort, HttpPublicFormPort, LegalEnrollForm, LegalPortalHome,
    LegalPortalHomePreselected, LegalPortalPort, PortalEnrollForm, PortalEnrollPort,
    PublicCustomerForm, PublicFormConfig, PublicFormPort, PublicRoute, PublicRouteError,
    TicketCreate, TicketList, TicketPort, TicketRecord,
};
use erpx_legal_portal_product_ui::LegalPortalEntry;
use erpx_portal_product_ui::{
    HttpPortalPort, PortalHome, PortalPort, TicketList as PortalTicketList,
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

#[derive(Clone)]
struct HomePortal(Arc<dyn PortalPort>);

impl PartialEq for HomePortal {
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
            Screen::Home | Screen::Documents | Screen::Document | Screen::Tickets | Screen::Ticket
        )
    }
}

fn lookup_ready(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed.chars().count() <= 200 && !trimmed.chars().any(char::is_control)
}

fn token_ready(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed.chars().count() <= 8000 && !trimmed.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Public(PublicRoute),
    PortalHome(String),
    Notes(String),
    Duplicate(String),
    RoleChoice(RoleEntry),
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

fn ticket_fragment_binding(fragment: &str) -> Option<String> {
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
    Some(decoded_segment(candidate))
}

fn ticket_fragment_cleaned(before: &str, binding: &str) -> String {
    format!("{before}?ticket={}", erpx_client::wire::escape(binding))
}

pub(crate) fn ticket_entry_path(path: &str) -> bool {
    let stripped = strip_base(path);
    if matches!(
        PublicRoute::parse(stripped),
        Ok(PublicRoute::TicketList { .. })
    ) {
        return true;
    }
    let Some((before, fragment)) = stripped.split_once('#') else {
        return false;
    };
    if before.contains('?') {
        return false;
    }
    let Some(binding) = ticket_fragment_binding(fragment) else {
        return false;
    };
    matches!(
        PublicRoute::parse(&ticket_fragment_cleaned(before, &binding)),
        Ok(PublicRoute::TicketList { .. })
    )
}

pub(crate) fn launch_entry_path(path: &str) -> bool {
    strip_base(path) == "/public/launch"
}

pub(crate) fn customer_notes_entry_path(path: &str) -> bool {
    matches!(
        notes_deep_link(None, strip_base(path)),
        Some(Entry::Notes(_))
    )
}

pub(crate) fn customer_duplicate_entry_path(path: &str) -> bool {
    matches!(
        duplicate_deep_link(None, strip_base(path)),
        Some(Entry::Duplicate(_))
    )
}

pub(crate) fn customer_entry_path(path: &str) -> bool {
    let stripped = strip_base(path);
    if customer_notes_entry_path(stripped) {
        return true;
    }
    if customer_duplicate_entry_path(stripped) {
        return true;
    }
    if staff_role_entry_path(stripped) || staff_launch_entry_path(stripped) {
        return true;
    }
    if matches!(
        PublicRoute::parse(stripped),
        Ok(
            PublicRoute::PortalEnroll { .. }
                | PublicRoute::LegalEnroll { .. }
                | PublicRoute::LegalPortal { .. }
                | PublicRoute::LegalContinue { .. }
        )
    ) {
        return true;
    }
    let path_only = stripped.split(['?', '#']).next().unwrap_or_default();
    let segments: Vec<String> = path_only
        .strip_prefix('/')
        .unwrap_or(path_only)
        .split('/')
        .map(decoded_segment)
        .collect();
    matches!(segments.as_slice(), [root, slug] if root == "customer-portal" && erpx_client::slug(slug) && slug != "enroll")
}

fn legal_portal_entry_key(raw: Option<&str>) -> Option<Option<String>> {
    let path = strip_base(raw?).split(['?', '#']).next().unwrap_or_default();
    let segments: Vec<String> = path
        .strip_prefix('/')
        .unwrap_or(path)
        .split('/')
        .map(decoded_segment)
        .collect();
    match segments.as_slice() {
        [root] if root == "legal-portal" => Some(Some("legal-portal".to_owned())),
        [root, ..] if root == "legal-portal" => Some(None),
        _ => None,
    }
}

fn decoded_segment(segment: &str) -> String {
    fn hex_value(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (
                hex_value(bytes[index + 1]),
                hex_value(bytes[index + 2]),
            ) {
                out.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| segment.to_owned())
}

fn unknown_under_public_root(slug: &str, stripped: &str) -> bool {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    let segments: Vec<String> = path
        .strip_prefix('/')
        .unwrap_or(path)
        .split('/')
        .map(decoded_segment)
        .collect();
    match segments.first().map(String::as_str) {
        Some("forms" | "book" | "legal-portal") => true,
        Some("customer-portal") => {
            !(segments.len() == 2 && !slug.is_empty() && segments[1] == slug)
        }
        _ => false,
    }
}

fn launch_decode(raw: &str) -> Option<String> {
    fn hex_value(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = raw.as_bytes();
    let literal_path = raw.bytes().any(|byte| matches!(byte, b'/' | b'\\'));
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return None;
                }
                let high = hex_value(bytes[index + 1])?;
                let low = hex_value(bytes[index + 2])?;
                let byte = (high << 4) | low;
                if literal_path && matches!(byte, b'/' | b'\\' | b'?' | b'#') {
                    return None;
                }
                out.push(byte);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    if out.iter().any(|byte| *byte <= 0x1f || *byte == 0x7f) {
        return None;
    }
    String::from_utf8(out).ok()
}

fn is_js_space(ch: char) -> bool {
    matches!(
        ch,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}'
            | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}'
            | '\u{3000}' | '\u{feff}'
    )
}

fn launch_entry(permitted: &str, stripped: &str) -> Option<Entry> {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    let first = path.trim_start_matches('/').split('/').next().unwrap_or_default();
    if !decoded_segment(first).eq_ignore_ascii_case("public") {
        return None;
    }
    if path != "/public/launch" || stripped.contains('#') {
        return Some(Entry::Unavailable);
    }
    let Some(query_raw) = stripped.split_once('?').map(|(_, query)| query) else {
        return Some(Entry::Unavailable);
    };
    let mut pairs = query_raw.split('&');
    let (Some(pair), None) = (pairs.next(), pairs.next()) else {
        return Some(Entry::Unavailable);
    };
    let Some((key, value)) = pair.split_once('=') else {
        return Some(Entry::Unavailable);
    };
    if launch_decode(key).as_deref() != Some("next") {
        return Some(Entry::Unavailable);
    }
    let Some(next) = launch_decode(value) else {
        return Some(Entry::Unavailable);
    };
    if next.is_empty()
        || next.encode_utf16().count() > 2000
        || !next.starts_with('/')
        || next.starts_with("//")
        || next.contains('\\')
        || next.chars().any(is_js_space)
    {
        return Some(Entry::Unavailable);
    }
    let (head, fragment) = match next.split_once('#') {
        Some((head, fragment)) => (head, Some(fragment)),
        None => (next.as_str(), None),
    };
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    if query.is_some_and(|value| value.contains('?')) {
        return Some(Entry::Unavailable);
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    if let Some(query) = query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = match pair.split_once('=') {
                Some(pair) => pair,
                None => (pair, ""),
            };
            let Some(key) = launch_decode(key) else {
                return Some(Entry::Unavailable);
            };
            if ["code", "state", "token", "session_token", "_rsc"]
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(&key))
            {
                return Some(Entry::Unavailable);
            }
            if launch_decode(value).is_none() {
                return Some(Entry::Unavailable);
            }
            pairs.push((key, value.to_owned()));
        }
    }
    let segments: Vec<String> = path
        .strip_prefix('/')
        .unwrap_or(path)
        .split('/')
        .map(decoded_segment)
        .collect();
    let cleaned = match segments.as_slice() {
        [root, _] if root == "customer-portal" => path.to_owned(),
        [root, _, leaf] if root == "customer-portal" && leaf == "tickets" => {
            let mut bound: Option<String> = None;
            for (key, value) in &pairs {
                if key == "ticket" || key == "binding" {
                    if bound.is_some() {
                        return Some(Entry::Unavailable);
                    }
                    bound = Some(value.clone());
                }
            }
            let fragment_binding = fragment.and_then(|value| ticket_fragment_binding(value));
            if fragment.is_some_and(|value| value.starts_with("support-ticket-"))
                && fragment_binding.is_none()
            {
                return Some(Entry::Unavailable);
            }
            match (bound, fragment_binding) {
                (Some(_), Some(_)) => return Some(Entry::Unavailable),
                (None, Some(value)) => ticket_fragment_cleaned(path, &value),
                (Some(value), None) if !value.is_empty() => format!("{path}?ticket={value}"),
                (Some(_), None) => return Some(Entry::Unavailable),
                (None, None) => path.to_owned(),
            }
        }
        [root, slug] if root == "legal-portal" && slug != "enroll" && slug != "continue" => {
            let mut share: Option<String> = None;
            for (key, value) in &pairs {
                if key == "share" {
                    if share.is_some() {
                        return Some(Entry::Unavailable);
                    }
                    share = Some(value.clone());
                }
            }
            match share {
                Some(value) if !value.is_empty() => format!("{path}?share={value}"),
                Some(_) => return Some(Entry::Unavailable),
                None => path.to_owned(),
            }
        }
        _ => match query {
            Some(value) if !value.is_empty() => format!("{path}?{value}"),
            _ => path.to_owned(),
        },
    };
    if let Some(entry) = portal_home_entry(permitted, &cleaned) {
        return Some(entry);
    }
    match PublicRoute::parse(&cleaned) {
        Ok(route)
            if route.scoped_to(permitted)
                && matches!(
                    &route,
                    PublicRoute::TicketList { .. } | PublicRoute::LegalPortal { .. }
                ) =>
        {
            Some(Entry::Public(route))
        }
        _ => Some(Entry::Unavailable),
    }
}

fn portal_home_slug(permitted: &str, requested: &str) -> Option<String> {
    if erpx_client::slug(permitted) && erpx_client::slug(requested) && requested == permitted {
        Some(permitted.to_owned())
    } else {
        None
    }
}

fn portal_home_entry(permitted: &str, stripped: &str) -> Option<Entry> {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    let has_suffix = path.len() != stripped.len();
    if stripped.starts_with("//") && path.trim_start_matches('/').starts_with("customer-portal") {
        return Some(Entry::Unavailable);
    }
    let segments: Vec<String> = path
        .strip_prefix('/')
        .unwrap_or(path)
        .split('/')
        .map(decoded_segment)
        .collect();
    if segments.len() != 2 || segments[0] != "customer-portal" {
        return None;
    }
    if has_suffix {
        return Some(Entry::Unavailable);
    }
    match portal_home_slug(permitted, &segments[1]) {
        Some(slug) => Some(Entry::PortalHome(slug)),
        None => Some(Entry::Unavailable),
    }
}

fn ticket_fragment_entry(permitted: &str, stripped: &str) -> Option<Entry> {
    let (before, fragment) = stripped.split_once('#')?;
    if before.contains('?') {
        return None;
    }
    let binding = ticket_fragment_binding(fragment)?;
    Some(match PublicRoute::parse(&ticket_fragment_cleaned(before, &binding)) {
        Ok(route)
            if route.scoped_to(permitted)
                && matches!(route, PublicRoute::TicketList { .. }) =>
        {
            Entry::Public(route)
        }
        _ => Entry::Unavailable,
    })
}

fn notes_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.chars().count() <= 200
        && !matches!(id, "." | "..")
        && !id.chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\'))
}

fn notes_deep_link(permitted: Option<&str>, stripped: &str) -> Option<Entry> {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    let raw_segments: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
    if raw_segments.first() != Some(&"holdings") || raw_segments.len() < 4 {
        return None;
    }
    let segments: Vec<String> = raw_segments.iter().map(|seg| decoded_segment(seg)).collect();
    let slug = &segments[1];
    let mut rest = &segments[2..];
    if rest.first().map(String::as_str) == Some("branches") {
        match rest.get(1) {
            Some(branch) if erpx_client::slug(branch) => rest = &rest[2..],
            _ => return Some(Entry::Unavailable),
        }
        if rest.first().map(String::as_str) == Some("departments") {
            match rest.get(1) {
                Some(department) if erpx_client::slug(department) => rest = &rest[2..],
                _ => return Some(Entry::Unavailable),
            }
        }
    } else if rest.first().map(String::as_str) == Some("departments") {
        match rest.get(1) {
            Some(department) if erpx_client::slug(department) => rest = &rest[2..],
            _ => return Some(Entry::Unavailable),
        }
    }
    if rest.first().map(String::as_str) == Some("@record") {
        rest = &rest[1..];
    }
    if rest.first().map(String::as_str) != Some("customers") {
        return None;
    }
    if rest.len() != 2 {
        return Some(Entry::Unavailable);
    }
    let id = &rest[1];
    if raw_segments.iter().any(|seg| seg.contains('%'))
        || !erpx_client::slug(slug)
        || permitted.is_some_and(|permitted| permitted != slug.as_str())
        || !notes_id_ok(id)
        || stripped.contains('#')
    {
        return Some(Entry::Unavailable);
    }
    if let Some(query) = stripped.split_once('?').map(|(_, query)| query) {
        let mut section = false;
        let mut cursor = false;
        for pair in query.split('&') {
            if let Some(value) = pair.strip_prefix("section=") {
                if section || value != "history" {
                    return Some(Entry::Unavailable);
                }
                section = true;
            } else if let Some(value) = pair.strip_prefix("cursor=") {
                if cursor
                    || !section
                    || value.is_empty()
                    || value.chars().count() > 512
                    || value
                        .chars()
                        .any(|ch| ch.is_control() || ch.is_whitespace())
                {
                    return Some(Entry::Unavailable);
                }
                cursor = true;
            } else {
                return Some(Entry::Unavailable);
            }
        }
        if query.is_empty() {
            return Some(Entry::Unavailable);
        }
    }
    Some(Entry::Notes(id.clone()))
}

fn duplicate_deep_link(permitted: Option<&str>, stripped: &str) -> Option<Entry> {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    let raw_segments: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
    if raw_segments.first() == Some(&"customer-duplicates") {
        if raw_segments.iter().any(|seg| seg.contains('%'))
            || stripped.contains('?')
            || stripped.contains('#')
            || raw_segments.len() != 2
            || !notes_id_ok(raw_segments.get(1).copied().unwrap_or_default())
        {
            return Some(Entry::Unavailable);
        }
        return Some(Entry::Duplicate(raw_segments[1].to_owned()));
    }
    if raw_segments.first() != Some(&"holdings") || raw_segments.len() < 4 {
        return None;
    }
    let segments: Vec<String> = raw_segments.iter().map(|seg| decoded_segment(seg)).collect();
    let slug = &segments[1];
    let mut rest = &segments[2..];
    if rest.first().map(String::as_str) == Some("branches") {
        match rest.get(1) {
            Some(branch) if erpx_client::slug(branch) => rest = &rest[2..],
            _ => return None,
        }
        if rest.first().map(String::as_str) == Some("departments") {
            match rest.get(1) {
                Some(department) if erpx_client::slug(department) => rest = &rest[2..],
                _ => return None,
            }
        }
    } else if rest.first().map(String::as_str) == Some("departments") {
        match rest.get(1) {
            Some(department) if erpx_client::slug(department) => rest = &rest[2..],
            _ => return None,
        }
    }
    if rest.first().map(String::as_str) == Some("@record") {
        rest = &rest[1..];
    }
    if rest.first().map(String::as_str) != Some("customer-duplicates") {
        return None;
    }
    if rest.len() != 2 {
        return Some(Entry::Unavailable);
    }
    let id = &rest[1];
    if raw_segments.iter().any(|seg| seg.contains('%'))
        || !erpx_client::slug(slug)
        || permitted.is_some_and(|permitted| permitted != slug.as_str())
        || !notes_id_ok(id)
        || stripped.contains('?')
        || stripped.contains('#')
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Duplicate(id.clone()))
}

fn launch_company_ok(company: &str) -> bool {
    !company.is_empty()
        && company.len() <= 128
        && company.trim() == company
        && !company
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn holdings_customers_rest(stripped: &str, permitted: Option<&str>) -> Option<Vec<String>> {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    let raw_segments: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
    if raw_segments.first() != Some(&"holdings") || raw_segments.len() < 3 {
        return None;
    }
    if raw_segments.iter().any(|segment| segment.contains('%')) {
        return None;
    }
    let segments: Vec<String> = raw_segments.iter().map(|seg| decoded_segment(seg)).collect();
    let slug = &segments[1];
    if !erpx_client::slug(slug) || permitted.is_some_and(|permitted| permitted != slug.as_str()) {
        return None;
    }
    let mut rest = &segments[2..];
    if rest.first().map(String::as_str) == Some("branches") {
        match rest.get(1) {
            Some(branch) if erpx_client::slug(branch) => rest = &rest[2..],
            _ => return None,
        }
        if rest.first().map(String::as_str) == Some("departments") {
            match rest.get(1) {
                Some(department) if erpx_client::slug(department) => rest = &rest[2..],
                _ => return None,
            }
        }
    } else if rest.first().map(String::as_str) == Some("departments") {
        match rest.get(1) {
            Some(department) if erpx_client::slug(department) => rest = &rest[2..],
            _ => return None,
        }
    }
    if rest.first().map(String::as_str) == Some("@record") {
        rest = &rest[1..];
    }
    Some(rest.to_vec())
}

fn holdings_customers_target(next: &str, permitted: Option<&str>) -> bool {
    let stripped = strip_base(next);
    if matches!(notes_deep_link(permitted, stripped), Some(Entry::Notes(_))) {
        return true;
    }
    if stripped.split('/').nth(1) == Some("holdings")
        && matches!(
            duplicate_deep_link(permitted, stripped),
            Some(Entry::Duplicate(_))
        )
    {
        return true;
    }
    if stripped.contains('?') || stripped.contains('#') {
        return false;
    }
    holdings_customers_rest(stripped, permitted).is_some_and(|rest| rest == ["customers"])
}

fn role_path_slug(stripped: &str) -> Option<Option<String>> {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    let raw_segments: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
    if raw_segments.iter().any(|segment| segment.contains('%')) {
        return None;
    }
    let decoded: Vec<String> = raw_segments.iter().map(|seg| decoded_segment(seg)).collect();
    let segments: Vec<&str> = decoded.iter().map(String::as_str).collect();
    match segments.as_slice() {
        ["choose-work-role"] => Some(None),
        ["holdings", slug, "choose-work-role"] if erpx_client::slug(slug) => {
            Some(Some(slug.to_string()))
        }
        ["holdings", slug, "branches", branch, "choose-work-role"]
            if erpx_client::slug(slug) && erpx_client::slug(branch) =>
        {
            Some(Some(slug.to_string()))
        }
        ["holdings", slug, "departments", department, "choose-work-role"]
            if erpx_client::slug(slug) && erpx_client::slug(department) =>
        {
            Some(Some(slug.to_string()))
        }
        ["holdings", slug, "branches", branch, "departments", department, "choose-work-role"]
            if erpx_client::slug(slug)
                && erpx_client::slug(branch)
                && erpx_client::slug(department) =>
        {
            Some(Some(slug.to_string()))
        }
        _ => None,
    }
}

fn role_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    if !holdings_customers_target(&role.next, Some(slug)) {
        return Entry::Unavailable;
    }
    Entry::RoleChoice(role)
}

fn staff_role_entry(slug: &str, stripped: &str) -> Option<Entry> {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/choose-work-role/") {
        return Some(Entry::Unavailable);
    }
    match role_path_slug(stripped) {
        Some(None) => {
            let query = stripped.split_once('?').map(|(_, query)| query);
            Some(role_entry_for(slug, query))
        }
        Some(Some(found)) => {
            if found != slug {
                return Some(Entry::Unavailable);
            }
            let query = stripped.split_once('?').map(|(_, query)| query);
            Some(role_entry_for(slug, query))
        }
        None => {
            let segments: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
            let scoped_role_extra = matches!(
                segments.as_slice(),
                ["holdings", _, "choose-work-role", ..]
                    | ["holdings", _, "branches", _, "choose-work-role", ..]
                    | ["holdings", _, "departments", _, "choose-work-role", ..]
                    | ["holdings", _, "branches", _, "departments", _, "choose-work-role", ..]
            );
            if scoped_role_extra {
                return Some(Entry::Unavailable);
            }
            None
        }
    }
}

fn staff_role_entry_path(stripped: &str) -> bool {
    match role_path_slug(stripped) {
        Some(Some(_)) => true,
        Some(None) => {
            let Some(query) = stripped.split_once('?').map(|(_, query)| query) else {
                return false;
            };
            role_query(&format!("?{query}"))
                .is_some_and(|role| holdings_customers_target(&role.next, None))
        }
        None => false,
    }
}

fn launch_path_slug(stripped: &str) -> Option<Option<String>> {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    let raw_segments: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
    if raw_segments.iter().any(|segment| segment.contains('%')) {
        return None;
    }
    let decoded: Vec<String> = raw_segments.iter().map(|seg| decoded_segment(seg)).collect();
    let segments: Vec<&str> = decoded.iter().map(String::as_str).collect();
    match segments.as_slice() {
        ["launch"] => Some(None),
        ["holdings", slug, "launch"] if erpx_client::slug(slug) => Some(Some(slug.to_string())),
        ["holdings", slug, "branches", branch, "launch"]
            if erpx_client::slug(slug) && erpx_client::slug(branch) =>
        {
            Some(Some(slug.to_string()))
        }
        ["holdings", slug, "departments", department, "launch"]
            if erpx_client::slug(slug) && erpx_client::slug(department) =>
        {
            Some(Some(slug.to_string()))
        }
        ["holdings", slug, "branches", branch, "departments", department, "launch"]
            if erpx_client::slug(slug)
                && erpx_client::slug(branch)
                && erpx_client::slug(department) =>
        {
            Some(Some(slug.to_string()))
        }
        _ => None,
    }
}

fn staff_launch_params(stripped: &str) -> Option<(String, String)> {
    if stripped.contains('#') || launch_path_slug(stripped).is_none() {
        return None;
    }
    let query = stripped.split_once('?').map(|(_, query)| query)?;
    let mut company: Option<String> = None;
    let mut next: Option<String> = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        let key = launch_decode(key)?;
        let value = launch_decode(value)?;
        match key.as_str() {
            "companyId" if company.is_none() => company = Some(value),
            "next" if next.is_none() => next = Some(value),
            _ => return None,
        }
    }
    let (company, next) = (company?, next?);
    if !launch_company_ok(&company)
        || next.chars().count() > 2000
        || !erpx_ui::valid_return_path(&next)
    {
        return None;
    }
    Some((company, next))
}

fn staff_target_entry(slug: &str, next: &str) -> Option<Entry> {
    let stripped = strip_base(next);
    if let Some(entry) = staff_role_entry(slug, stripped) {
        return Some(entry);
    }
    if let Some(Entry::Notes(id)) = notes_deep_link(Some(slug), stripped) {
        return Some(Entry::Notes(id));
    }
    if stripped.split('/').nth(1) == Some("holdings") {
        if let Some(Entry::Duplicate(id)) = duplicate_deep_link(Some(slug), stripped) {
            return Some(Entry::Duplicate(id));
        }
    }
    if holdings_customers_target(next, Some(slug)) {
        return Some(Entry::Nav);
    }
    None
}

fn staff_launch_entry(slug: &str, stripped: &str) -> Option<Entry> {
    let path = stripped.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/launch/") {
        return Some(Entry::Unavailable);
    }
    match launch_path_slug(stripped) {
        Some(None) => {}
        Some(Some(found)) => {
            if found != slug {
                return Some(Entry::Unavailable);
            }
        }
        None => {
            let segments: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
            let scoped_launch_extra = matches!(
                segments.as_slice(),
                ["holdings", _, "launch", ..]
                    | ["holdings", _, "branches", _, "launch", ..]
                    | ["holdings", _, "departments", _, "launch", ..]
                    | ["holdings", _, "branches", _, "departments", _, "launch", ..]
            );
            if scoped_launch_extra {
                return Some(Entry::Unavailable);
            }
            return None;
        }
    }
    let Some((_, next)) = staff_launch_params(stripped) else {
        return Some(Entry::Unavailable);
    };
    Some(staff_target_entry(slug, &next).unwrap_or(Entry::Unavailable))
}

fn staff_launch_entry_path(stripped: &str) -> bool {
    let Some((_, next)) = staff_launch_params(stripped) else {
        return false;
    };
    let target = strip_base(&next);
    if role_path_slug(target).is_some() {
        return match role_path_slug(target) {
            Some(Some(_)) => true,
            _ => {
                let query = target.split_once('?').map(|(_, query)| query);
                query.is_some_and(|query| {
                    role_query(&format!("?{query}"))
                        .is_some_and(|role| holdings_customers_target(&role.next, None))
                })
            }
        };
    }
    holdings_customers_target(&next, None)
}

fn pending_role_entry(
    entry: &Entry,
    raw: &str,
    opened: Option<&erpx_client::Context>,
    sign_in_required: bool,
    denied: bool,
    selector: Option<&str>,
) -> Option<RoleEntry> {
    match entry {
        Entry::RoleChoice(role) if !denied => opened
            .is_none_or(|context| context.company() == role.company)
            .then(|| role.clone()),
        Entry::Notes(_) | Entry::Duplicate(_) if sign_in_required && !denied => {
            if let Some((company, next)) = staff_launch_params(raw) {
                return Some(RoleEntry {
                    company,
                    next,
                    changed: false,
                });
            }
            selector
                .filter(|company| launch_company_ok(company))
                .map(|company| RoleEntry {
                    company: company.to_owned(),
                    next: raw.to_owned(),
                    changed: false,
                })
        }
        Entry::Nav
        | Entry::Public(_)
        | Entry::PortalHome(_)
        | Entry::Notes(_)
        | Entry::Duplicate(_)
        | Entry::RoleChoice(_)
        | Entry::Unavailable => None,
    }
}

fn entry_for(stand: &crate::select::Stand, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let stripped = strip_base(&raw);
    if let Some(entry) = launch_entry(&stand.slug, stripped) {
        return entry;
    }
    if let Some(entry) = staff_launch_entry(&stand.slug, stripped) {
        return entry;
    }
    if let Some(entry) = staff_role_entry(&stand.slug, stripped) {
        return entry;
    }
    if let Some(entry) = ticket_fragment_entry(&stand.slug, stripped) {
        return entry;
    }
    if let Some(entry) = notes_deep_link(Some(&stand.slug), stripped) {
        return entry;
    }
    if let Some(entry) = duplicate_deep_link(Some(&stand.slug), stripped) {
        return entry;
    }
    match PublicRoute::parse(stripped) {
        Ok(route) if route.scoped_to(&stand.slug) => Entry::Public(route),
        Ok(_) => Entry::Unavailable,
        Err(PublicRouteError::UnknownRoute) => {
            if let Some(entry) = portal_home_entry(&stand.slug, stripped) {
                entry
            } else if unknown_under_public_root(&stand.slug, stripped) {
                Entry::Unavailable
            } else {
                Entry::Nav
            }
        }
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
    if !out
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
    {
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

fn header_fingerprint(value: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in value.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn boot_key(
    slug: &str,
    base: &str,
    headers: &[(String, String)],
    selector: Option<&str>,
) -> String {
    let mut key = format!("{slug}\u{1f}{base}\u{1f}{}", selector.unwrap_or(""));
    for (name, value) in headers {
        key.push('\u{1f}');
        key.push_str(name);
        key.push('\u{1f}');
        key.push_str(&value.len().to_string());
        key.push(':');
        key.push_str(&header_fingerprint(value).to_string());
    }
    key
}

fn port_key(
    boot: &str,
    context: Option<&erpx_client::Context>,
    user: Option<&str>,
    transport: &str,
) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    fn push_opt(out: &mut String, value: Option<&str>) {
        match value {
            Some(value) => push(out, value),
            None => out.push_str("-;"),
        }
    }
    let mut out = String::new();
    push(&mut out, boot);
    push(&mut out, transport);
    push_opt(&mut out, user);
    match context {
        Some(context) => {
            push(&mut out, context.company());
            push(&mut out, context.assignment());
            push(&mut out, &context.revision().to_string());
            push(&mut out, &context.assignment_version().to_string());
            push_opt(&mut out, context.branch());
            push_opt(&mut out, context.department());
            push_opt(&mut out, context.module());
            push_opt(&mut out, context.destination());
            push_opt(&mut out, context.proof());
        }
        None => {
            for _ in 0..8 {
                out.push_str("-;");
            }
        }
    }
    out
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
fn TicketsView(port: Tickets, customer: Port, slug: String) -> Element {
    rsx! {
        { TicketList(port.0, slug) }
        { TicketCreate(customer.0) }
    }
}

#[component]
fn TicketView(port: Tickets, customer: Port, slug: String, id: String) -> Element {
    rsx! {
        { TicketRecord(port.0, slug, id) }
        { TicketCreate(customer.0) }
    }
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
fn HomePortalView(port: HomePortal, slug: String) -> Element {
    PortalHome(port.0, slug)
}

#[component]
fn HomePortalTicketsView(port: HomePortal, customer: Port, slug: String) -> Element {
    rsx! {
        { PortalTicketList(port.0, slug) }
        { TicketCreate(customer.0) }
    }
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
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let company_key = company.clone();
    let next_key = confirm_next.clone();
    let mut sent = use_signal(|| None::<String>);
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            let held_pick = pick.read().clone();
            if held_pick.is_some() && !pick_still_valid(list, &company_key, held_pick.as_ref()) {
                pick.set(None);
            }
            if held_pick.is_none() && sent.read().is_none() {
                let next = next_key.clone();
                if let Some(option) = current_option(list, &company_key) {
                    if landing_path(&company_key, &next, &option.href)
                        == launch_path(&company_key, &next)
                    {
                        let path = launch_path(&company_key, &next);
                        sent.set(Some(path.clone()));
                        go(&path);
                    }
                }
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
    let selected = pick.read().clone();
    let pick_valid = match &got {
        Some(Ok(list)) => pick_still_valid(list, &company, selected.as_ref()),
        _ => false,
    };
    rsx! {
        div { class: "cus-root",
            section { class: "cus-card", aria_label: "Choose a work role",
                h2 { class: "cus-h2", "Choose a work role" }
                p { class: "cus-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "cus-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "cus-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "cus-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "cus-muted", role: "alert", "{error}" }
                        button {
                            class: "cus-btn cus-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "cus-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}",
                                strong { "{option.label}" }
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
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
                        a { class: "cus-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "cus-btn",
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
                                match select_and_store_validated(&*confirm_port, &confirm_company, &picked) {
                                    Ok(selected) => {
                                        let path =
                                            landing_path(&confirm_company, &confirm_next, &selected.href);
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
pub fn CustomerStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route_tick = route_tick;
    let stand = crate::select::stand("CUSTOMER");
    let fallback = crate::select::context("CUSTOMER");
    let entry = entry_for(&stand, raw_route(&stand));
    let nav_entry = matches!(&entry, Entry::Nav);
    let portal_entry = matches!(&entry, Entry::PortalHome(_));
    let notes_entry = matches!(&entry, Entry::Notes(_));
    let duplicate_entry = matches!(&entry, Entry::Duplicate(_));
    let boot_base = stand.base.clone();
    let boot_slug = stand.slug.clone();
    let boot_headers = stand.headers.clone();
    let boot_selector =
        erpx_ui::company_selector().or_else(|| crate::select::company_selector());
    let boot_key_now = boot_key(
        &stand.slug,
        &stand.base,
        &stand.headers,
        boot_selector.as_deref(),
    );
    let (held_live, held_user, denied) = crate::select::use_bound_context(&stand);
    let portal_live_missing = held_live.is_none();
    let portal_key_now = format!(
        "{boot_key_now}\u{1f}{nav_entry}\u{1f}{portal_entry}\u{1f}{denied}\u{1f}{portal_live_missing}"
    );
    let mut portal_held = use_signal(|| (String::new(), false));
    if portal_held.read().0 != portal_key_now {
        let valid = portal_live_missing
            && !denied
            && (nav_entry || portal_entry)
            && portal_session_valid(&boot_base, &boot_slug, &boot_headers);
        portal_held.set((portal_key_now, valid));
    }
    let portal = portal_held.read().1;
    let decided_value = match crate::select::resolve_context(held_live, fallback, denied) {
        Ok(staff) => gate(staff, portal),
        Err(()) => Gate::SignInRequired,
    };
    let opened = match &decided_value {
        Gate::Open(context) => Some(context.clone()),
        Gate::Portal | Gate::SignInRequired => None,
    };
    let portal_only = matches!(&decided_value, Gate::Portal);
    let sign_in_required = matches!(&decided_value, Gate::SignInRequired);
    let raw_stripped = raw_route(&stand).map(|raw| strip_base(&raw).to_owned());
    let pending_role = raw_stripped.as_deref().and_then(|raw| {
        pending_role_entry(&entry, raw, opened.as_ref(), sign_in_required, denied, boot_selector.as_deref())
    });
    let launch_mismatch = raw_stripped
        .as_deref()
        .and_then(staff_launch_params)
        .is_some_and(|(company, _)| {
            opened.as_ref().is_some_and(|context| context.company() != company)
        });
    let transport = format!(
        "{}\u{1f}{}\u{1f}{}",
        std::any::type_name::<erpx_ui::Live>(),
        page_origin().unwrap_or_default(),
        crate::select::account_origin().unwrap_or_default()
    );
    let port_key_now = port_key(&boot_key_now, opened.as_ref(),
        held_user.as_ref().map(String::as_str), &transport);
    let mut port_memo = use_signal({
        let key = port_key_now.clone();
        move || (key, None::<Arc<dyn CustomerPort>>)
    });
    let mut screen = use_signal(|| Screen::Home);
    let customer_text = use_signal(String::new);
    let customer_id = use_signal(|| None::<String>);
    let notes_text = use_signal(String::new);
    let notes_id = use_signal(|| None::<String>);
    let notes_entry_memo = use_signal(|| None::<String>);
    let notes_dismissed = use_signal(|| None::<String>);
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
    let dup_entry_memo = use_signal(|| None::<String>);
    let dup_dismissed = use_signal(|| None::<String>);
    let portal_text = use_signal(String::new);
    let portal_token = use_signal(|| None::<String>);
    let share_text = use_signal(String::new);
    let share_id = use_signal(|| None::<String>);
    let tickets_memo = use_signal(|| (String::new(), None::<Arc<dyn TicketPort>>));
    let legal_memo = use_signal(|| (String::new(), None::<Arc<dyn LegalPortalPort>>));
    let forms_memo = use_signal(|| (String::new(), None::<Arc<dyn PublicFormPort>>));
    let portal_memo = use_signal(|| (String::new(), None::<Arc<dyn PortalEnrollPort>>));
    let booking_memo = use_signal(|| (String::new(), None::<Arc<dyn BookingPort>>));
    let enroll_memo = use_signal(|| (String::new(), None::<Arc<dyn LegalPortalPort>>));
    let home_portal_memo = use_signal(|| (String::new(), None::<Arc<dyn PortalPort>>));
    let mut role_memo = use_signal(|| (String::new(), None::<Arc<dyn RolePort>>));
    let route_memo = use_signal(|| (String::new(), None::<PublicRoute>, HomePorts::none()));
    let seen_key = use_signal({
        let key = port_key_now.clone();
        move || key
    });
    if launch_mismatch {
        return rsx! {
            div { class: "cus-root",
                { CustomerRouteUnavailable() }
            }
        };
    }
    if let Some(role) = &pending_role {
        let role_key = format!("{port_key_now}\u{1f}{}", role.company);
        if role_memo.read().0 != role_key || role_memo.read().1.is_none() {
            let built: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
                stand.base.clone(),
                stand.slug.clone(),
                stand.headers.clone(),
                role.company.clone(),
                erpx_ui::live_transport(),
            ));
            role_memo.set((role_key.clone(), Some(built)));
        }
        let role_port: Arc<dyn RolePort> =
            role_memo.read().clone().1.expect("memoized role port");
        return rsx! {
            div { key: "{role_key}-{role.next}-{role.changed}",
                RoleChoiceView { port: RoleWrap(role_port), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
            }
        };
    }
    if (nav_entry || portal_entry || notes_entry || duplicate_entry)
        && matches!(&decided_value, Gate::SignInRequired)
    {
        return rsx! {
            div { class: "cus-root",
                section { class: "cus-card", aria_label: "Customer sign in required",
                    h2 { class: "cus-h2", "Sign in required" }
                    p { class: "cus-muted", "Sign in and choose a company workspace to open Customer." }
                }
            }
        };
    }
    let current = port_memo.read().clone();
    if current.0 != port_key_now || current.1.is_none() {
        let mut http = HttpCustomerPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        );
        if let Some(context) = opened.clone() {
            http = http.with_context(context);
        }
        if let Some(user_id) = held_user.clone() {
            http = http.with_context_user(user_id);
        }
        port_memo.set((
            port_key_now.clone(),
            Some(Arc::new(http) as Arc<dyn CustomerPort>),
        ));
    }
    let port: Arc<dyn CustomerPort> = port_memo
        .read()
        .clone()
        .1
        .expect("memoized customer port");
    let slug = stand.slug.clone();
    let mut tickets_memo = tickets_memo;
    if tickets_memo.read().0 != port_key_now {
        tickets_memo.set((port_key_now.clone(), port.ticket_port()));
    }
    let mut legal_memo = legal_memo;
    if legal_memo.read().0 != port_key_now {
        legal_memo.set((port_key_now.clone(), port.legal_port()));
    }
    let mut forms_memo = forms_memo;
    if forms_memo.read().0 != port_key_now {
        forms_memo.set((port_key_now.clone(), port.form_port()));
    }
    let mut portal_memo = portal_memo;
    if portal_memo.read().0 != port_key_now {
        portal_memo.set((port_key_now.clone(), port.portal_enroll_port()));
    }
    let mut booking_memo = booking_memo;
    if booking_memo.read().0 != port_key_now {
        let fresh = booking_port(&stand, &slug).or_else(|| port.booking_port());
        booking_memo.set((port_key_now.clone(), fresh));
    }
    let mut enroll_memo = enroll_memo;
    if enroll_memo.read().0 != port_key_now {
        enroll_memo.set((port_key_now.clone(), enroll_port(&stand)));
    }
    let mut home_portal_memo = home_portal_memo;
    if home_portal_memo.read().0 != port_key_now {
        home_portal_memo.set((port_key_now.clone(), Some(home_portal_port(&stand))));
    }
    let mut route_memo = route_memo;
    let wanted_route = match &entry {
        Entry::Public(route) => Some(route.clone()),
        Entry::Nav
        | Entry::PortalHome(_)
        | Entry::Notes(_)
        | Entry::Duplicate(_)
        | Entry::RoleChoice(_)
        | Entry::Unavailable => None,
    };
    if route_memo.read().0 != port_key_now || route_memo.read().1 != wanted_route {
        let ports = match &wanted_route {
            Some(route) => route_ports(&stand, &port, route),
            None => HomePorts::none(),
        };
        route_memo.set((port_key_now.clone(), wanted_route, ports));
    }
    let mut seen_key = seen_key;
    let mut notes_reset = false;
    if *seen_key.read() != port_key_now {
        notes_reset = true;
        seen_key.set(port_key_now.clone());
        screen.set(Screen::Home);
        let mut cleared = customer_text;
        cleared.set(String::new());
        let mut cleared = customer_id;
        cleared.set(None);
        let mut cleared = notes_text;
        cleared.set(String::new());
        let mut cleared = notes_id;
        cleared.set(None);
        let mut cleared = doc_text;
        cleared.set(String::new());
        let mut cleared = doc_id;
        cleared.set(None);
        let mut cleared = ticket_text;
        cleared.set(String::new());
        let mut cleared = ticket_id;
        cleared.set(None);
        let mut cleared = property_text;
        cleared.set(String::new());
        let mut cleared = property_id;
        cleared.set(None);
        let mut cleared = form_text;
        cleared.set(String::new());
        let mut cleared = form_id;
        cleared.set(None);
        let mut cleared = token_text;
        cleared.set(String::new());
        let mut cleared = token;
        cleared.set(None);
        let mut cleared = dup_text;
        cleared.set(String::new());
        let mut cleared = dup_id;
        cleared.set(None);
        let mut cleared = dup_epoch;
        cleared.set(0);
        let mut cleared = portal_text;
        cleared.set(String::new());
        let mut cleared = portal_token;
        cleared.set(None);
        let mut cleared = share_text;
        cleared.set(String::new());
        let mut cleared = share_id;
        cleared.set(None);
    }
    let deep_notes = match &entry {
        Entry::Notes(id) => Some(id.clone()),
        Entry::Nav
        | Entry::Public(_)
        | Entry::PortalHome(_)
        | Entry::Duplicate(_)
        | Entry::RoleChoice(_)
        | Entry::Unavailable => None,
    };
    let mut notes_entry_memo = notes_entry_memo;
    if let Some(id) = &deep_notes {
        let want = format!("{port_key_now}\u{1f}{id}");
        if notes_reset {
            let mut restored_text = notes_text;
            restored_text.set(id.clone());
            let mut restored_id = notes_id;
            restored_id.set(Some(id.clone()));
        }
        if notes_dismissed.read().as_deref() == Some(id.as_str()) {
            if notes_entry_memo.read().as_deref() != Some(want.as_str()) {
                notes_entry_memo.set(Some(want));
            }
        } else if notes_entry_memo.read().as_deref() != Some(want.as_str()) {
            notes_entry_memo.set(Some(want));
            screen.set(Screen::Notes);
            let mut cleared_text = notes_text;
            cleared_text.set(id.clone());
            let mut cleared_id = notes_id;
            cleared_id.set(Some(id.clone()));
        }
    }
    let deep_dup = match &entry {
        Entry::Duplicate(id) => Some(id.clone()),
        Entry::Nav
        | Entry::Public(_)
        | Entry::PortalHome(_)
        | Entry::Notes(_)
        | Entry::RoleChoice(_)
        | Entry::Unavailable => None,
    };
    let mut dup_entry_memo = dup_entry_memo;
    if let Some(id) = &deep_dup {
        let want = format!("{port_key_now}\u{1f}{id}");
        if notes_reset {
            let mut restored_text = dup_text;
            restored_text.set(id.clone());
            let mut restored_id = dup_id;
            restored_id.set(Some(id.clone()));
        }
        if dup_dismissed.read().as_deref() == Some(id.as_str()) {
            if dup_entry_memo.read().as_deref() != Some(want.as_str()) {
                dup_entry_memo.set(Some(want));
            }
        } else if dup_entry_memo.read().as_deref() != Some(want.as_str()) {
            dup_entry_memo.set(Some(want));
            screen.set(Screen::DuplicateReview);
            let mut cleared_text = dup_text;
            cleared_text.set(id.clone());
            let mut cleared_id = dup_id;
            cleared_id.set(Some(id.clone()));
        }
    }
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
    let tickets_value = tickets_memo.read().clone().1;
    let legal_value = legal_memo.read().clone().1;
    let forms_value = forms_memo.read().clone().1;
    let portal_value = portal_memo.read().clone().1;
    let booking_value = booking_memo.read().clone().1;
    let enroll_value = enroll_memo.read().clone().1;
    let home_portal_value = home_portal_memo.read().clone().1;
    let view = Port(port.clone());
    let notes_stamp = view.0.scope_stamp();
    let dup_stamp = view.0.scope_stamp();
    let body = match active {
        Screen::Home if portal_only => rsx! {
            section { class: "cus-card",
                h2 { class: "cus-h2", "Customer home" }
                if let Some(portal) = &home_portal_value {
                    HomePortalView { port: HomePortal(portal.clone()), slug: slug.clone() }
                    HomePortalTicketsView { port: HomePortal(portal.clone()), customer: view.clone(), slug: slug.clone() }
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
                    div { key: "cus-notes-{id}-{notes_stamp}",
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
            div { key: "cus-duplicates-{dup_stamp}",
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
                        TicketsView { port: Tickets(tickets.clone()), customer: view.clone(), slug: slug.clone() }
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
                            customer: view.clone(),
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
                let property_key = open_property.as_deref().unwrap_or("-");
                rsx! {
                    div { key: "cus-booking-{property_key}",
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
                    div { key: "cus-portal-enroll-{tok}",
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
                        div { key: "cus-legal-enroll-{tok}",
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
    let legal_entry_key = legal_portal_entry_key(raw_route(&stand).as_deref());
    match entry {
        Entry::Public(route) => {
            let ports = route_memo.read().clone().2;
            rsx! {
                { CustomerPublicRoute(port, ports, slug, route) }
            }
        }
        Entry::PortalHome(slug) => rsx! {
            section { class: "cus-card",
                h2 { class: "cus-h2", "Customer home" }
                if let Some(portal) = &home_portal_value {
                    HomePortalView { port: HomePortal(portal.clone()), slug: slug.clone() }
                    HomePortalTicketsView { port: HomePortal(portal.clone()), customer: view.clone(), slug: slug.clone() }
                }
            }
        },
        Entry::RoleChoice(_) => rsx! {
            div { class: "cus-root",
                { CustomerRouteUnavailable() }
            }
        },
        Entry::Unavailable => {
            if let Some(host_key) = legal_entry_key {
                rsx! {
                    { LegalPortalEntry(host_key) }
                }
            } else {
                rsx! {
                    { CustomerRouteUnavailable() }
                }
            }
        }
        Entry::Nav | Entry::Notes(_) | Entry::Duplicate(_) => rsx! {
            nav { class: "cus-nav", aria_label: "Customer screens",
                ul { class: "cus-nav-list",
                    for tab in tabs {
                        li {
                            button {
                                key: "{tab.key()}",
                                class: if tab == active { "cus-btn" } else { "cus-btn cus-btn-ghost" },
                                type: "button",
                                aria_pressed: if tab == active { "true" } else { "false" },
                                onclick: move |_| {
                                    if tab == Screen::Notes {
                                        let mut dismissed = notes_dismissed;
                                        dismissed.set(None);
                                    } else if *screen.read() == Screen::Notes {
                                        if let Some(open) = notes_id.read().clone() {
                                            let mut dismissed = notes_dismissed;
                                            dismissed.set(Some(open));
                                        }
                                    }
                                    if tab == Screen::DuplicateReview {
                                        let mut dismissed = dup_dismissed;
                                        dismissed.set(None);
                                    } else if *screen.read() == Screen::DuplicateReview {
                                        if let Some(open) = dup_id.read().clone() {
                                            let mut dismissed = dup_dismissed;
                                            dismissed.set(Some(open));
                                        }
                                    }
                                    screen.set(tab);
                                },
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

fn home_portal_port(stand: &crate::select::Stand) -> Arc<dyn PortalPort> {
    let mut port = HttpPortalPort::new(
        stand.base.clone(),
        stand.slug.clone(),
        portal_headers(&stand.headers),
        erpx_ui::live_transport(),
    );
    if let Some(bytes) =
        erpx_ui::live_transport().portal_upload_transport(&stand.base, &stand.slug)
    {
        port = port.with_upload_transport(bytes);
    }
    let port: Arc<dyn PortalPort> = Arc::new(port);
    port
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
    use std::sync::{Arc, Mutex};

    use super::{
        Entry, Gate, RoleEntry, Screen, boot_key, customer_entry_path, customer_notes_entry_path,
        entry_for, gate, lookup_ready, pending_role_entry, port_key, portal_headers,
        portal_home_slug, portal_open, public_headers, route_ports, synthesized_form_route,
        token_ready,
    };
    use erpx_customer_product_ui::{
        CustomerPort, CustomerPublicRoute, CustomerRouteUnavailable, EnrollToken, HttpCustomerPort,
        PublicRoute,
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
    fn legacy_customer_detail_deep_link_opens_notes() {
        let stand = stand("acme");
        for raw in [
            "/holdings/acme/customers/c1",
            "/holdings/acme/@record/customers/c1",
            "/holdings/acme/branches/main/customers/c1",
            "/holdings/acme/departments/sales/customers/c1",
            "/holdings/acme/branches/main/departments/sales/customers/c1",
            "/holdings/acme/branches/main/departments/sales/@record/customers/c1",
            "/holdings/acme/customers/c1?section=history",
            "/holdings/acme/customers/c1?section=history&cursor=opaque-1",
            "/dom/holdings/acme/customers/c1",
            "/blitz/holdings/acme/customers/c1",
        ] {
            assert_eq!(
                entry_for(&stand, Some(raw.to_owned())),
                Entry::Notes("c1".to_owned()),
                "{raw}"
            );
            assert!(customer_entry_path(raw), "{raw}");
            assert!(customer_notes_entry_path(raw), "{raw}");
        }
    }

    #[test]
    fn legacy_customer_detail_deep_link_rejects_wrong_scope_and_injection() {
        let stand = stand("acme");
        for raw in [
            "/holdings/other/customers/c1",
            "/holdings/ACME/customers/c1",
            "/holdings/acme/customers/c%2D1",
            "/holdings/acme/customers/has space",
            "/holdings/acme/customers/c1/",
            "/holdings/acme/customers/c1/extra",
            "/holdings/acme/customers/c1?section=history&section=history",
            "/holdings/acme/customers/c1?section=summary",
            "/holdings/acme/customers/c1?cursor=opaque-1",
            "/holdings/acme/customers/c1?foo=bar",
            "/holdings/acme/customers/c1?",
            "/holdings/acme/customers/c1#notes",
            "/holdings/acme/branches//customers/c1",
        ] {
            assert_eq!(
                entry_for(&stand, Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(&stand, Some("/holdings/acme/customers".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/holdings/acme/customers-sales/customers/directory/party-1/overview".to_owned())
            ),
            Entry::Nav
        );
        assert!(!customer_notes_entry_path(
            "/holdings/acme/customers-sales/customers/directory/party-1/overview"
        ));
    }

    #[test]
    fn notes_deep_link_preselects_once_per_scope_and_keeps_stamp_guard() {
        let source = include_str!("customer.rs");
        let preselect = source
            .find("notes_entry_memo.read().as_deref() != Some(want.as_str())")
            .expect("notes entry preselect");
        let reset = source
            .find("let deep_notes = match &entry")
            .expect("deep notes read");
        assert!(reset < preselect);
        assert!(source.contains("screen.set(Screen::Notes)"));
        assert!(source.contains("Entry::Nav | Entry::Notes(_)"));
        assert!(source.contains("cus-notes-{id}-{notes_stamp}"));
        assert!(source.contains("let notes_stamp = view.0.scope_stamp();"));
    }

    #[test]
    fn duplicates_screen_keys_by_scope_stamp() {
        let source = include_str!("customer.rs");
        assert!(source.contains("let dup_stamp = view.0.scope_stamp();"));
        assert!(source.contains("cus-duplicates-{dup_stamp}"));
        assert!(!source.contains("key: \"{Screen::Duplicates.key()}\""));
    }

    #[test]
    fn duplicate_detail_deep_link_opens_review_for_scoped_and_emitted_urls() {
        let stand = stand("acme");
        for raw in [
            "/customer-duplicates/dup-1",
            "/holdings/acme/customer-duplicates/dup-1",
            "/holdings/acme/@record/customer-duplicates/dup-1",
            "/holdings/acme/branches/main/customer-duplicates/dup-1",
            "/holdings/acme/departments/sales/customer-duplicates/dup-1",
            "/holdings/acme/branches/main/departments/sales/customer-duplicates/dup-1",
            "/holdings/acme/branches/main/departments/sales/@record/customer-duplicates/dup-1",
            "/dom/holdings/acme/customer-duplicates/dup-1",
            "/blitz/customer-duplicates/dup-1",
        ] {
            assert_eq!(
                entry_for(&stand, Some(raw.to_owned())),
                Entry::Duplicate("dup-1".to_owned()),
                "{raw}"
            );
            assert!(customer_entry_path(raw), "{raw}");
            assert!(super::customer_duplicate_entry_path(raw), "{raw}");
        }
    }

    #[test]
    fn duplicate_detail_deep_link_rejects_wrong_scope_and_injection() {
        let stand = stand("acme");
        for raw in [
            "/holdings/other/customer-duplicates/dup-1",
            "/holdings/ACME/customer-duplicates/dup-1",
            "/holdings/acme/customer-duplicates/dup%2D1",
            "/holdings/acme/customer-duplicates/dup 1",
            "/holdings/acme/customer-duplicates/dup-1/",
            "/holdings/acme/customer-duplicates/dup-1/extra",
            "/holdings/acme/customer-duplicates/",
            "/holdings/acme/customer-duplicates/..",
            "/holdings/acme/customer-duplicates/dup-1?x=1",
            "/holdings/acme/customer-duplicates/dup-1#frag",
            "/customer-duplicates/",
            "/customer-duplicates/dup-1/extra",
            "/customer-duplicates/dup%2F1",
            "/customer-duplicates/dup-1?x=1",
            "/customer-duplicates/dup-1#frag",
            "/dom/customer-duplicates/dup-1/extra",
        ] {
            assert_eq!(
                entry_for(&stand, Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!super::customer_duplicate_entry_path(
            "/holdings/acme/branches//customer-duplicates/dup-1"
        ));
        assert!(!super::customer_duplicate_entry_path(
            "/holdings/acme/customer-duplicates/dup%2D1"
        ));
        assert!(!super::customer_duplicate_entry_path(
            "/customer-duplicates/dup-1/extra"
        ));
        assert_eq!(
            entry_for(
                &stand,
                Some("/holdings/acme/customer-duplicates".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(&stand, Some("/holdings/acme/customers".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn duplicate_detail_entry_bridges_launch_and_role_only_for_scoped_holdings() {
        let stand = stand("acme");
        let dup_next = "/holdings/acme/customer-duplicates/dup-1";
        let launch = format!(
            "/launch?companyId=co-acme&next={}",
            erpx_client::wire::escape(dup_next)
        );
        assert_eq!(
            entry_for(&stand, Some(launch.clone())),
            Entry::Duplicate("dup-1".to_owned())
        );
        assert!(customer_entry_path(&launch), "{launch}");
        let role_next = format!(
            "/choose-work-role?companyId=co-acme&next={}",
            erpx_client::wire::escape(dup_next)
        );
        assert_eq!(
            entry_for(&stand, Some(role_next.clone())),
            Entry::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: dup_next.to_owned(),
                changed: false,
            })
        );
        assert!(customer_entry_path(&role_next), "{role_next}");
        for scoped_launch in [
            format!(
                "/holdings/acme/launch?companyId=co-acme&next={}",
                erpx_client::wire::escape(dup_next)
            ),
            format!(
                "/holdings/acme/branches/main/departments/sales/launch?companyId=co-acme&next={}",
                erpx_client::wire::escape(dup_next)
            ),
            format!(
                "/dom/holdings/acme/launch?companyId=co-acme&next={}",
                erpx_client::wire::escape(dup_next)
            ),
        ] {
            assert_eq!(
                entry_for(&stand, Some(scoped_launch.clone())),
                Entry::Duplicate("dup-1".to_owned()),
                "{scoped_launch}"
            );
            assert!(customer_entry_path(&scoped_launch), "{scoped_launch}");
        }
        for raw in [
            format!(
                "/holdings/other/launch?companyId=co-acme&next={}",
                erpx_client::wire::escape(dup_next)
            ),
            format!(
                "/holdings/acme/launch/extra?companyId=co-acme&next={}",
                erpx_client::wire::escape(dup_next)
            ),
            "/launch?companyId=co-acme&next=%2Fcustomer-duplicates%2Fdup-1".to_owned(),
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fcustomer-duplicates%2Fdup-1"
                .to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fcustomer-duplicates%2Fdup-1".to_owned(),
        ] {
            assert_eq!(
                entry_for(&stand, Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let dup_entry = Entry::Duplicate("dup-1".to_owned());
        assert_eq!(
            pending_role_entry(&dup_entry, dup_next, None, true, false, Some("co-acme")),
            Some(RoleEntry {
                company: "co-acme".to_owned(),
                next: dup_next.to_owned(),
                changed: false,
            })
        );
        assert_eq!(
            pending_role_entry(&dup_entry, dup_next, None, true, true, Some("co-acme")),
            None
        );
    }

    #[test]
    fn duplicate_detail_preselects_once_per_scope() {
        let source = include_str!("customer.rs");
        assert!(source.contains("let mut dup_entry_memo = dup_entry_memo;"));
        assert!(source.contains("dup_dismissed.read().as_deref() == Some(id.as_str())"));
        assert!(source.contains("screen.set(Screen::DuplicateReview)"));
        assert!(source.contains("Entry::Nav | Entry::Notes(_) | Entry::Duplicate(_)"));
        assert!(source.contains("cus-duplicate-review-{id}-{dup_epoch_value}"));
    }

    #[test]
    fn notes_deep_link_manual_nav_sticks_across_scope_round_trip() {
        let source = include_str!("customer.rs");
        assert!(source.contains("let notes_dismissed = use_signal(|| None::<String>);"));
        assert!(source.contains("if tab == Screen::Notes"));
        assert!(source.contains("*screen.read() == Screen::Notes"));
        assert!(source.contains("dismissed.set(Some(open))"));
        assert!(source.contains("dismissed.set(None)"));
        let dismissed_gate = source
            .find("notes_dismissed.read().as_deref() == Some(id.as_str())")
            .expect("dismissed gate");
        let preselect = source
            .find("notes_entry_memo.read().as_deref() != Some(want.as_str())")
            .expect("notes entry preselect");
        assert!(dismissed_gate < preselect);
        let reset_flag = source
            .find("notes_reset = true;")
            .expect("scope reset flag");
        let restore = source
            .find("restored_id.set(Some(id.clone()))")
            .expect("selection restore");
        assert!(reset_flag < restore && restore < preselect);
    }

    #[test]
    fn staff_launch_and_role_entries_bridge_to_notes_only_for_scoped_customers() {
        let stand = stand("acme");
        let notes_next = "/holdings/acme/customers/c1?section=history";
        let launch = format!(
            "/launch?companyId=co-acme&next={}",
            erpx_client::wire::escape(notes_next)
        );
        assert_eq!(
            entry_for(&stand, Some(launch.clone())),
            Entry::Notes("c1".to_owned())
        );
        assert!(customer_entry_path(&launch), "{launch}");
        let role_next = format!(
            "/choose-work-role?companyId=co-acme&next={}",
            erpx_client::wire::escape(notes_next)
        );
        assert_eq!(
            entry_for(&stand, Some(role_next.clone())),
            Entry::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: notes_next.to_owned(),
                changed: false,
            })
        );
        assert!(customer_entry_path(&role_next), "{role_next}");
        let launch_role = format!(
            "/launch?companyId=co-acme&next={}",
            erpx_client::wire::escape(&role_next)
        );
        assert_eq!(
            entry_for(&stand, Some(launch_role)),
            Entry::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: notes_next.to_owned(),
                changed: false,
            })
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(format!(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next={}",
                    erpx_client::wire::escape(notes_next)
                ))
            ),
            Entry::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: notes_next.to_owned(),
                changed: false,
            })
        );
        assert!(customer_entry_path("/holdings/acme/choose-work-role"));
        assert!(customer_entry_path(
            "/holdings/acme/branches/main/departments/sales/choose-work-role"
        ));
        for raw in [
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fcustomers%2Fc1".to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fcustomers%2Fc1".to_owned(),
            "/choose-work-role/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1".to_owned(),
            "/holdings/acme/choose-work-role/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1".to_owned(),
            "/holdings/acme/branches/main/departments/sales/choose-work-role/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1".to_owned(),
            "/holdings/acme/choose-work-role/?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1".to_owned(),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome".to_owned(),
            "/launch?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1".to_owned(),
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fcustomers%2Fc1".to_owned(),
            "/launch?companyId=co-acme".to_owned(),
            "/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1".to_owned(),
        ] {
            assert_eq!(entry_for(&stand, Some(raw.clone())), Entry::Unavailable, "{raw}");
        }
        assert!(!customer_entry_path("/launch"));
        assert!(!customer_entry_path("/choose-work-role"));
        assert!(!customer_entry_path(
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome"
        ));
    }

    #[test]
    fn pending_role_offers_choice_only_on_the_supported_sign_in_path() {
        let notes = Entry::Notes("c1".to_owned());
        let direct = "/holdings/acme/customers/c1?section=history";
        assert_eq!(
            pending_role_entry(&notes, direct, None, true, false, Some("co-acme")),
            Some(RoleEntry {
                company: "co-acme".to_owned(),
                next: direct.to_owned(),
                changed: false,
            })
        );
        assert_eq!(pending_role_entry(&notes, direct, None, true, true, Some("co-acme")), None);
        assert_eq!(pending_role_entry(&notes, direct, None, false, false, Some("co-acme")), None);
        assert_eq!(pending_role_entry(&notes, direct, None, true, false, None), None);
        let launch = format!(
            "/launch?companyId=co-acme&next={}",
            erpx_client::wire::escape(direct)
        );
        assert_eq!(
            pending_role_entry(&notes, &launch, None, true, false, None),
            Some(RoleEntry {
                company: "co-acme".to_owned(),
                next: direct.to_owned(),
                changed: false,
            })
        );
        let role = Entry::RoleChoice(RoleEntry {
            company: "co-acme".to_owned(),
            next: direct.to_owned(),
            changed: true,
        });
        let opened =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        assert!(pending_role_entry(&role, direct, Some(&opened), false, false, None).is_some());
        assert_eq!(
            pending_role_entry(&role, direct, Some(&opened), false, true, None),
            None
        );
        assert_eq!(pending_role_entry(&role, direct, None, true, true, None), None);
        let other =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("context");
        assert_eq!(pending_role_entry(&role, direct, Some(&other), false, false, None), None);
        assert_eq!(
            pending_role_entry(&Entry::Nav, direct, None, true, false, Some("co-acme")),
            None
        );
    }

    #[test]
    fn mount_renders_role_choice_before_sign_in_gate_and_notes() {
        let source = include_str!("customer.rs");
        let start = source.find("pub fn CustomerStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(mount.contains("pending_role_entry(&entry, raw, opened.as_ref(), sign_in_required, denied, boot_selector.as_deref())"));
        assert!(mount.contains("RoleChoiceView { port: RoleWrap(role_port), company: role.company.clone(), next: role.next.clone(), changed: role.changed }"));
        assert!(mount.contains("div { key: \"{role_key}-{role.next}-{role.changed}\""));
        assert!(mount.contains("HttpRolePort::new"));
        let pending_at = mount.find("if let Some(role) = &pending_role").expect("pending");
        let gate_at = mount.find("Sign in required").expect("sign in gate");
        assert!(pending_at < gate_at);
    }

    #[test]
    fn role_confirm_delegates_selection_and_storage_before_navigation() {
        let source = include_str!("customer.rs");
        let start = source.find("fn RoleChoiceView").expect("role choice view");
        let view = &source[start..source[start..].find("pub fn CustomerStandalone").expect("mount") + start];
        let select_at = view.find("select_and_store_validated(&*confirm_port, &confirm_company, &picked)").expect("store validated");
        let ok_at = view.find("Ok(selected) => {").expect("selected branch");
        assert!(view.contains("landing_path(&confirm_company, &confirm_next, &selected.href)"));
        assert!(!view.contains("launch_path(&confirm_company, &confirm_next)"));
        let landing_at = view[ok_at..]
            .find("landing_path(&confirm_company, &confirm_next, &selected.href)")
            .expect("confirm landing")
            + ok_at;
        let go_at = view[ok_at..].find("go(&path);").expect("confirm navigate") + ok_at;
        let done_at = view[go_at..]
            .find("done.set(Some(path));")
            .expect("confirm done")
            + go_at;
        let first_go_at = view.find("go(&path);").expect("navigate");
        assert!(first_go_at < select_at);
        assert!(select_at < ok_at && ok_at < landing_at && landing_at < go_at && go_at < done_at);
        assert_eq!(view.matches("go(&path);").count(), 2);
        assert_eq!(view.matches("select_and_store_validated(&*confirm_port, &confirm_company, &picked)").count(), 1);
        assert!(!view.contains("confirm_port.select("));
        assert!(!view.contains("confirmed_company("));
        assert!(!view.contains("store_confirmed_company("));
        assert!(view.contains("if !pick_valid {"));
        assert!(view.contains("Err(RoleError::Conflict(_)) => {"));
    }

    #[test]
    fn role_choice_reads_back_current_option_before_manual_pick() {
        let source = include_str!("customer.rs");
        let start = source.find("fn RoleChoiceView").expect("role choice view");
        let view = &source[start..source[start..].find("pub fn CustomerStandalone").expect("mount") + start];
        let readback_at = view.find("current_option(list, &company_key)").expect("readback");
        let manual_at = view
            .find("select_and_store_validated(&*confirm_port, &confirm_company, &picked)")
            .expect("manual confirm");
        assert!(readback_at < manual_at);
        assert!(view.contains("landing_path(&company_key, &next, &option.href)"));
        assert!(view.contains("launch_path(&company_key, &next)"));
        assert!(view.contains("held_pick.is_none() && sent.read().is_none()"));
        assert_eq!(view.matches("go(&path);").count(), 2);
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
        assert_eq!(entry_for(&stand, Some("/nowhere".to_owned())), Entry::Nav);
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
        assert!(super::ticket_entry_path(
            "/dom/customer-portal/acme/tickets"
        ));
        assert!(!super::ticket_entry_path(
            "/dom/customer-portal/acme/tickets/extra"
        ));
        assert!(!super::ticket_entry_path("/dom/admin/acme/tickets"));
        assert!(super::ticket_entry_path(
            "/blitz/customer-portal/acme/tickets"
        ));
        assert!(super::ticket_entry_path("/customer-portal/acme/tickets"));
        assert!(!super::ticket_entry_path(
            "//customer-portal/acme/tickets"
        ));
        assert!(!super::ticket_entry_path(
            "/domestic/customer-portal/acme/tickets"
        ));
        assert!(super::ticket_entry_path(
            "/customer-portal/acme/tickets#support-ticket-pb1"
        ));
        assert!(super::ticket_entry_path(
            "/dom/customer-portal/acme/tickets#support-ticket-pb1"
        ));
        assert!(super::ticket_entry_path(
            "/blitz/customer-portal/acme/tickets#support-ticket-pb1"
        ));
        assert!(super::ticket_entry_path(
            "/customer-portal/acme/tickets#support-ticket-p%C3%A9"
        ));
        for raw in [
            "/customer-portal/acme/tickets#support-ticket-",
            "/customer-portal/acme/tickets#support-ticket-has space",
            "/customer-portal/acme/tickets#support-ticket- pb1",
            "/customer-portal/acme/tickets#support-ticket-pb1 ",
            "/customer-portal/acme/tickets#other-anchor",
            "/customer-portal/acme/tickets?ticket=pb1#support-ticket-pb1",
            "/customer-portal/acme/tickets#support-ticket-a%2Fb",
            "/customer-portal/acme/tickets/extra#support-ticket-pb1",
        ] {
            assert!(!super::ticket_entry_path(raw), "{raw}");
        }
        assert!(!super::ticket_entry_path(&format!(
            "/customer-portal/acme/tickets#support-ticket-{}",
            "x".repeat(201)
        )));
        let other = stand("other");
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
            entry_for(
                &stand,
                Some("/customer-portal/enroll#token=invite-1".to_owned())
            ),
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
            entry_for(
                &stand,
                Some("/customer-portal/acme/tickets#support-ticket-pb1".to_owned())
            ),
            Entry::Public(PublicRoute::ticket_record("acme", "pb1").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/dom/customer-portal/acme/tickets#support-ticket-pb1".to_owned())
            ),
            Entry::Public(PublicRoute::ticket_record("acme", "pb1").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/customer-portal/acme/tickets#support-ticket-p%C3%A9".to_owned())
            ),
            Entry::Public(PublicRoute::ticket_record("acme", "pé").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &other,
                Some("/customer-portal/acme/tickets#support-ticket-pb1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/customer-portal/other/tickets#support-ticket-pb1".to_owned())
            ),
            Entry::Unavailable
        );
        for raw in [
            "/customer-portal/acme/tickets#support-ticket-",
            "/customer-portal/acme/tickets#support-ticket-has space",
            "/customer-portal/acme/tickets#support-ticket- pb1",
            "/customer-portal/acme/tickets#support-ticket-pb1 ",
            "/customer-portal/acme/tickets#other-anchor",
            "/customer-portal/acme/tickets?ticket=pb1#support-ticket-pb1",
            "/customer-portal/acme/tickets#support-ticket-a%2Fb",
            "/customer-portal/acme/tickets/extra#support-ticket-pb1",
        ] {
            assert_eq!(
                entry_for(&stand, Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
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
    fn customer_entry_path_selects_enroll_legal_and_portal_home_cold_links() {
        for path in [
            "/customer-portal/enroll",
            "/customer-portal/enroll#token=invite-1",
            "/legal-portal/enroll",
            "/legal-portal/enroll#token=invite-1",
            "/legal-portal/acme",
            "/legal-portal/acme?share=share-1",
            "/legal-portal/continue?holding=acme&share=share-1",
            "/legal-portal/continue?share=share-1&holding=acme",
            "/customer-portal/acme",
            "/dom/customer-portal/enroll",
            "/dom/legal-portal/acme?share=share-1",
            "/blitz/legal-portal/continue?holding=acme&share=share-1",
            "/dom/legal-portal/continue?holding=acme&share=share-1",
            "/dom/customer-portal/acme",
        ] {
            assert!(super::customer_entry_path(path), "{path}");
        }
        for path in [
            "/customer-portal/acme/tickets",
            "/customer-portal/enroll#token=",
            "/customer-portal/",
            "/customer-portal",
            "/legal-portal",
            "/legal-portal/",
            "/legal-portal/continue",
            "/blitz/legal-portal/continue",
            "/legal-portal/continue?holding=acme",
            "/legal-portal/continue?share=share-1",
            "/legal-portal/continue?holding=acme&share=",
            "/legal-portal/continue?holding=&share=share-1",
            "/legal-portal/continue?holding=acme&share=share-1&extra=x",
            "/legal-portal/continue?holding=acme&holding=acme&share=share-1",
            "/legal-portal/continue?holding=acme&share=share-1#frag",
            "/book/acme",
            "/book/acme/prop-1?attempt=att-1",
            "/forms/acme/form-1",
            "/public/launch",
            "//customer-portal/acme",
            "/domestic/customer-portal/acme",
            "/customer-portal/a%20b",
            "/nowhere",
        ] {
            assert!(!super::customer_entry_path(path), "{path}");
        }
        let other = stand("other");
        let stand = stand("acme");
        assert_eq!(
            entry_for(
                &stand,
                Some("/legal-portal/enroll#token=invite-2".to_owned())
            ),
            Entry::Public(PublicRoute::LegalEnroll {
                token: Some(EnrollToken::new("invite-2").expect("token")),
            })
        );
        assert_eq!(
            entry_for(&stand, Some("/legal-portal/continue".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/customer-portal/enroll#token=".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                &other,
                Some("/customer-portal/acme".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn entry_bridges_launch_only_to_scoped_supported_targets() {
        assert!(super::launch_entry_path("/public/launch"));
        assert!(super::launch_entry_path("/dom/public/launch"));
        assert!(super::launch_entry_path("/blitz/public/launch"));
        for path in [
            "/",
            "/public/launch/",
            "/public/other",
            "//public/launch",
            "/domestic/public/launch",
            "/customer-portal/acme/tickets",
            "/public/launch/extra",
        ] {
            assert!(!super::launch_entry_path(path), "{path}");
        }
        let stand = stand("acme");
        assert_eq!(
            entry_for(
                &stand,
                Some("/public/launch?next=%2Fcustomer-portal%2Facme".to_owned())
            ),
            Entry::PortalHome("acme".to_owned())
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fticket%3Dbind-1"
                        .to_owned()
                )
            ),
            Entry::Public(PublicRoute::ticket_record("acme", "bind-1").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Flegal-portal%2Facme%3Fshare%3Dshare-1".to_owned()
                )
            ),
            Entry::Public(PublicRoute::legal_portal("acme", Some("share-1")).expect("legal route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/dom/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets".to_owned())
            ),
            Entry::Public(PublicRoute::ticket_list("acme").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/public/launch?next=/customer-portal/acme/tickets".to_owned())
            ),
            Entry::Public(PublicRoute::ticket_list("acme").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Fcustomer-portal%2Facme%3Forder%3Dbinding%23customer-order-binding"
                        .to_owned()
                )
            ),
            Entry::PortalHome("acme".to_owned())
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/public/launch?next=%2Fcustomer-portal%2Facme%23frag".to_owned())
            ),
            Entry::PortalHome("acme".to_owned())
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fbinding%3Dbinding-original%26tag%3Done%26tag%3Dtwo%23ticket-original"
                        .to_owned()
                )
            ),
            Entry::Public(
                PublicRoute::ticket_record("acme", "binding-original").expect("ticket route")
            )
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%23support-ticket-123"
                        .to_owned()
                )
            ),
            Entry::Public(PublicRoute::ticket_record("acme", "123").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fticket%3Dbind-1%26tag%3Done"
                        .to_owned()
                )
            ),
            Entry::Public(PublicRoute::ticket_record("acme", "bind-1").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Forder%3Dbinding"
                        .to_owned()
                )
            ),
            Entry::Public(PublicRoute::ticket_list("acme").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Flegal-portal%2Facme%3Fshare%3Dshare-1%23document"
                        .to_owned()
                )
            ),
            Entry::Public(PublicRoute::legal_portal("acme", Some("share-1")).expect("legal route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/public/launch?next=%2Flegal-portal%2Facme%23frag".to_owned())
            ),
            Entry::Public(PublicRoute::legal_portal("acme", None).expect("legal route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Flegal-portal%2Facme%3Ftag%3Done%23details".to_owned()
                )
            ),
            Entry::Public(PublicRoute::legal_portal("acme", None).expect("legal route"))
        );
        for raw in [
            "/public/launch",
            "/public/launch?",
            "/public/launch?next=",
            "/public/launch?other=%2Fcustomer-portal%2Facme",
            "/public/launch?next=%2Fcustomer-portal%2Facme&next=%2Fcustomer-portal%2Facme",
            "/public/launch?next=%2Fcustomer-portal%2Facme&x=1",
            "/public/launch?next=%2Fcustomer-portal%2Fother%2Ftickets",
            "/public/launch?next=%2Flegal-portal%2Fother",
            "/public/launch?next=%2Fbook%2Facme",
            "/public/launch?next=%2Fforms%2Facme%2Fform-1",
            "/public/launch?next=%2Flegal-portal%2Fenroll",
            "/public/launch?next=%2Flegal-portal%2Fcontinue%3Fholding%3Dacme%26share%3Dshare-1",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Ftoken%3Dsecret",
            "/public/launch?next=https%3A%2F%2Fevil.example%2Fcustomer-portal%2Facme",
            "/public/launch?next=%2F%2Fevil.example%2Fcustomer-portal%2Facme",
            "/public/launch?next=%252Fcustomer-portal%252Facme",
            "/public/launch?next=%2Fpublic%2Flaunch%3Fnext%3D%252Fcustomer-portal%252Facme",
            "/public/launch?next=%2Fcustomer-portal%2Facme#outer",
            "/public/launch?next=%2Fcustomer-portal%2Facme%3Fcode%3Dsecret",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fstate%3Dsecret",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fbinding%3Dx%26token%3Dsecret",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fbinding%3Da%26binding%3Db",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fticket%3Da%26binding%3Db",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fbinding%3D",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%23support-ticket-",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%23support-ticket-a%20b",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%23support-ticket-a%2Fb",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fticket%3Dbind-1%23support-ticket-bind-1",
            "/public/launch?next=%2Fcustomer-portal%2Fother%2Ftickets%23support-ticket-123",
            "/public/launch?next=%2Flegal-portal%2Facme%3Fshare%3Da%26share%3Db",
            "/public/launch?next=%2Flegal-portal%2Facme%3Fshare%3Dshare-1%26code%3Dsecret",
            "/public/other?next=%2Fcustomer-portal%2Facme",
            "//public/launch?next=%2Fcustomer-portal%2Facme",
            "/dom/public/launch?next=%2Fcustomer-portal%2Fother",
            "/public/launch?next=/customer-portal%2Facme",
            "/public/launch?next=/customer-portal/acme%2Ftickets",
            "/public/launch?next=/customer-portal/acme%5Ctickets",
            "/public/launch?next=/legal-portal%2Facme%3Fshare%3Dshare-1",
            "/public/launch?next=/legal-portal/acme%3Fshare%3Dshare-1",
            "/public/launch?next=/customer-portal/acme%23frag",
            "/public/launch?next=%2Fcustomer-portal%2Facme%3Ftag%3D%EF%BB%BFx",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Ftag%3Done%20two",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fbinding%3Da%20b",
            "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Fbinding%3D%EF%BB%BFx",
            "/public/launch?next=%2Flegal-portal%2Facme%3Fshare%3Da%20b",
        ] {
            assert_eq!(
                entry_for(&stand, Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                &stand,
                Some(
                    "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Ftag%3D%C2%85x"
                        .to_owned()
                )
            ),
            Entry::Public(PublicRoute::ticket_list("acme").expect("ticket route"))
        );
        let long_tag = "/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets%3Ftag%3D"
            .to_owned()
            + &"%C3%A9".repeat(1001);
        assert_eq!(
            entry_for(&stand, Some(long_tag)),
            Entry::Public(PublicRoute::ticket_list("acme").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &self::stand(""),
                Some("/public/launch?next=%2Fcustomer-portal%2Facme".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(entry_for(&stand, Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unknown_public_root_links() {
        let stand = stand("acme");
        for raw in [
            "/forms/acme",
            "/book/acme/prop-1/extra",
            "/legal-portal/acme/extra",
            "/customer-portal/acme/tickets/extra",
            "/customer-portal/other",
            "/dom/customer-portal/acme/tickets/extra",
        ] {
            assert_eq!(
                entry_for(&stand, Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(&stand, Some("/customer-portal/acme".to_owned())),
            Entry::PortalHome("acme".to_owned())
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/customer-portal/acme/tickets?ticket=bind-1".to_owned())
            ),
            Entry::Public(PublicRoute::ticket_record("acme", "bind-1").expect("ticket route"))
        );
        assert_eq!(
            entry_for(
                &stand,
                Some("/book/acme/prop-1?attempt=att-1".to_owned())
            ),
            Entry::Public(
                PublicRoute::parse("/book/acme/prop-1?attempt=att-1").expect("booking route")
            )
        );
    }

    #[test]
    fn portal_home_wires_only_the_permitted_slug() {
        assert_eq!(portal_home_slug("acme", "acme").as_deref(), Some("acme"));
        assert_eq!(portal_home_slug("acme", "other"), None);
        assert_eq!(portal_home_slug("acme", "ACME"), None);
        assert_eq!(portal_home_slug("acme", ""), None);
        assert_eq!(portal_home_slug("", "acme"), None);
        assert_eq!(portal_home_slug("", ""), None);
        assert_eq!(portal_home_slug("acme", "https://evil.example"), None);
        assert_eq!(portal_home_slug("acme", "//evil.example"), None);
        assert_eq!(portal_home_slug("acme", ".."), None);
        let empty = stand("");
        let stand = stand("acme");
        for raw in ["/customer-portal/acme", "/dom/customer-portal/acme"] {
            assert_eq!(
                entry_for(&stand, Some(raw.to_owned())),
                Entry::PortalHome("acme".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(&stand, Some("/customer-portal/acme/tickets".to_owned())),
            Entry::Public(PublicRoute::ticket_list("acme").expect("ticket route"))
        );
        for raw in [
            "/customer-portal/other",
            "/customer-portal/northstar",
            "/customer-portal/ACME",
            "/customer-portal/a%20b",
            "/customer-portal/a+b",
            "/customer-portal/acme%2Ftickets",
            "/customer-portal/acme%5Ctickets",
            "/customer-portal/%2F%2Fevil.example",
            "/customer-portal/https%3A%2F%2Fevil.example",
            "/customer-portal/%5Cevil.example",
            "/customer-portal/%2e%2e",
            "/customer-portal/%2e%2e%2facme",
            "/customer-portal/acme?next=https://evil.example",
            "/customer-portal/acme?next=//evil.example",
            "/customer-portal/acme#//evil.example",
            "/customer-portal/acme#https://evil.example",
            "//customer-portal/acme",
            "///customer-portal/acme",
            "/customer-portal//tickets",
            "/customer-portal/",
        ] {
            assert_eq!(
                entry_for(&stand, Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(&stand, Some(format!("/customer-portal/{}", "x".repeat(129)))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(&empty, Some("/customer-portal/acme".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(&empty, Some("/customer-portal".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(&stand, Some("/nowhere".to_owned())),
            Entry::Nav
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
    fn changed_bound_context_denial_fails_closed_despite_fallback_and_portal() {
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let live =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        for held in [None, Some(live)] {
            let decided =
                match crate::select::resolve_context(held, Some(fallback.clone()), true) {
                    Ok(staff) => gate(staff, true),
                    Err(()) => Gate::SignInRequired,
                };
            assert_eq!(decided, Gate::SignInRequired);
        }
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
    fn boot_key_changes_on_login_context_change() {
        let headers = vec![("cookie".to_owned(), "session=a".to_owned())];
        let first = boot_key(
            "acme",
            "https://api.example.test",
            &headers,
            Some("co-acme"),
        );
        assert_eq!(
            first,
            boot_key("acme", "https://api.example.test", &headers, Some("co-acme"))
        );
        assert!(!first.contains("session=a"));
        assert_ne!(
            first,
            boot_key("north", "https://api.example.test", &headers, Some("co-acme"))
        );
        assert_ne!(
            first,
            boot_key("acme", "https://other.example.test", &headers, Some("co-acme"))
        );
        assert_ne!(
            first,
            boot_key("acme", "https://api.example.test", &headers, Some("co-north"))
        );
        assert_ne!(
            first,
            boot_key("acme", "https://api.example.test", &headers, None)
        );
        let other = vec![("cookie".to_owned(), "session=b".to_owned())];
        assert_ne!(
            first,
            boot_key("acme", "https://api.example.test", &other, Some("co-acme"))
        );
    }

    #[test]
    fn port_key_stable_until_identity_changes() {
        let headers = vec![("cookie".to_owned(), "session=a".to_owned())];
        let boot = boot_key("acme", "https://api.example.test", &headers, Some("co-acme"));
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let first = port_key(&boot, Some(&context), Some("u-1"), "live");
        assert_eq!(first, port_key(&boot, Some(&context), Some("u-1"), "live"));
        assert_ne!(
            first,
            port_key(
                &boot_key(
                    "acme",
                    "https://api.example.test",
                    &headers,
                    Some("co-north")
                ),
                Some(&context),
                Some("u-1"),
                "live",
            )
        );
        let other = vec![("cookie".to_owned(), "session=b".to_owned())];
        assert_ne!(
            first,
            port_key(
                &boot_key("acme", "https://api.example.test", &other, Some("co-acme")),
                Some(&context),
                Some("u-1"),
                "live",
            )
        );
        assert_ne!(first, port_key(&boot, Some(&context), Some("u-2"), "live"));
        assert_ne!(first, port_key(&boot, Some(&context), None, "live"));
        assert_ne!(first, port_key(&boot, None, Some("u-1"), "live"));
        assert_ne!(first, port_key(&boot, None, None, "live"));
        assert_ne!(first, port_key(&boot, Some(&context), Some("u-1"), "other"));
        let collide = erpx_client::Context::new(
            "co-acme-x",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let split = erpx_client::Context::new(
            "co-acme",
            "x-as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            port_key(&boot, Some(&collide), Some("u-1"), "live"),
            port_key(&boot, Some(&split), Some("u-1"), "live")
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
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, Some("ops".to_owned()))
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
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context"),
            context.clone().with_module("customer"),
            context.clone().with_destination("customer"),
            context.clone().with_proof("proof-1"),
        ] {
            assert_ne!(first, port_key(&boot, Some(&changed), Some("u-1"), "live"));
        }
    }

    #[test]
    fn route_tick_rederives_scoped_entry_without_touching_nav_drafts() {
        let source = include_str!("customer.rs");
        let start = source.find("pub fn CustomerStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let tick_at = mount
            .find("crate::select::use_route_tick()")
            .expect("route tick hook");
        let entry_at = mount.find("entry_for(&stand, raw_route(&stand))").expect("entry");
        let gate_at = mount.find("Sign in required").expect("sign in gate");
        assert!(tick_at < entry_at && entry_at < gate_at);
        assert_eq!(mount.matches("use_route_tick").count(), 1);
        assert!(!mount.contains("watch_popstate"));
        let stand = stand("acme");
        assert_eq!(
            entry_for(&stand, Some("/customer-portal/acme/tickets".to_owned())),
            Entry::Public(PublicRoute::ticket_list("acme").expect("ticket route"))
        );
        assert_eq!(entry_for(&stand, Some("/dom/?product=customer".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for(&stand, Some("/customer-portal/other/tickets".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn parameterized_detail_screens_key_by_record_id() {
        let source = include_str!("customer.rs");
        let start = source.find("pub fn CustomerStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("cus-booking-{property_key}"));
        assert!(mount.contains("cus-portal-enroll-{tok}"));
        assert!(mount.contains("cus-legal-enroll-{tok}"));
        assert!(mount.contains("cus-customer-{id}"));
        assert!(mount.contains("cus-ticket-{id}"));
        assert!(!mount.contains("key: \"{Screen::Booking.key()}\""));
        assert!(!mount.contains("key: \"{Screen::PortalEnroll.key()}\""));
        assert!(!mount.contains("key: \"{Screen::LegalEnroll.key()}\""));
    }

    #[test]
    fn portal_probe_rekeys_on_scope_entry_and_denied_switch() {
        let source = include_str!("customer.rs");
        let start = source.find("pub fn CustomerStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let portal_key_now = format!("));
        assert!(mount.contains("portal_held.read().0 != portal_key_now"));
        assert!(mount.contains("{boot_key_now}"));
        assert!(mount.contains("{nav_entry}"));
        assert!(mount.contains("{portal_entry}"));
        assert!(mount.contains("{denied}"));
        assert!(mount.contains("{portal_live_missing}"));
        let probe = mount.find("portal_session_valid").expect("portal probe");
        let resolved = mount
            .find("resolve_context(held_live, fallback, denied)")
            .expect("resolved context");
        assert!(probe < resolved);
    }

    #[test]
    fn portal_home_port_wires_upload_transport() {
        let source = include_str!("customer.rs");
        let start = source.find("fn home_portal_port").expect("portal home port");
        let rest = &source[start..];
        let end = rest.find("fn public_headers").expect("public headers");
        let builder = &rest[..end];
        let port_at = builder.find("HttpPortalPort::new").expect("http portal port");
        let live_at = builder
            .find("portal_upload_transport(&stand.base, &stand.slug)")
            .expect("live upload transport");
        let bytes_at = builder
            .find(".with_upload_transport(bytes)")
            .expect("upload transport");
        assert!(port_at < live_at && live_at < bytes_at);
        assert_eq!(builder.matches(".with_upload_transport(bytes)").count(), 1);
        assert_eq!(
            builder
                .matches("portal_upload_transport(&stand.base, &stand.slug)")
                .count(),
            1
        );
    }

    #[test]
    fn organization_switch_rekeys_and_clears_every_selected_detail() {
        let source = include_str!("customer.rs");
        let start = source.find("pub fn CustomerStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let selector_at = mount
            .find("erpx_ui::company_selector().or_else(|| crate::select::company_selector())")
            .expect("reactive company selector");
        let boot_at = mount.find("boot_key(").expect("boot key");
        assert!(selector_at < boot_at);
        let reset_at = mount.find("if *seen_key.read() != port_key_now").expect("reset");
        let active_at = mount.find("let raw_active").expect("active screen");
        let reset = &mount[reset_at..active_at];
        for cleared in [
            "screen.set(Screen::Home)",
            "customer_id",
            "notes_id",
            "doc_id",
            "ticket_id",
            "property_id",
            "form_id",
            "token;",
            "dup_id",
            "dup_epoch",
            "cleared.set(0)",
            "portal_token",
            "share_id",
        ] {
            assert!(reset.contains(cleared), "{cleared}");
        }
        assert!(mount.contains("let boot_selector ="));
        assert!(mount.contains("boot_selector.as_deref()"));
    }

    #[test]
    fn mount_memoizes_product_and_route_ports() {
        let source = include_str!("customer.rs");
        let start = source.find("pub fn CustomerStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let port_key_now = port_key("));
        assert!(mount.contains("port_key(&boot_key_now"));
        assert_eq!(mount.matches("HttpCustomerPort::new").count(), 1);
        let key_at = mount.find("let port_key_now = port_key").expect("port key");
        let memo_at = mount.find("port_memo").expect("memo");
        let build_at = mount.find("HttpCustomerPort::new").expect("build");
        let view_at = mount.find("HomeView").expect("view");
        assert!(key_at < memo_at && memo_at < build_at && build_at < view_at);
        assert!(mount.contains("current.0 != port_key_now || current.1.is_none()"));
        assert!(mount.contains("route_memo.read().clone().2"));
        assert!(mount.contains("tickets_memo.read().0 != port_key_now"));
        assert!(mount.contains("legal_memo.read().0 != port_key_now"));
        assert!(mount.contains("forms_memo.read().0 != port_key_now"));
        assert!(mount.contains("portal_memo.read().0 != port_key_now"));
        assert!(mount.contains("booking_memo.read().0 != port_key_now"));
        assert!(mount.contains("enroll_memo.read().0 != port_key_now"));
        let gate_at = mount.find("Sign in required").expect("sign in gate");
        let seen_at = mount.find("let seen_key = use_signal").expect("seen key hook");
        let route_at = mount.find("let route_memo = use_signal").expect("route memo hook");
        assert!(route_at < seen_at && seen_at < gate_at);
        assert_eq!(mount.matches("Sign in required").count(), 1);
    }

    #[test]
    fn sign_in_gate_never_skips_the_port_memos() {
        let source = include_str!("customer.rs");
        let start = source.find("pub fn CustomerStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount
            .find("&& matches!(&decided_value, Gate::SignInRequired)")
            .expect("gate return");
        assert_eq!(
            mount
                .matches("&& matches!(&decided_value, Gate::SignInRequired)")
                .count(),
            1
        );
        let gate_guard = &mount[gate_at.saturating_sub(120)..gate_at];
        assert!(
            gate_guard.contains("(nav_entry || portal_entry || notes_entry || duplicate_entry)")
        );
        let gate_return_at = mount[gate_at..].find("return rsx!").expect("gate body") + gate_at;
        let gate_text_at = mount[gate_at..]
            .find("\"Sign in required\"")
            .expect("gate text")
            + gate_at;
        let port_at = mount.find("HttpCustomerPort::new").expect("port build");
        assert!(
            gate_at < gate_return_at && gate_return_at < gate_text_at && gate_text_at < port_at
        );
        for hook in [
            "let mut port_memo = use_signal",
            "let mut screen = use_signal",
            "let tickets_memo = use_signal",
            "let legal_memo = use_signal",
            "let forms_memo = use_signal",
            "let portal_memo = use_signal",
            "let booking_memo = use_signal",
            "let enroll_memo = use_signal",
            "let route_memo = use_signal",
            "let seen_key = use_signal",
        ] {
            assert!(mount.find(hook).expect(hook) < gate_at, "{hook}");
        }
        assert!(mount.contains(
            "let tickets_memo = use_signal(|| (String::new(), None::<Arc<dyn TicketPort>>));"
        ));
        assert!(mount.contains("current.0 != port_key_now || current.1.is_none()"));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_customer_fetch() {
        let source = include_str!("customer.rs");
        let start = source.find("pub fn CustomerStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("shared bound bootstrap");
        let probe = mount.find("portal_session_valid").expect("portal probe");
        let resolved = mount
            .find("resolve_context(held_live, fallback, denied)")
            .expect("resolved context");
        let denied_gate = mount
            .find("Err(()) => Gate::SignInRequired")
            .expect("fail closed gate");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpCustomerPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(
            boot < probe
                && probe < resolved
                && resolved < denied_gate
                && denied_gate < gate_at
                && gate_at < port
                && port < view
        );
        assert_eq!(
            mount.matches("crate::select::use_bound_context(&stand)").count(),
            1
        );
        assert!(!mount.contains("live_context"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
        assert!(mount.contains("matches!(&entry, Entry::Nav)"));
        assert!(mount.contains("Gate::Portal"));
        assert!(mount.contains("portal_surface()"));
        assert!(mount.contains("resolve_context(held_live, fallback, denied)"));
        assert!(mount.contains("crate::select::company_selector()"));
        assert!(mount.contains("boot_key_now"));
        assert!(mount.contains("seen_key"));
        assert!(mount.contains("customer_id"));
    }

    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::*;

    #[derive(Clone)]
    struct Stub(Arc<Mutex<Vec<(String, String)>>>);

    impl PartialEq for Stub {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    impl erpx_client::Transport for Stub {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            self.0.lock().unwrap().push(("GET".to_owned(), url.to_owned()));
            Ok(erpx_client::TransportResponse {
                status: 200,
                body: r#"{"data":{"schemaAvailable":true,"contextKey":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","items":[{"id":"bind-1","ticketId":"T-100","subject":"Delivery question","summary":"Where is my parcel?\nThanks.","customerName":"Ada Lovelace","version":2,"expiresAt":1800000000000,"response":{"id":"resp-1","version":3,"message":"We fixed it.\nSee details.","publishedAt":1700000000000},"acknowledgedAt":null,"sharedFiles":[{"linkId":"link-1","label":"Photo","previewAvailable":true}]}]}}"#
                    .to_owned(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("no network in test".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("no network in test".to_owned())
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SecondWindowProps {
        stub: Stub,
        slug: String,
    }

    fn second_window_root(props: SecondWindowProps) -> Element {
        let mut window_stand = stand(&props.slug);
        window_stand.base = "https://api.example.test".to_owned();
        let Entry::Public(route) = entry_for(
            &window_stand,
            Some("/dom/customer-portal/northstar/tickets".to_owned()),
        ) else {
            return CustomerRouteUnavailable();
        };
        let port: Arc<dyn CustomerPort> = Arc::new(HttpCustomerPort::new(
            window_stand.base.clone(),
            window_stand.slug.clone(),
            Vec::new(),
            props.stub.clone(),
        ));
        let ports = route_ports(&window_stand, &port, &route);
        CustomerPublicRoute(port, ports, props.slug.clone(), route)
    }

    fn collect_texts(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    texts.push(value.clone())
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    #[test]
    fn second_window_entry_renders_the_shared_route_without_network() {
        let stub = Stub(Arc::new(Mutex::new(Vec::new())));
        let mut dom = VirtualDom::new_with_props(
            second_window_root,
            SecondWindowProps {
                stub: stub.clone(),
                slug: "northstar".to_owned(),
            },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("Delivery question")),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Support tickets")),
            "{texts:?}"
        );
        assert!(
            !texts
                .iter()
                .any(|text| text.contains("This link is not available for this workspace.")),
            "{texts:?}"
        );
        assert_eq!(
            *stub.0.lock().unwrap(),
            vec![(
                "GET".to_owned(),
                "https://api.example.test/api/customer-portal/northstar/tickets".to_owned()
            )]
        );
    }
}
