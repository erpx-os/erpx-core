use std::sync::Arc;

use dioxus::prelude::*;
use erpx_support_product_ui::{
    BytesTransport, CaseList, CaseRecord, CaseRecordSection, CustomerPortalList,
    CustomerPortalRecord, DeskList, DeskNew, DeskNewGuard, DeskRecord, DeskRecordSection,
    HttpSupportPort, IncidentList, IncidentRecord, IncidentRecordSection, PortalList, PortalRecord,
    ServiceTeamList, ServiceTeamRecord, ServiceTeamRecordSection, SessionList, SessionRecord,
    SessionRecordSection, SlaList, SlaRecord, SlaRecordSection, SupportHome, SupportPort,
    TicketList, TicketNewFromSource, TicketRecord, TicketRecordSection, desk_request_kind,
};

use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap, go,
    launch_path, pick_still_valid, role_query, roles_revoked, visible_options,
};
use crate::select::{Gate, gate, record_section_query_ok};

#[derive(Clone)]
struct Port(Arc<dyn SupportPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Tickets,
    Ticket,
    Desk,
    DeskRecord,
    DeskNew,
    SourceNew,
    Case,
    CaseRecord,
    Incidents,
    Incident,
    Sessions,
    Session,
    Sla,
    SlaRecord,
    Portal,
    PortalRecord,
    ServiceTeams,
    ServiceTeamRecord,
    CustomerPortal,
    CustomerPortalRecord,
    RoleChoice,
}

impl Screen {
    fn all() -> [Screen; 17] {
        [
            Screen::Home,
            Screen::Tickets,
            Screen::Ticket,
            Screen::Desk,
            Screen::DeskRecord,
            Screen::Case,
            Screen::CaseRecord,
            Screen::Incidents,
            Screen::Incident,
            Screen::Sessions,
            Screen::Session,
            Screen::Sla,
            Screen::SlaRecord,
            Screen::Portal,
            Screen::PortalRecord,
            Screen::ServiceTeams,
            Screen::ServiceTeamRecord,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "sup-home",
            Screen::Tickets => "sup-tickets",
            Screen::Ticket => "sup-ticket",
            Screen::Desk => "sup-desk",
            Screen::DeskRecord => "sup-desk-record",
            Screen::DeskNew => "sup-desk-new",
            Screen::SourceNew => "sup-source-new",
            Screen::Case => "sup-case",
            Screen::CaseRecord => "sup-case-record",
            Screen::Incidents => "sup-incidents",
            Screen::Incident => "sup-incident",
            Screen::Sessions => "sup-sessions",
            Screen::Session => "sup-session",
            Screen::Sla => "sup-sla",
            Screen::SlaRecord => "sup-sla-record",
            Screen::Portal => "sup-portal",
            Screen::PortalRecord => "sup-portal-record",
            Screen::ServiceTeams => "sup-service-teams",
            Screen::ServiceTeamRecord => "sup-service-team-record",
            Screen::CustomerPortal => "sup-customer-portal",
            Screen::CustomerPortalRecord => "sup-customer-portal-record",
            Screen::RoleChoice => "sup-role-choice",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Tickets => "Tickets",
            Screen::Ticket => "Ticket",
            Screen::Desk => "Desk",
            Screen::DeskRecord => "Desk record",
            Screen::DeskNew => "New desk request",
            Screen::SourceNew => "New linked report",
            Screen::Case => "Cases",
            Screen::CaseRecord => "Case record",
            Screen::Incidents => "Incidents",
            Screen::Incident => "Incident",
            Screen::Sessions => "Sessions",
            Screen::Session => "Session",
            Screen::Sla => "SLA",
            Screen::SlaRecord => "SLA record",
            Screen::Portal => "Portal",
            Screen::PortalRecord => "Portal record",
            Screen::ServiceTeams => "Service teams",
            Screen::ServiceTeamRecord => "Service team record",
            Screen::CustomerPortal => "Customer portal",
            Screen::CustomerPortalRecord => "Customer portal record",
            Screen::RoleChoice => "Work role",
        }
    }

    fn ticket_lookup(self) -> bool {
        matches!(self, Screen::Ticket)
    }

    fn desk_lookup(self) -> bool {
        matches!(self, Screen::DeskRecord)
    }

    fn case_lookup(self) -> bool {
        matches!(self, Screen::CaseRecord)
    }

    fn incident_lookup(self) -> bool {
        matches!(self, Screen::Incident)
    }

    fn session_lookup(self) -> bool {
        matches!(self, Screen::Session)
    }

    fn sla_lookup(self) -> bool {
        matches!(self, Screen::SlaRecord)
    }

    fn service_team_lookup(self) -> bool {
        matches!(self, Screen::ServiceTeamRecord)
    }

    fn portal_lookup(self) -> bool {
        matches!(self, Screen::PortalRecord)
    }
}

fn lookup_ready(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= 200
        && !trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    lookup_ready(text).then(|| text.to_owned())
}

fn scope_id_ok(value: &str) -> bool {
    clean_id(value).is_some_and(|clean| clean == value)
        && !matches!(value, "branches" | "departments" | "@record")
}

fn case_section_ok(section: &str) -> bool {
    section == "overview"
}

fn case_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn incident_section_ok(section: &str) -> bool {
    section == "overview"
}

fn incident_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn session_section_ok(section: &str) -> bool {
    section == "overview"
}

fn session_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn desk_section_ok(section: &str) -> bool {
    section == "overview"
}

fn desk_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn ticket_section_ok(section: &str) -> bool {
    section == "overview"
}

fn ticket_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn sla_section_ok(section: &str) -> bool {
    section == "overview"
}

fn sla_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn service_team_section_ok(section: &str) -> bool {
    section == "overview"
}

fn service_team_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn portal_ticket_id(raw: &str) -> Option<Option<String>> {
    let Some(query) = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query)
    else {
        return Some(None);
    };
    let mut seen: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_key(key) != "ticketId" {
            continue;
        }
        if seen.is_some() {
            return None;
        }
        seen = Some(clean_id(&decode_key(value))?);
    }
    Some(seen)
}

fn portal_query_ok(raw: &str) -> bool {
    portal_ticket_id(raw).is_some()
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

struct SupportBytes {
    base: String,
    slug: String,
    #[cfg(not(target_arch = "wasm32"))]
    inner: erpx_ui::Live,
}

fn upload_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = hex_value(*bytes.get(index + 1)?)?;
            let lo = hex_value(*bytes.get(index + 2)?)?;
            out.push(hi * 16 + lo);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn upload_segment_ok(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }
    let mut decoded = segment.to_owned();
    for _ in 0..8 {
        if decoded == "." || decoded == ".." {
            return false;
        }
        if decoded.chars().any(|ch| {
            ch.is_control() || ch == '/' || ch == '\\' || ch == '?' || ch == '#' || ch == '@'
        }) {
            return false;
        }
        let Some(next) = upload_decode(&decoded) else {
            return false;
        };
        if next == decoded {
            return true;
        }
        decoded = next;
    }
    false
}

fn support_upload_ok(base: &str, slug: &str, url: &str) -> bool {
    let base = base.trim_end_matches('/');
    if !erpx_client::slug(slug)
        || url.is_empty()
        || url
            .bytes()
            .any(|byte| byte <= b' ' || byte == b'\\' || byte == b'?' || byte == b'#')
    {
        return false;
    }
    let prefix = format!("{base}/api/v1/holdings/{slug}/support-attachments/uploads/");
    let Some(intent) = url
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix("/content"))
    else {
        return false;
    };
    upload_segment_ok(intent)
}

fn support_bytes(base: String, slug: String) -> Arc<dyn BytesTransport> {
    #[cfg(not(target_arch = "wasm32"))]
    let bytes: Arc<dyn BytesTransport> = Arc::new(SupportBytes {
        base,
        slug,
        inner: erpx_ui::live_transport(),
    });
    #[cfg(target_arch = "wasm32")]
    let bytes: Arc<dyn BytesTransport> = Arc::new(SupportBytes { base, slug });
    bytes
}

#[cfg(target_arch = "wasm32")]
fn support_xhr_text(error: web_sys::wasm_bindgen::JsValue) -> String {
    error
        .as_string()
        .unwrap_or_else(|| "browser request failed: network unavailable".to_owned())
}

#[cfg(target_arch = "wasm32")]
impl BytesTransport for SupportBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !support_upload_ok(&self.base, &self.slug, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        let xhr = web_sys::XmlHttpRequest::new().map_err(support_xhr_text)?;
        xhr.open_with_async("PUT", url, false)
            .map_err(support_xhr_text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value)
                    .map_err(support_xhr_text)?;
            }
        }
        let array = web_sys::js_sys::Uint8Array::new_with_length(body.len() as u32);
        array.copy_from(body);
        xhr.send_with_opt_js_u8_array(Some(&array))
            .map_err(support_xhr_text)?;
        Ok(erpx_client::TransportResponse {
            status: xhr.status().map_err(support_xhr_text)?,
            body: xhr
                .response_text()
                .map_err(support_xhr_text)?
                .unwrap_or_default(),
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl BytesTransport for SupportBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !support_upload_ok(&self.base, &self.slug, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        self.inner.put_bytes(url, headers, body)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Ticket(String, Option<String>),
    DeskList,
    CaseList,
    IncidentList,
    SessionList,
    SlaList,
    PortalList(Option<String>),
    Desk(String, Option<String>),
    DeskNew { kind: String, from: String },
    SourceNew {
        kind: String,
        id: String,
        version: String,
    },
    Case(String, Option<String>),
    Incident(String, Option<String>),
    Session(String, Option<String>),
    Sla(String, Option<String>),
    ServiceTeam(String, Option<String>),
    PortalRecord(String),
    CustomerPortalList,
    CustomerPortal(String),
    RoleChoice(RoleEntry),
    Launch(RoleEntry),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Unavailable,
}

fn strip_launcher_base(raw: &str) -> &str {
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

fn customer_portal_query_ok(raw: &str) -> bool {
    let raw = strip_launcher_base(raw);
    let (before, fragment) = match raw.split_once('#') {
        Some((before, value)) => (before, Some(value)),
        None => (raw, None),
    };
    if before.contains('?') {
        return false;
    }
    match fragment {
        None => true,
        Some(value) => value
            .strip_prefix("support-ticket-")
            .and_then(clean_id)
            .is_some_and(|id| Some(id.as_str()) == value.strip_prefix("support-ticket-")),
    }
}

fn customer_portal_entry(slug: &str, raw: &str) -> Option<Entry> {
    let (before_fragment, fragment) = match raw.split_once('#') {
        Some((before, value)) => (before, Some(value)),
        None => (raw, None),
    };
    let (path, has_query) = match before_fragment.split_once('?') {
        Some((path, _)) => (path, true),
        None => (before_fragment, false),
    };
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["", "customer-portal", owner, "tickets"] => {
            if *owner != slug || has_query {
                return Some(Entry::Unavailable);
            }
            match fragment {
                None => Some(Entry::Link(Link::CustomerPortalList)),
                Some(value) => Some(
                    value
                        .strip_prefix("support-ticket-")
                        .and_then(|candidate| {
                            clean_id(candidate).filter(|id| id.as_str() == candidate)
                        })
                        .map(|id| Entry::Link(Link::CustomerPortal(id)))
                        .unwrap_or(Entry::Unavailable),
                ),
            }
        }
        ["", "customer-portal", owner, "tickets", ..] => {
            let _ = owner;
            Some(Entry::Unavailable)
        }
        ["", "customer-portal", owner, _, ..] if *owner == slug => Some(Entry::Unavailable),
        _ => None,
    }
}

fn role_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    if !chooser_query_ok(query) {
        return Entry::Unavailable;
    }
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
    if !chooser_query_ok(query) {
        return Entry::Unavailable;
    }
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    if role.next.split('/').nth(2) != Some(slug) {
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

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    if let Some(entry) = customer_portal_entry(slug, strip_launcher_base(&raw)) {
        return entry;
    }
    if let Some(entry) = source_new_entry(slug, strip_launcher_base(&raw)) {
        return entry;
    }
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
    let stripped = strip_launcher_base(&raw);
    let stripped_path = stripped.split(['?', '#']).next().unwrap_or_default();
    if stripped_path.starts_with("/holdings/") {
        let parts: Vec<&str> = stripped_path.split('/').collect();
        if parts.len() >= 4 && parts[3] == "choose-work-role" {
            if parts.get(2) != Some(&slug) || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry_for(slug, query);
        }
        return case_entry(stripped_path, slug, stripped);
    }
    if !path.starts_with("/support/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "support" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[1] == "support" && parts[2] == slug && parts[3] == "desk-new" {
        return desk_new_entry(&raw);
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "support"
        && parts[2] == slug
        && parts[3] == "case"
    {
        let id = parts[4];
        if id.trim() != id
            || clean_id(id).is_none()
            || !case_section_ok(parts[5])
            || !case_query_ok(&raw)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Case(id.to_owned(), Some(parts[5].to_owned())));
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "support"
        && parts[2] == slug
        && parts[3] == "session"
    {
        let id = parts[4];
        if id.trim() != id
            || clean_id(id).is_none()
            || !session_section_ok(parts[5])
            || !session_query_ok(&raw)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Session(id.to_owned(), Some(parts[5].to_owned())));
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "support"
        && parts[2] == slug
        && parts[3] == "incident"
    {
        let id = parts[4];
        if id.trim() != id
            || clean_id(id).is_none()
            || !incident_section_ok(parts[5])
            || !incident_query_ok(&raw)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Incident(id.to_owned(), Some(parts[5].to_owned())));
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "support"
        && parts[2] == slug
        && parts[3] == "desk"
    {
        let id = parts[4];
        if id.trim() != id
            || clean_id(id).is_none()
            || !desk_section_ok(parts[5])
            || !desk_query_ok(&raw)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Desk(id.to_owned(), Some(parts[5].to_owned())));
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "support"
        && parts[2] == slug
        && parts[3] == "ticket"
    {
        let id = parts[4];
        if id.trim() != id
            || clean_id(id).is_none()
            || !ticket_section_ok(parts[5])
            || !ticket_query_ok(&raw)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Ticket(id.to_owned(), Some(parts[5].to_owned())));
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "support"
        && parts[2] == slug
        && parts[3] == "sla"
    {
        let id = parts[4];
        if id.trim() != id
            || clean_id(id).is_none()
            || !sla_section_ok(parts[5])
            || !sla_query_ok(&raw)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Sla(id.to_owned(), Some(parts[5].to_owned())));
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "support"
        && parts[2] == slug
        && parts[3] == "service-teams"
    {
        let id = parts[4];
        if id.trim() != id
            || clean_id(id).is_none()
            || !service_team_section_ok(parts[5])
            || !service_team_query_ok(&raw)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::ServiceTeam(id.to_owned(), Some(parts[5].to_owned())));
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "support" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    match parts[3] {
        "ticket" if ticket_query_ok(&raw) => {
            Entry::Link(Link::Ticket(id.to_owned(), None))
        }
        "desk" if desk_query_ok(&raw) => Entry::Link(Link::Desk(id.to_owned(), None)),
        "case" if case_query_ok(&raw) => Entry::Link(Link::Case(id.to_owned(), None)),
        "incident" if incident_query_ok(&raw) => {
            Entry::Link(Link::Incident(id.to_owned(), None))
        }
        "session" if session_query_ok(&raw) => Entry::Link(Link::Session(id.to_owned(), None)),
        "sla" if sla_query_ok(&raw) => Entry::Link(Link::Sla(id.to_owned(), None)),
        "service-teams" if service_team_query_ok(&raw) => {
            Entry::Link(Link::ServiceTeam(id.to_owned(), None))
        }
        "portal" => Entry::Link(Link::PortalRecord(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn case_entry(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let mut base = 3;
    let mut bad_scope = false;
    for scope in ["branches", "departments"] {
        if parts.get(base) == Some(&scope) {
            match parts.get(base + 1).copied() {
                Some(id) if scope_id_ok(id) => base += 2,
                _ => {
                    bad_scope = true;
                    break;
                }
            }
        }
    }
    let at = if parts.get(base) == Some(&"@record") {
        base + 1
    } else {
        base
    };
    let parts: Vec<&str> = if parts.len() > 1 && parts.last() == Some(&"") {
        let prev = parts[parts.len() - 2];
        if prev == "service"
            || matches!(
                prev,
                "cases" | "incidents" | "sessions" | "sla" | "portal"
            )
            || prev == "desk" && parts.get(at) == Some(&"services")
        {
            parts[..parts.len() - 1].to_vec()
        } else {
            parts
        }
    } else {
        parts
    };
    let scope_bad = bad_scope
        || matches!(
            parts.get(base).copied(),
            Some("branches" | "departments")
        );
    if scope_bad
        && (parts
            .windows(2)
            .any(|window| window == ["services", "desk"])
            || parts.windows(3).any(|window| {
                window == ["customers-sales", "customers", "service"]
            }))
    {
        return Entry::Unavailable;
    }
    if parts.get(at) == Some(&"services") && parts.get(at + 1) == Some(&"desk") {
        if slug.is_empty() || parts.get(2) != Some(&slug) {
            return Entry::Unavailable;
        }
        if parts.len() == at + 2 {
            return Entry::Link(Link::DeskList);
        }
        if parts.len() > at + 4 {
            return Entry::Unavailable;
        }
        let id = parts[at + 2];
        if id == "new" {
            return Entry::Nav;
        }
        let section = parts.get(at + 3).copied();
        if id.trim() != id
            || clean_id(id).is_none()
            || section.is_some_and(|value| !desk_section_ok(value))
            || !desk_query_ok(raw)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Desk(id.to_owned(), section.map(|value| value.to_owned())));
    }
    if parts.len() < at + 3
        || parts.get(at) != Some(&"customers-sales")
        || parts.get(at + 1) != Some(&"customers")
        || parts.get(at + 2) != Some(&"service")
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() == at + 3 {
        return Entry::Link(Link::DeskList);
    }
    let bare = match parts.get(at + 3) {
        Some(&"cases") => Some(Link::CaseList),
        Some(&"incidents") => Some(Link::IncidentList),
        Some(&"sessions") => Some(Link::SessionList),
        Some(&"sla") => Some(Link::SlaList),
        Some(&"portal") => Some(Link::PortalList(None)),
        _ => None,
    };
    if parts.len() == at + 4 {
        if parts[at + 3] == "portal" {
            return match portal_ticket_id(raw) {
                Some(ticket) => Entry::Link(Link::PortalList(ticket)),
                None => Entry::Unavailable,
            };
        }
        return match bare {
            Some(link) => Entry::Link(link),
            None => Entry::Nav,
        };
    }
    if !matches!(
        parts.get(at + 3).copied(),
        Some("cases" | "incidents" | "sessions" | "portal")
    ) {
        return Entry::Nav;
    }
    let id_at = at + 4;
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    let section = parts.get(id_at + 1).copied();
    match parts[at + 3] {
        "cases" => {
            if !case_query_ok(raw)
                || section.is_some_and(|value| !case_section_ok(value))
            {
                return Entry::Unavailable;
            }
            Entry::Link(Link::Case(id.to_owned(), section.map(|value| value.to_owned())))
        }
        "incidents" => {
            if !incident_query_ok(raw)
                || section.is_some_and(|value| !incident_section_ok(value))
            {
                return Entry::Unavailable;
            }
            Entry::Link(Link::Incident(id.to_owned(), section.map(|value| value.to_owned())))
        }
        "sessions" => {
            if !session_query_ok(raw)
                || section.is_some_and(|value| !session_section_ok(value))
            {
                return Entry::Unavailable;
            }
            Entry::Link(Link::Session(id.to_owned(), section.map(|value| value.to_owned())))
        }
        _ => {
            if section.is_some() {
                return Entry::Unavailable;
            }
            Entry::Link(Link::PortalRecord(id.to_owned()))
        }
    }
}

#[allow(dead_code)]
pub(crate) fn entry_path(path: &str) -> bool {
    let valid_slug = |value: &str| {
        !value.is_empty()
            && value.len() <= 128
            && value.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
            })
    };
    let portal_path = strip_launcher_base(path)
        .split(['?', '#'])
        .next()
        .unwrap_or_default();
    let portal_parts: Vec<&str> = portal_path.split('/').collect();
    if let ["", "customer-portal", slug, "tickets"] = portal_parts.as_slice() {
        return valid_slug(slug) && customer_portal_query_ok(path);
    }
    let stripped = strip_launcher_base(path);
    let effective = if stripped
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .starts_with("/holdings/")
    {
        stripped
    } else {
        path
    };
    let bare_parts: Vec<&str> = effective
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .split('/')
        .collect();
    let bare_parts: Vec<&str> = {
        let mut scope_base = 3;
        let mut scope_ok = true;
        for scope in ["branches", "departments"] {
            if bare_parts.get(scope_base) == Some(&scope) {
                match bare_parts.get(scope_base + 1).copied() {
                    Some(id) if scope_id_ok(id) => scope_base += 2,
                    _ => {
                        scope_ok = false;
                        break;
                    }
                }
            }
        }
        if scope_ok
            && scope_base > 3
            && bare_parts.get(1) == Some(&"holdings")
            && matches!(
                bare_parts.get(scope_base).copied(),
                Some("services" | "customers-sales" | "@record")
            )
        {
            let mut norm = vec![bare_parts[0], bare_parts[1], bare_parts[2]];
            norm.extend(bare_parts[scope_base..].iter().copied());
            norm
        } else {
            bare_parts
        }
    };
    let bare_parts: Vec<&str> = if bare_parts.len() > 1
        && bare_parts.get(1) == Some(&"holdings")
        && bare_parts.last() == Some(&"")
    {
        let prev = bare_parts[bare_parts.len() - 2];
        if prev == "service"
            || matches!(
                prev,
                "cases" | "incidents" | "sessions" | "sla" | "portal"
            )
            || prev == "desk"
                && (bare_parts.get(3) == Some(&"services")
                    || bare_parts.get(3) == Some(&"@record")
                        && bare_parts.get(4) == Some(&"services"))
        {
            bare_parts[..bare_parts.len() - 1].to_vec()
        } else {
            bare_parts
        }
    } else {
        bare_parts
    };
    let portal_slug = match bare_parts.as_slice() {
        ["", "holdings", slug, "customers-sales", "customers", "service", "portal"] => {
            Some(*slug)
        }
        [
            "",
            "holdings",
            slug,
            "@record",
            "customers-sales",
            "customers",
            "service",
            "portal",
        ] => Some(*slug),
        _ => None,
    };
    if let Some(slug) = portal_slug {
        return valid_slug(slug) && portal_query_ok(path);
    }
    if bare_parts.as_slice() == ["", "launch"] {
        return path
            .split_once('?')
            .is_some_and(|(_, query)| chooser_query_ok(query))
            && role_query(path).is_some();
    }
    if bare_parts.as_slice() == ["", "choose-work-role"] {
        return path
            .split_once('?')
            .is_some_and(|(_, query)| chooser_query_ok(query))
            && role_query(path).is_some();
    }
    match bare_parts.as_slice() {
        ["", "support", slug] => valid_slug(slug),
        ["", "holdings", slug, "support"] => valid_slug(slug),
        ["", "holdings", slug, "choose-work-role"] => {
            valid_slug(slug)
                && path
                    .split_once('?')
                    .is_some_and(|(_, query)| chooser_query_ok(query))
                && role_query(path)
                    .is_some_and(|role| role.next.split('/').nth(2) == Some(*slug))
        }
        ["", "support", slug, "desk-new"] => valid_slug(slug) && desk_new_link(path).is_some(),
        ["", "support", slug, "case", id, section] => {
            valid_slug(slug)
                && case_section_ok(section)
                && case_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "support", slug, "incident", id, section] => {
            valid_slug(slug)
                && incident_section_ok(section)
                && incident_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "support", slug, "session", id, section] => {
            valid_slug(slug)
                && session_section_ok(section)
                && session_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "support", slug, "desk", id, section] => {
            valid_slug(slug)
                && desk_section_ok(section)
                && desk_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "support", slug, "ticket", id, section] => {
            valid_slug(slug)
                && ticket_section_ok(section)
                && ticket_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "support", slug, "sla", id, section] => {
            valid_slug(slug)
                && sla_section_ok(section)
                && sla_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "support", slug, "service-teams", id, section] => {
            valid_slug(slug)
                && service_team_section_ok(section)
                && service_team_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "customers-sales", "customers", "service"] => valid_slug(slug),
        ["", "holdings", slug, "@record", "customers-sales", "customers", "service"] => {
            valid_slug(slug)
        }
        ["", "holdings", slug, "services", "desk"] => valid_slug(slug),
        ["", "holdings", slug, "@record", "services", "desk"] => valid_slug(slug),
        ["", "holdings", slug, "services", "desk", id] => {
            valid_slug(slug)
                && *id != "new"
                && desk_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "services", "desk", id, section] => {
            valid_slug(slug)
                && *id != "new"
                && desk_section_ok(section)
                && desk_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "@record", "services", "desk", id] => {
            valid_slug(slug)
                && *id != "new"
                && desk_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "@record", "services", "desk", id, section] => {
            valid_slug(slug)
                && *id != "new"
                && desk_section_ok(section)
                && desk_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "customers-sales", "customers", "service", child] => {
            valid_slug(slug)
                && matches!(
                    *child,
                    "cases" | "incidents" | "sessions" | "sla" | "portal"
                )
        }
        [
            "",
            "holdings",
            slug,
            "@record",
            "customers-sales",
            "customers",
            "service",
            child,
        ] => {
            valid_slug(slug)
                && matches!(
                    *child,
                    "cases" | "incidents" | "sessions" | "sla" | "portal"
                )
        }
        ["", "holdings", slug, "customers-sales", "customers", "service", "cases", id] => {
            valid_slug(slug)
                && case_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        [
            "",
            "holdings",
            slug,
            "customers-sales",
            "customers",
            "service",
            "cases",
            id,
            section,
        ] => {
            valid_slug(slug)
                && case_section_ok(section)
                && case_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "@record", "customers-sales", "customers", "service", "cases", id] => {
            valid_slug(slug)
                && case_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        [
            "",
            "holdings",
            slug,
            "@record",
            "customers-sales",
            "customers",
            "service",
            "cases",
            id,
            section,
        ] => {
            valid_slug(slug)
                && case_section_ok(section)
                && case_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "customers-sales", "customers", "service", "incidents", id] => {
            valid_slug(slug)
                && incident_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        [
            "",
            "holdings",
            slug,
            "customers-sales",
            "customers",
            "service",
            "incidents",
            id,
            section,
        ] => {
            valid_slug(slug)
                && incident_section_ok(section)
                && incident_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "@record", "customers-sales", "customers", "service", "incidents", id] => {
            valid_slug(slug)
                && incident_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        [
            "",
            "holdings",
            slug,
            "@record",
            "customers-sales",
            "customers",
            "service",
            "incidents",
            id,
            section,
        ] => {
            valid_slug(slug)
                && incident_section_ok(section)
                && incident_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "customers-sales", "customers", "service", "sessions", id] => {
            valid_slug(slug)
                && session_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        [
            "",
            "holdings",
            slug,
            "customers-sales",
            "customers",
            "service",
            "sessions",
            id,
            section,
        ] => {
            valid_slug(slug)
                && session_section_ok(section)
                && session_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "@record", "customers-sales", "customers", "service", "sessions", id] => {
            valid_slug(slug)
                && session_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        [
            "",
            "holdings",
            slug,
            "@record",
            "customers-sales",
            "customers",
            "service",
            "sessions",
            id,
            section,
        ] => {
            valid_slug(slug)
                && session_section_ok(section)
                && session_query_ok(path)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "customers-sales", "customers", "service", "portal", id] => {
            valid_slug(slug) && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "@record", "customers-sales", "customers", "service", "portal", id] => {
            valid_slug(slug) && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "support", slug, kind, id] => {
            valid_slug(slug)
                && matches!(
                    *kind,
                    "ticket"
                        | "desk"
                        | "case"
                        | "incident"
                        | "session"
                        | "sla"
                        | "service-teams"
                        | "portal"
                )
                && (*kind != "desk" || desk_query_ok(path))
                && (*kind != "case" || case_query_ok(path))
                && (*kind != "incident" || incident_query_ok(path))
                && (*kind != "session" || session_query_ok(path))
                && (*kind != "ticket" || ticket_query_ok(path))
                && (*kind != "sla" || sla_query_ok(path))
                && (*kind != "service-teams" || service_team_query_ok(path))
                && clean_id(id).is_some_and(|value| value == *id)
        }
        _ => false,
    }
}

fn desk_new_link(raw: &str) -> Option<(String, String)> {
    let query = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default();
    let mut kind: Option<&str> = None;
    let mut from: Option<&str> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        match decode_key(name).as_str() {
            "kind" if kind.is_none() => kind = Some(value),
            "from" if from.is_none() => from = Some(value),
            "kind" | "from" => return None,
            _ => {}
        }
    }
    let kind = desk_request_kind(kind.unwrap_or_default())?;
    let from = match from.unwrap_or_default().trim() {
        "" => String::new(),
        value => clean_id(value)?,
    };
    Some((kind.to_owned(), from))
}

fn desk_new_entry(raw: &str) -> Entry {
    match desk_new_link(raw) {
        Some((kind, from)) => Entry::Link(Link::DeskNew { kind, from }),
        None => Entry::Unavailable,
    }
}

fn source_new_entry(slug: &str, raw: &str) -> Option<Entry> {
    let (path, query) = raw.split_once('?')?;
    let query = query.split('#').next().unwrap_or_default();
    let expected = format!("/holdings/{slug}/support");
    if path != expected.as_str() {
        return None;
    }
    let mut kind: Option<&str> = None;
    let mut id: Option<&str> = None;
    let mut version: Option<&str> = None;
    let mut fresh: Option<&str> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        match decode_key(name).as_str() {
            "sourceKind" if kind.is_none() => kind = Some(value),
            "sourceId" if id.is_none() => id = Some(value),
            "sourceVersion" if version.is_none() => version = Some(value),
            "new" if fresh.is_none() => fresh = Some(value),
            "sourceKind" | "sourceId" | "sourceVersion" | "new" => {
                return Some(Entry::Unavailable);
            }
            _ => {}
        }
    }
    if kind.is_none() && id.is_none() && version.is_none() && fresh.is_none() {
        return None;
    }
    let decoded_id = id.and_then(source_query_id);
    let parsed_version = version.and_then(|value| value.trim().parse::<i64>().ok());
    let valid_kind = matches!(kind, Some("pos_sale" | "pms_record" | "asset"));
    let valid_id = decoded_id.as_deref().is_some_and(|value| {
        let trimmed = value.trim();
        (1..=200).contains(&trimmed.chars().count())
            && !trimmed.chars().any(|ch| ch.is_control())
    });
    let valid_version =
        parsed_version.is_some_and(|value| (1..=9_007_199_254_740_991).contains(&value));
    if fresh != Some("1") || !valid_kind || !valid_id || !valid_version {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::SourceNew {
        kind: kind.expect("validated source kind").to_owned(),
        id: decoded_id
            .expect("validated source id")
            .trim()
            .to_owned(),
        version: parsed_version
            .expect("validated source version")
            .to_string(),
    }))
}

fn source_query_id(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(source_hex)?;
            let low = bytes.get(index + 2).copied().and_then(source_hex)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn source_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    route_target(next)
}

fn route_target(next: &Entry) -> Option<(Screen, Option<Link>)> {
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Ticket(..) => Screen::Ticket,
                Link::DeskList => Screen::Desk,
                Link::CaseList => Screen::Case,
                Link::IncidentList => Screen::Incidents,
                Link::SessionList => Screen::Sessions,
                Link::SlaList => Screen::Sla,
                Link::PortalList(..) => Screen::Portal,
                Link::Desk(..) => Screen::DeskRecord,
                Link::DeskNew { .. } => Screen::DeskNew,
                Link::SourceNew { .. } => Screen::SourceNew,
                Link::Case(..) => Screen::CaseRecord,
                Link::Incident(..) => Screen::Incident,
                Link::Session(..) => Screen::Session,
                Link::Sla(..) => Screen::SlaRecord,
                Link::ServiceTeam(..) => Screen::ServiceTeamRecord,
                Link::PortalRecord(_) => Screen::PortalRecord,
                Link::CustomerPortalList => Screen::CustomerPortal,
                Link::CustomerPortal(_) => Screen::CustomerPortalRecord,
                Link::RoleChoice(_) => Screen::RoleChoice,
                Link::Launch(_) => Screen::Home,
            },
            Some(link.clone()),
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum RouteAction {
    Stay,
    Apply(Screen, Option<Link>),
    Defer(Screen, Option<Link>),
}

fn route_action(
    current: Screen,
    current_link: Option<&Link>,
    dirty: bool,
    prev: &Entry,
    next: &Entry,
) -> RouteAction {
    let Some((target, link)) = route_target(next) else {
        return RouteAction::Stay;
    };
    let synced = target == current && link.as_ref() == current_link;
    if prev == next && synced {
        return RouteAction::Stay;
    }
    if dirty && !synced {
        return RouteAction::Defer(target, link);
    }
    RouteAction::Apply(target, link)
}

fn apply_link(
    link: Option<Link>,
    mut ticket_text: Signal<String>,
    mut ticket_id: Signal<Option<String>>,
    mut ticket_section: Signal<Option<String>>,
    mut desk_text: Signal<String>,
    mut desk_id: Signal<Option<String>>,
    mut desk_section: Signal<Option<String>>,
    mut case_text: Signal<String>,
    mut case_id: Signal<Option<String>>,
    mut case_section: Signal<Option<String>>,
    mut incident_text: Signal<String>,
    mut incident_id: Signal<Option<String>>,
    mut incident_section: Signal<Option<String>>,
    mut session_text: Signal<String>,
    mut session_id: Signal<Option<String>>,
    mut session_section: Signal<Option<String>>,
    mut sla_text: Signal<String>,
    mut sla_id: Signal<Option<String>>,
    mut sla_section: Signal<Option<String>>,
    mut team_text: Signal<String>,
    mut team_id: Signal<Option<String>>,
    mut team_section: Signal<Option<String>>,
    mut portal_text: Signal<String>,
    mut portal_id: Signal<Option<String>>,
    mut portal_ticket: Signal<Option<String>>,
    mut desk_new: Signal<Option<(String, String)>>,
    mut customer_id: Signal<Option<String>>,
    mut source_new: Signal<Option<(String, String, String)>>,
) {
    match link {
        Some(Link::Ticket(id, section)) => {
            ticket_text.set(id.clone());
            ticket_id.set(Some(id));
            ticket_section.set(section);
        }
        Some(
            Link::DeskList
            | Link::CaseList
            | Link::IncidentList
            | Link::SessionList
            | Link::SlaList,
        ) => {}
        Some(Link::PortalList(ticket)) => {
            portal_ticket.set(ticket);
        }
        Some(Link::Desk(id, section)) => {
            desk_text.set(id.clone());
            desk_id.set(Some(id));
            desk_section.set(section);
        }
        Some(Link::DeskNew { kind, from }) => {
            desk_new.set(Some((kind, from)));
        }
        Some(Link::SourceNew { kind, id, version }) => {
            source_new.set(Some((kind, id, version)));
        }
        Some(Link::Case(id, section)) => {
            case_text.set(id.clone());
            case_id.set(Some(id));
            case_section.set(section);
        }
        Some(Link::Incident(id, section)) => {
            incident_text.set(id.clone());
            incident_id.set(Some(id));
            incident_section.set(section);
        }
        Some(Link::Session(id, section)) => {
            session_text.set(id.clone());
            session_id.set(Some(id));
            session_section.set(section);
        }
        Some(Link::Sla(id, section)) => {
            sla_text.set(id.clone());
            sla_id.set(Some(id));
            sla_section.set(section);
        }
        Some(Link::ServiceTeam(id, section)) => {
            team_text.set(id.clone());
            team_id.set(Some(id));
            team_section.set(section);
        }
        Some(Link::PortalRecord(id)) => {
            portal_text.set(id.clone());
            portal_id.set(Some(id));
        }
        Some(Link::CustomerPortal(id)) => {
            customer_id.set(Some(id));
        }
        Some(Link::CustomerPortalList) => {}
        Some(Link::RoleChoice(_)) | Some(Link::Launch(_)) => {}
        None => {}
    }
}

#[cfg(target_arch = "wasm32")]
fn location_path() -> Option<String> {
    let location = web_sys::window()?.location();
    Some(format!(
        "{}{}{}",
        location.pathname().ok()?,
        location.search().unwrap_or_default(),
        location.hash().unwrap_or_default()
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn location_path() -> Option<String> {
    None
}

fn return_to() -> Option<String> {
    location_path()
}

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            match (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                (Some(high), Some(low)) => {
                    out.push(high * 16 + low);
                    index += 3;
                }
                _ => {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn strict_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex_value(*bytes.get(index + 1)?)?;
            let low = hex_value(*bytes.get(index + 2)?)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn chooser_query_ok(query: &str) -> bool {
    let mut company = false;
    let mut next = false;
    let mut notice = false;
    for pair in query.split('#').next().unwrap_or_default().split('&') {
        if pair.is_empty() {
            return false;
        }
        let Some((key, value)) = pair.split_once('=') else {
            return false;
        };
        let Some(key) = strict_decode(key) else {
            return false;
        };
        let seen = match key.as_str() {
            "companyId" => &mut company,
            "next" => &mut next,
            "notice" => &mut notice,
            _ => continue,
        };
        if *seen || strict_decode(value).is_none() {
            return false;
        }
        *seen = true;
    }
    company && next
}

fn decode_key(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                match (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(raw: &str, key: &str) -> Option<String> {
    let query = raw.split('#').next()?.split_once('?')?.1;
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if decode_key(name) == key {
            if found.is_some() {
                return None;
            }
            found = Some(pct_decode(value));
        }
    }
    found
}

fn login_next(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return Some(raw.to_owned());
    }
    query_param(raw, "next").filter(|value| !value.is_empty())
}

fn login_expired(raw: Option<&str>) -> Option<bool> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return None;
    }
    (query_param(raw, "reason").as_deref() == Some("sign_in")).then_some(true)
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
        if let Some(route) = crate::select::setting("ERPX_SUPPORT_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_TICKET_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/ticket/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_DESK_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/desk/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_CASE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/case/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_INCIDENT_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/incident/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_SESSION_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/session/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_SLA_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/sla/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPORT_SERVICE_TEAM_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/support/{slug}/service-teams/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_SUPPORT_CUSTOMER_PORTAL_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/customer-portal/{slug}/tickets#support-ticket-{id}"));
    }
    crate::select::setting("ERPX_SUPPORT_PORTAL_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/support/{slug}/portal/{id}"))
}

fn pct_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn has_credential_param(value: &str) -> bool {
    let query = match value
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
    {
        Some((_, query)) => query,
        None => return false,
    };
    query.split('&').any(|pair| {
        let name = decode_key(pair.split('=').next().unwrap_or(pair));
        let name = name.trim();
        ["code", "state", "token", "session_token", "error", "_rsc"]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
    })
}

fn account_login_href(next: Option<String>) -> String {
    let origin = crate::select::ACCOUNT_ORIGIN;
    match next.filter(|value| {
        if !erpx_ui::valid_return_path(value) || has_credential_param(value) {
            return false;
        }
        let decoded = pct_decode(
            value
                .split('#')
                .next()
                .unwrap_or_default()
                .split('?')
                .next()
                .unwrap_or_default(),
        );
        decoded != "/login"
            && !matches!(
                decoded.split('/').nth(1),
                Some("sso" | "api" | "login" | "product-entry")
            )
    }) {
        Some(next) => format!("{origin}/login?next={}", pct_encode(&next)),
        None => format!("{origin}/login"),
    }
}

fn sign_in_required() -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    let raw = return_to();
    let next = login_next(raw.as_deref());
    let expired = login_expired(raw.as_deref());
    match front {
        Some(port) => rsx! {
            div { class: "sup-root",
                erpx_ui::Login {
                    port: port,
                    next: next,
                    forgot_href: None,
                    verify_href: None,
                    session_expired: expired,
                }
            }
        },
        None => {
            let href = account_login_href(next);
            rsx! {
                div { class: "sup-root",
                    section { class: "sup-card", aria_label: "Support sign in required",
                        h2 { class: "sup-h2", "Sign in required" }
                        p { class: "sup-muted", "Sign in and choose a company workspace to open Support." }
                        a { class: "sup-btn", href: "{href}", "Sign in to Account" }
                    }
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    SupportHome(port.0, slug)
}

#[component]
fn TicketsView(port: Port, slug: String) -> Element {
    TicketList(port.0, slug)
}

#[component]
fn TicketView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    match section {
        Some(section) => TicketRecordSection(port.0, slug, id, section),
        None => TicketRecord(port.0, slug, id),
    }
}

#[component]
fn DeskView(port: Port, slug: String) -> Element {
    DeskList(port.0, slug)
}

#[component]
fn DeskRecordView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    match section {
        Some(section) => DeskRecordSection(port.0, slug, id, section),
        None => DeskRecord(port.0, slug, id),
    }
}

#[component]
fn DeskNewView(port: Port, slug: String, kind: String, from: String) -> Element {
    DeskNew(port.0, slug, kind, from)
}

#[component]
fn SourceNewView(
    port: Port,
    slug: String,
    kind: String,
    id: String,
    version: String,
) -> Element {
    TicketNewFromSource(port.0, slug, kind, id, version)
}

#[component]
fn CaseView(port: Port, slug: String) -> Element {
    CaseList(port.0, slug)
}

#[component]
fn CaseRecordView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    match section {
        Some(section) => CaseRecordSection(port.0, slug, id, section),
        None => CaseRecord(port.0, slug, id),
    }
}

#[component]
fn IncidentsView(port: Port, slug: String) -> Element {
    IncidentList(port.0, slug)
}

#[component]
fn IncidentView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    match section {
        Some(section) => IncidentRecordSection(port.0, slug, id, section),
        None => IncidentRecord(port.0, slug, id),
    }
}

#[component]
fn SessionsView(port: Port, slug: String) -> Element {
    SessionList(port.0, slug)
}

#[component]
fn SessionView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    match section {
        Some(section) => SessionRecordSection(port.0, slug, id, section),
        None => SessionRecord(port.0, slug, id),
    }
}

#[component]
fn SlaView(port: Port, slug: String) -> Element {
    SlaList(port.0, slug)
}

#[component]
fn SlaRecordView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    match section {
        Some(section) => SlaRecordSection(port.0, slug, id, section),
        None => SlaRecord(port.0, slug, id),
    }
}

#[component]
fn PortalView(port: Port, slug: String, ticket: Option<String>) -> Element {
    match ticket {
        Some(id) => TicketView(TicketViewProps {
            port,
            slug,
            id,
            section: None,
        }),
        None => PortalList(port.0, slug),
    }
}

#[component]
fn PortalRecordView(port: Port, slug: String, id: String) -> Element {
    PortalRecord(port.0, slug, id)
}

#[component]
fn ServiceTeamsView(port: Port, slug: String) -> Element {
    ServiceTeamList(port.0, slug)
}

#[component]
fn ServiceTeamRecordView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    match section {
        Some(section) => ServiceTeamRecordSection(port.0, slug, id, section),
        None => ServiceTeamRecord(port.0, slug, id),
    }
}

#[component]
fn CustomerPortalView(port: Port, slug: String) -> Element {
    CustomerPortalList(port.0, slug)
}

#[component]
fn CustomerPortalRecordView(port: Port, slug: String, id: String) -> Element {
    CustomerPortalRecord(port.0, slug, id)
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
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Choose a work role",
                h2 { class: "sup-h2", "Choose a work role" }
                p { class: "sup-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "sup-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "sup-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-muted", role: "alert", "{error}" }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "sup-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}",
                                strong { "{option.label}" }
                                button {
                                    class: "sup-btn sup-btn-ghost",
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
                        a { class: "sup-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "sup-btn",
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
pub fn SupportStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("SUPPORT");
    let fallback = crate::select::context("SUPPORT");
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required();
    }
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let desk_dirty = use_signal(|| false);
    let mut desk_pending = use_signal(|| false);
    let desk_release = use_signal(|| 0u64);
    let mut desk_guard = use_context_provider(|| DeskNewGuard {
        dirty: desk_dirty,
        pending: desk_pending,
        release: desk_release,
    });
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
        move || (scoped, None::<Arc<dyn SupportPort>>)
    });
    let mut role_memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn RolePort>>)
    });
    let Gate::Open(context) = opened else {
        return sign_in_required();
    };
    let tenant = tenant_key(&context);
    let user = held_user.clone().unwrap_or_default();
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut http = HttpSupportPort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone())
        .with_upload_transport(support_bytes(scope.base.clone(), scope.slug.clone()));
        if let Some(user_id) = &scope.user {
            http = http.with_context_user(user_id.clone());
        }
        let built: Arc<dyn SupportPort> = Arc::new(http);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port: Arc<dyn SupportPort> = memo.read().clone().1.expect("memoized support port");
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
        context.company(),
    );
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Ticket(..)) => Screen::Ticket,
        Entry::Link(Link::DeskList) => Screen::Desk,
        Entry::Link(Link::CaseList) => Screen::Case,
        Entry::Link(Link::IncidentList) => Screen::Incidents,
        Entry::Link(Link::SessionList) => Screen::Sessions,
        Entry::Link(Link::SlaList) => Screen::Sla,
        Entry::Link(Link::PortalList(..)) => Screen::Portal,
        Entry::Link(Link::Desk(..)) => Screen::DeskRecord,
        Entry::Link(Link::DeskNew { .. }) => Screen::DeskNew,
        Entry::Link(Link::SourceNew { .. }) => Screen::SourceNew,
        Entry::Link(Link::Case(..)) => Screen::CaseRecord,
        Entry::Link(Link::Incident(..)) => Screen::Incident,
        Entry::Link(Link::Session(..)) => Screen::Session,
        Entry::Link(Link::Sla(..)) => Screen::SlaRecord,
        Entry::Link(Link::ServiceTeam(..)) => Screen::ServiceTeamRecord,
        Entry::Link(Link::PortalRecord(_)) => Screen::PortalRecord,
        Entry::Link(Link::CustomerPortalList) => Screen::CustomerPortal,
        Entry::Link(Link::CustomerPortal(_)) => Screen::CustomerPortalRecord,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Link(Link::Launch(_)) => Screen::Home,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_ticket = match &entry {
        Entry::Link(Link::Ticket(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_desk = match &entry {
        Entry::Link(Link::Desk(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_case = match &entry {
        Entry::Link(Link::Case(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_incident = match &entry {
        Entry::Link(Link::Incident(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_session = match &entry {
        Entry::Link(Link::Session(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_sla = match &entry {
        Entry::Link(Link::Sla(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_team = match &entry {
        Entry::Link(Link::ServiceTeam(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_portal = match &entry {
        Entry::Link(Link::PortalRecord(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_portal_ticket = match &entry {
        Entry::Link(Link::PortalList(ticket)) => ticket.clone(),
        _ => None,
    };
    let linked_desk_new = match &entry {
        Entry::Link(Link::DeskNew { kind, from }) => Some((kind.clone(), from.clone())),
        _ => None,
    };
    let linked_source_new = match &entry {
        Entry::Link(Link::SourceNew { kind, id, version }) => {
            Some((kind.clone(), id.clone(), version.clone()))
        }
        _ => None,
    };
    let linked_customer_portal = match &entry {
        Entry::Link(Link::CustomerPortal(id)) => Some(id.clone()),
        _ => None,
    };
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut ticket_text = use_signal(|| {
        linked_ticket
            .clone()
            .map(|(id, _section)| id)
            .unwrap_or_default()
    });
    let mut ticket_id = use_signal(|| linked_ticket.clone().map(|(id, _section)| id));
    let mut ticket_section =
        use_signal(|| linked_ticket.clone().and_then(|(_id, section)| section));
    let mut desk_text = use_signal(|| {
        linked_desk
            .clone()
            .map(|(id, _section)| id)
            .unwrap_or_default()
    });
    let mut desk_id = use_signal(|| linked_desk.clone().map(|(id, _section)| id));
    let mut desk_section =
        use_signal(|| linked_desk.clone().and_then(|(_id, section)| section));
    let mut case_text = use_signal(|| {
        linked_case
            .clone()
            .map(|(id, _section)| id)
            .unwrap_or_default()
    });
    let mut case_id = use_signal(|| linked_case.clone().map(|(id, _section)| id));
    let mut case_section =
        use_signal(|| linked_case.clone().and_then(|(_id, section)| section));
    let mut incident_text = use_signal(|| {
        linked_incident
            .clone()
            .map(|(id, _section)| id)
            .unwrap_or_default()
    });
    let mut incident_id = use_signal(|| linked_incident.clone().map(|(id, _section)| id));
    let mut incident_section =
        use_signal(|| linked_incident.clone().and_then(|(_id, section)| section));
    let mut session_text = use_signal(|| {
        linked_session
            .clone()
            .map(|(id, _section)| id)
            .unwrap_or_default()
    });
    let mut session_id = use_signal(|| linked_session.clone().map(|(id, _section)| id));
    let mut session_section =
        use_signal(|| linked_session.clone().and_then(|(_id, section)| section));
    let mut sla_text = use_signal(|| {
        linked_sla
            .clone()
            .map(|(id, _section)| id)
            .unwrap_or_default()
    });
    let mut sla_id = use_signal(|| linked_sla.clone().map(|(id, _section)| id));
    let mut sla_section =
        use_signal(|| linked_sla.clone().and_then(|(_id, section)| section));
    let mut team_text = use_signal(|| {
        linked_team
            .clone()
            .map(|(id, _section)| id)
            .unwrap_or_default()
    });
    let mut team_id = use_signal(|| linked_team.clone().map(|(id, _section)| id));
    let mut team_section =
        use_signal(|| linked_team.clone().and_then(|(_id, section)| section));
    let mut portal_text = use_signal(|| linked_portal.clone().unwrap_or_default());
    let mut portal_id = use_signal(|| linked_portal.clone());
    let mut portal_ticket = use_signal(|| linked_portal_ticket.clone());
    let desk_new = use_signal(|| linked_desk_new.clone());
    let customer_id = use_signal(|| linked_customer_portal.clone());
    let source_new = use_signal(|| linked_source_new.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let mut seen_tick = use_signal(|| route_tick);
    let mut pending_route = use_signal(|| None::<(Screen, Option<Link>)>);
    let prev_entry = seen_entry.read().clone();
    if prev_entry != entry || *seen_tick.read() != route_tick {
        seen_tick.set(route_tick);
        if prev_entry != entry {
            seen_entry.set(entry.clone());
        }
        let current = *screen.peek();
        let current_link = match current {
            Screen::Ticket => ticket_id
                .peek()
                .clone()
                .map(|id| Link::Ticket(id, ticket_section.peek().clone())),
            Screen::Desk => Some(Link::DeskList),
            Screen::Case => Some(Link::CaseList),
            Screen::Incidents => Some(Link::IncidentList),
            Screen::Sessions => Some(Link::SessionList),
            Screen::Sla => Some(Link::SlaList),
            Screen::Portal => Some(Link::PortalList(portal_ticket.peek().clone())),
            Screen::DeskRecord => desk_id
                .peek()
                .clone()
                .map(|id| Link::Desk(id, desk_section.peek().clone())),
            Screen::DeskNew => desk_new
                .peek()
                .clone()
                .map(|(kind, from)| Link::DeskNew { kind, from }),
            Screen::SourceNew => source_new
                .peek()
                .clone()
                .map(|(kind, id, version)| Link::SourceNew { kind, id, version }),
            Screen::CaseRecord => case_id
                .peek()
                .clone()
                .map(|id| Link::Case(id, case_section.peek().clone())),
            Screen::Incident => incident_id
                .peek()
                .clone()
                .map(|id| Link::Incident(id, incident_section.peek().clone())),
            Screen::Session => session_id
                .peek()
                .clone()
                .map(|id| Link::Session(id, session_section.peek().clone())),
            Screen::SlaRecord => sla_id
                .peek()
                .clone()
                .map(|id| Link::Sla(id, sla_section.peek().clone())),
            Screen::ServiceTeamRecord => team_id
                .peek()
                .clone()
                .map(|id| Link::ServiceTeam(id, team_section.peek().clone())),
            Screen::PortalRecord => portal_id.peek().clone().map(Link::PortalRecord),
            Screen::CustomerPortal => Some(Link::CustomerPortalList),
            Screen::CustomerPortalRecord => {
                customer_id.peek().clone().map(Link::CustomerPortal)
            }
            Screen::RoleChoice => match &prev_entry {
                Entry::Link(link) => Some(link.clone()),
                _ => None,
            },
            _ => None,
        };
        match route_action(
            current,
            current_link.as_ref(),
            *desk_dirty.peek(),
            &prev_entry,
            &entry,
        ) {
            RouteAction::Stay => {}
            RouteAction::Apply(target, link) => {
                screen.set(target);
                apply_link(
                    link,
                    ticket_text,
                    ticket_id,
                    ticket_section,
                    desk_text,
                    desk_id,
                    desk_section,
                    case_text,
                    case_id,
                    case_section,
                    incident_text,
                    incident_id,
                    incident_section,
                    session_text,
                    session_id,
                    session_section,
                    sla_text,
                    sla_id,
                    sla_section,
                    team_text,
                    team_id,
                    team_section,
                    portal_text,
                    portal_id,
                    portal_ticket,
                    desk_new,
                    customer_id,
                    source_new,
                );
            }
            RouteAction::Defer(target, link) => {
                pending_route.set(Some((target, link)));
                desk_pending.set(true);
            }
        }
    }
    let go = Callback::new(move |target: Screen| {
        if target != Screen::DeskNew && *desk_guard.dirty.peek() {
            pending_route.set(Some((target, None)));
            desk_guard.pending.set(true);
        } else {
            screen.set(target);
        }
    });
    use_effect(move || {
        if *desk_guard.release.read() > 0 {
            if let Some((target, link)) = pending_route.write().take() {
                screen.set(target);
                apply_link(
                    link,
                    ticket_text,
                    ticket_id,
                    ticket_section,
                    desk_text,
                    desk_id,
                    desk_section,
                    case_text,
                    case_id,
                    case_section,
                    incident_text,
                    incident_id,
                    incident_section,
                    session_text,
                    session_id,
                    session_section,
                    sla_text,
                    sla_id,
                    sla_section,
                    team_text,
                    team_id,
                    team_section,
                    portal_text,
                    portal_id,
                    portal_ticket,
                    desk_new,
                    customer_id,
                    source_new,
                );
            }
        }
    });
    let active = *screen.read();
    let ticket_value = ticket_text.read().clone();
    let open_ticket = ticket_id.read().clone();
    let open_ticket_section = ticket_section.read().clone();
    let desk_value = desk_text.read().clone();
    let open_desk = desk_id.read().clone();
    let open_desk_section = desk_section.read().clone();
    let case_value = case_text.read().clone();
    let open_case = case_id.read().clone();
    let open_case_section = case_section.read().clone();
    let incident_value = incident_text.read().clone();
    let open_incident = incident_id.read().clone();
    let open_incident_section = incident_section.read().clone();
    let session_value = session_text.read().clone();
    let open_session = session_id.read().clone();
    let open_session_section = session_section.read().clone();
    let sla_value = sla_text.read().clone();
    let open_sla = sla_id.read().clone();
    let open_sla_section = sla_section.read().clone();
    let team_value = team_text.read().clone();
    let open_team = team_id.read().clone();
    let open_team_section = team_section.read().clone();
    let portal_value = portal_text.read().clone();
    let open_portal = portal_id.read().clone();
    let open_portal_ticket = portal_ticket.read().clone();
    let open_portal_ticket_key = open_portal_ticket.clone().unwrap_or_default();
    let open_desk_new = desk_new.read().clone();
    let open_customer_portal = customer_id.read().clone();
    let open_source_new = source_new.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Support record link unavailable",
                    h2 { class: "sup-h2", "Record link unavailable" }
                    p { class: "sup-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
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
        Screen::Tickets => rsx! {
            div { key: "{active.key()}-{tenant}",
                TicketsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Ticket => {
            if let Some(id) = &open_ticket {
                rsx! {
                    div { key: "sup-ticket-{tenant}-{id}",
                        TicketView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_ticket_section.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Desk => rsx! {
            div { key: "{active.key()}-{tenant}",
                DeskView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::DeskRecord => {
            if let Some(id) = &open_desk {
                rsx! {
                    div { key: "sup-desk-record-{tenant}-{id}",
                        DeskRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_desk_section.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::DeskNew => {
            if let Some((kind, from)) = &open_desk_new {
                rsx! {
                    div { key: "sup-desk-new-{tenant}-{kind}-{from}",
                        DeskNewView { port: view.clone(), slug: slug.clone(), kind: kind.clone(), from: from.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::SourceNew => {
            if let Some((kind, id, version)) = &open_source_new {
                rsx! {
                    div { key: "sup-source-new-{tenant}-{kind}-{id}-{version}",
                        SourceNewView { port: view.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone(), version: version.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Case => rsx! {
            div { key: "{active.key()}-{tenant}",
                CaseView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::CaseRecord => {
            if let Some(id) = &open_case {
                rsx! {
                    div { key: "sup-case-record-{tenant}-{id}",
                        CaseRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_case_section.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Incidents => rsx! {
            div { key: "{active.key()}-{tenant}",
                IncidentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Incident => {
            if let Some(id) = &open_incident {
                rsx! {
                    div { key: "sup-incident-{tenant}-{id}",
                        IncidentView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_incident_section.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Sessions => rsx! {
            div { key: "{active.key()}-{tenant}",
                SessionsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Session => {
            if let Some(id) = &open_session {
                rsx! {
                    div { key: "sup-session-{tenant}-{id}",
                        SessionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_session_section.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Sla => rsx! {
            div { key: "{active.key()}-{tenant}",
                SlaView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::SlaRecord => {
            if let Some(id) = &open_sla {
                rsx! {
                    div { key: "sup-sla-record-{tenant}-{id}",
                        SlaRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_sla_section.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Portal => rsx! {
            div { key: "sup-portal-{tenant}-{open_portal_ticket_key}",
                PortalView { port: view.clone(), slug: slug.clone(), ticket: open_portal_ticket.clone() }
            }
        },
        Screen::PortalRecord => {
            if let Some(id) = &open_portal {
                rsx! {
                    div { key: "sup-portal-record-{tenant}-{id}",
                        PortalRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::ServiceTeams => rsx! {
            div { key: "{active.key()}-{tenant}",
                ServiceTeamsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ServiceTeamRecord => {
            if let Some(id) = &open_team {
                rsx! {
                    div { key: "sup-service-team-record-{tenant}-{id}",
                        ServiceTeamRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_team_section.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::CustomerPortal => rsx! {
            div { key: "{active.key()}-{tenant}",
                CustomerPortalView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::CustomerPortalRecord => {
            if let Some(id) = &open_customer_portal {
                rsx! {
                    div { key: "sup-customer-portal-record-{tenant}-{id}",
                        CustomerPortalRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == context.company() => rsx! {
                    div { key: "{Screen::RoleChoice.key()}-{tenant}-{user}-{role.next}-{role.changed}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        section { class: "sup-card", aria_label: "Support work role link unavailable",
                            h2 { class: "sup-h2", "Work role link unavailable" }
                            p { class: "sup-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
    };
    rsx! {
        nav { class: "sup-actions", aria_label: "Support screens",
            for tabbed in Screen::all() {
                button {
                    key: "{tabbed.key()}",
                    class: if tabbed == active { "sup-btn" } else { "sup-btn sup-btn-ghost" },
                    type: "button",
                    aria_pressed: if tabbed == active { "true" } else { "false" },
                    onclick: move |_| go.call(tabbed),
                    "{tabbed.label()}"
                }
            }
        }
        if active.ticket_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Ticket lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-ticket",
                        "Ticket ID"
                        input {
                            id: "sup-lookup-ticket",
                            class: "sup-input",
                            type: "text",
                            value: "{ticket_value}",
                            placeholder: "Ticket ID",
                            aria_label: "Ticket ID",
                            oninput: move |evt| ticket_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = ticket_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        ticket_id.set(Some(query));
                                        ticket_section.set(None);
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&ticket_value),
                        onclick: move |_| {
                            let query = ticket_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                ticket_id.set(Some(query));
                                ticket_section.set(None);
                            }
                        },
                        "Open ticket"
                    }
                }
            }
        }
        if active.desk_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Desk record lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-desk",
                        "Desk ticket ID"
                        input {
                            id: "sup-lookup-desk",
                            class: "sup-input",
                            type: "text",
                            value: "{desk_value}",
                            placeholder: "Desk ticket ID",
                            aria_label: "Desk ticket ID",
                            oninput: move |evt| desk_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = desk_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        desk_id.set(Some(query));
                                        desk_section.set(None);
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&desk_value),
                        onclick: move |_| {
                            let query = desk_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                desk_id.set(Some(query));
                                desk_section.set(None);
                            }
                        },
                        "Open desk record"
                    }
                }
            }
        }
        if active.case_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Case record lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-case",
                        "Case ID"
                        input {
                            id: "sup-lookup-case",
                            class: "sup-input",
                            type: "text",
                            value: "{case_value}",
                            placeholder: "Case ID",
                            aria_label: "Case ID",
                            oninput: move |evt| case_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = case_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        case_id.set(Some(query));
                                        case_section.set(None);
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&case_value),
                        onclick: move |_| {
                            let query = case_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                case_id.set(Some(query));
                                case_section.set(None);
                            }
                        },
                        "Open case record"
                    }
                }
            }
        }
        if active.incident_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Incident lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-incident",
                        "Incident ID"
                        input {
                            id: "sup-lookup-incident",
                            class: "sup-input",
                            type: "text",
                            value: "{incident_value}",
                            placeholder: "Incident ID",
                            aria_label: "Incident ID",
                            oninput: move |evt| incident_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = incident_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        incident_id.set(Some(query));
                                        incident_section.set(None);
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&incident_value),
                        onclick: move |_| {
                            let query = incident_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                incident_id.set(Some(query));
                                incident_section.set(None);
                            }
                        },
                        "Open incident"
                    }
                }
            }
        }
        if active.session_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Session lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-session",
                        "Session ID"
                        input {
                            id: "sup-lookup-session",
                            class: "sup-input",
                            type: "text",
                            value: "{session_value}",
                            placeholder: "Session ID",
                            aria_label: "Session ID",
                            oninput: move |evt| session_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = session_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        session_id.set(Some(query));
                                        session_section.set(None);
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&session_value),
                        onclick: move |_| {
                            let query = session_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                session_id.set(Some(query));
                                session_section.set(None);
                            }
                        },
                        "Open session"
                    }
                }
            }
        }
        if active.sla_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "SLA record lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-sla",
                        "SLA policy ID"
                        input {
                            id: "sup-lookup-sla",
                            class: "sup-input",
                            type: "text",
                            value: "{sla_value}",
                            placeholder: "SLA policy ID",
                            aria_label: "SLA policy ID",
                            oninput: move |evt| sla_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = sla_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        sla_id.set(Some(query));
                                        sla_section.set(None);
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&sla_value),
                        onclick: move |_| {
                            let query = sla_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                sla_id.set(Some(query));
                                sla_section.set(None);
                            }
                        },
                        "Open SLA record"
                    }
                }
            }
        }
        if active.portal_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Portal record lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-portal",
                        "Portal ID"
                        input {
                            id: "sup-lookup-portal",
                            class: "sup-input",
                            type: "text",
                            value: "{portal_value}",
                            placeholder: "Portal ID",
                            aria_label: "Portal ID",
                            oninput: move |evt| portal_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = portal_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        portal_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&portal_value),
                        onclick: move |_| {
                            let query = portal_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                portal_id.set(Some(query));
                            }
                        },
                        "Open portal record"
                    }
                }
            }
        }
        if active.service_team_lookup() {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Service team record lookup",
                    h2 { class: "sup-h2", "{active.label()}" }
                    label { class: "sup-form-label", r#for: "sup-lookup-service-team",
                        "Service team ID"
                        input {
                            id: "sup-lookup-service-team",
                            class: "sup-input",
                            type: "text",
                            value: "{team_value}",
                            placeholder: "Service team ID",
                            aria_label: "Service team ID",
                            oninput: move |evt| team_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = team_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        team_id.set(Some(query));
                                        team_section.set(None);
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: !lookup_ready(&team_value),
                        onclick: move |_| {
                            let query = team_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                team_id.set(Some(query));
                                team_section.set(None);
                            }
                        },
                        "Open service team record"
                    }
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Entry, Gate, Link, RouteAction, Screen, account_login_href, case_query_ok,
        case_section_ok, clean_id, continued_entry, entry_for, entry_path, follow, gate,
        launch_entry_for, login_expired,
        login_next, login_path, lookup_ready, port_scope, route_action,
        desk_query_ok, desk_section_ok, incident_query_ok, incident_section_ok, portal_query_ok,
        role_row_key, session_query_ok,
        service_team_query_ok, service_team_section_ok, sla_query_ok, sla_section_ok,
        ticket_query_ok, ticket_section_ok,
        session_section_ok, support_upload_ok, tenant_key,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 17);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_needs_bounded_nonblank_id() {
        assert!(lookup_ready("ticket-1"));
        assert!(lookup_ready("  ticket-1  "));
        assert!(!lookup_ready(""));
        assert!(!lookup_ready("   "));
        assert!(!lookup_ready("ticket\n1"));
        assert!(!lookup_ready("ticket 1"));
        assert!(!lookup_ready(&"x".repeat(201)));
        assert!(lookup_ready(&"x".repeat(200)));
        assert_eq!(clean_id("  ticket-1  ").as_deref(), Some("ticket-1"));
        assert_eq!(clean_id("ticket 1"), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/support/acme/ticket/ticket-1".to_owned())),
            Entry::Link(Link::Ticket("ticket-1".to_owned(), None))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/desk/ticket-1".to_owned())),
            Entry::Link(Link::Desk("ticket-1".to_owned(), None))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/case/ticket-1".to_owned())),
            Entry::Link(Link::Case("ticket-1".to_owned(), None))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/incident/incident-1".to_owned())),
            Entry::Link(Link::Incident("incident-1".to_owned(), None))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/session/session-1".to_owned())),
            Entry::Link(Link::Session("session-1".to_owned(), None))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/portal/portal-1".to_owned())),
            Entry::Link(Link::PortalRecord("portal-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/ticket/ticket-1?tab=pay".to_owned())
            ),
            Entry::Link(Link::Ticket("ticket-1".to_owned(), None))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/support/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/support/other/ticket/ticket-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/ticket/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/ticket".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support//acme/ticket/ticket-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/ticket/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/support/acme/ticket/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn direct_links_denied_with_stale_support_case_scope() {
        for kind in ["ticket", "desk", "case", "incident", "session", "portal"] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!("/support/other/{kind}/record-1"))
                ),
                Entry::Unavailable,
                "{kind}"
            );
            assert_eq!(
                entry_for(
                    "other",
                    Some(format!("/support/acme/{kind}/record-1"))
                ),
                Entry::Unavailable,
                "{kind}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/other/case/case-1?tab=activity".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/other/desk-new?kind=service&from=req-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/support/ACME/case/case-1".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn support_evidence_upload_guard_allows_only_same_base_support_content_paths() {
        let base = "https://acme.example.test";
        let good = "https://acme.example.test/api/v1/holdings/acme/support-attachments/uploads/intent-1/content";
        assert!(support_upload_ok(base, "acme", good));
        assert!(support_upload_ok(
            "",
            "acme",
            "/api/v1/holdings/acme/support-attachments/uploads/intent-1/content"
        ));
        for denied in [
            "https://evil.example.test/api/v1/holdings/acme/support-attachments/uploads/intent-1/content",
            "https://acme.example.test/api/v1/holdings/acme/support-attachments/uploads/intent-1/content?x=1",
            "https://acme.example.test/api/v1/holdings/acme/support-attachments/uploads/intent-1/content#x",
            "https://acme.example.test/api/v1/holdings/acme/support-attachments/uploads/../content",
            "https://acme.example.test/api/v1/holdings/acme/support-attachments/uploads/%2e%2e/content",
            "https://acme.example.test/api/v1/holdings/acme/support/uploads/intent-1/content",
            "https://acme.example.test/api/v1/holdings/northstar/support-attachments/uploads/intent-1/content",
        ] {
            assert!(!support_upload_ok(base, "acme", denied), "{denied}");
        }
        assert!(!support_upload_ok(base, "", good));
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains(
            ".with_upload_transport(support_bytes(scope.base.clone(), scope.slug.clone()))"
        ));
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
    fn login_alias_is_exact_and_reaches_the_form_without_a_scope() {
        assert!(login_path(Some("/login")));
        assert!(login_path(Some("/login?reason=sign_in")));
        assert!(login_path(Some("/login?next=%2Fsupport%2Facme%2Fticket%2Ft1#top")));
        assert!(login_path(Some("/login?connection=not-a-directory")));
        for route in [
            "/login/",
            "/loginx",
            "/LOGIN",
            "/login/extra",
            "/support/acme/login",
            "/support/other/login",
            "",
            "/",
        ] {
            assert!(!login_path(Some(route)), "{route}");
        }
        assert!(!login_path(None));
        assert_eq!(
            entry_for("acme", Some("/support/other/ticket/ticket-1".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let login_at = mount.find("login_path(raw.as_deref())").expect("login alias");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        assert!(login_at < gate_at && gate_at < port);
        assert!(mount.contains("return sign_in_required();"));
        assert!(source.contains("erpx_ui::Login"));
        assert!(source.contains("live_front_access"));
        assert!(source.contains("account_origin()"));
        assert!(source.contains("next: next,"));
        assert!(source.contains("session_expired: expired,"));
        assert!(source.contains("login_next(raw.as_deref())"));
        assert!(source.contains("account_login_href(next)"));
    }

    #[test]
    fn login_alias_unwraps_next_and_marks_session_expired() {
        let signed_in = "/login?reason=sign_in&next=%2Fsupport%2Facme%2Fticket%2Ft1";
        assert_eq!(
            login_next(Some(signed_in)).as_deref(),
            Some("/support/acme/ticket/t1")
        );
        assert_eq!(login_expired(Some(signed_in)), Some(true));
        assert_eq!(
            login_next(Some("/login?next=%2Fsupport%2Facme&reason=sign_in")).as_deref(),
            Some("/support/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fsupport%2Facme#top")).as_deref(),
            Some("/support/acme")
        );
        assert_eq!(
            login_next(Some("/login?n%65xt=%2Fsupport%2Facme")).as_deref(),
            Some("/support/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fsupport%2Facme%23top")).as_deref(),
            Some("/support/acme#top")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fsupport%2Facme%3Ftab%3Dvisits")).as_deref(),
            Some("/support/acme?tab=visits")
        );
        assert_eq!(
            login_next(Some("/support/acme/ticket/t1")).as_deref(),
            Some("/support/acme/ticket/t1")
        );
        assert_eq!(login_expired(Some("/support/acme?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login")), None);
        assert_eq!(login_next(Some("/login?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login?next=")), None);
        assert_eq!(login_next(Some("/login#next=%2Fsupport%2Facme")), None);
        assert_eq!(
            login_next(Some("/login?next=%2Fsupport%2Facme&next=%2Flogin")),
            None
        );
        assert_eq!(
            login_expired(Some("/login?reason=sign_in&reason=other&next=%2Fsupport%2Facme")),
            None
        );
        assert_eq!(login_expired(Some("/login?reason=other")), None);
        assert_eq!(login_expired(Some("/login")), None);
        assert_eq!(login_next(None), None);
        assert_eq!(login_expired(None), None);
        let evil = login_next(Some("/login?next=https%3A%2F%2Fevil.example%2Flogin"))
            .expect("decoded next");
        assert_eq!(evil, "https://evil.example/login");
        assert!(!erpx_ui::valid_return_path(&evil));
        let blocked = login_next(Some("/login?next=%2Flogin%3Fnext%3D%252Fsupport%252Facme"))
            .expect("decoded next");
        assert_eq!(blocked, "/login?next=%2Fsupport%2Facme");
        assert_eq!(
            account_login_href(Some(blocked)),
            "https://account-dev-erpx.jesadakorn.com/login"
        );
    }

    #[test]
    fn account_login_href_carries_only_validated_support_returns() {
        let origin = crate::select::ACCOUNT_ORIGIN;
        assert_eq!(
            account_login_href(Some("/support/acme/ticket/t1".to_owned())),
            format!("{origin}/login?next=/support/acme/ticket/t1")
        );
        assert_eq!(
            account_login_href(Some("/support/acme/ticket/t1?tab=visits".to_owned())),
            format!("{origin}/login?next=/support/acme/ticket/t1%3Ftab%3Dvisits")
        );
        assert_eq!(
            account_login_href(login_next(Some(
                "/login?next=%2Fsupport%2Facme%2Fticket%2Ft1"
            ))),
            format!("{origin}/login?next=/support/acme/ticket/t1")
        );
        for rejected in [
            None,
            Some(String::new()),
            Some("https://evil.example/login".to_owned()),
            Some("//evil.example/login".to_owned()),
            Some("/login".to_owned()),
            Some("/login?next=%2Fsupport%2Facme".to_owned()),
            Some("/sso/authorize".to_owned()),
            Some("/api/auth/sign-in".to_owned()),
            Some("/product-entry".to_owned()),
            Some("/%6cogin".to_owned()),
            Some("/login%2fextra".to_owned()),
            Some("/%73so/authorize".to_owned()),
            Some("/support/acme/ticket/t1?token=secret".to_owned()),
            Some("/support/acme/ticket/t1?code=secret".to_owned()),
            Some("/support/acme/ticket/t1?state=secret".to_owned()),
            Some("/support/acme/ticket/t1?session_token=secret".to_owned()),
            Some("/support/acme/ticket/t1?error=secret".to_owned()),
            Some("/support/acme/ticket/t1?%74oken=secret".to_owned()),
            Some("/support/acme/ticket/t1?Token=secret".to_owned()),
            Some("/has space".to_owned()),
            Some("relative/path".to_owned()),
        ] {
            assert_eq!(
                account_login_href(rejected.clone()),
                format!("{origin}/login"),
                "{rejected:?}"
            );
        }
        assert_eq!(account_login_href(Some("/".to_owned())), format!("{origin}/login?next=/"));
    }

    #[test]
    fn denied_or_changed_context_never_opens_the_gate() {
        let live =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("live");
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("fallback");
        let changed =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("changed");
        let denied =
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), true);
        assert_eq!(denied, Err(()));
        assert_eq!(gate(denied.ok().flatten()), Gate::SignInRequired);
        let denied_fallback = crate::select::resolve_context(None, Some(fallback.clone()), true);
        assert_eq!(gate(denied_fallback.ok().flatten()), Gate::SignInRequired);
        let contested =
            crate::select::resolve_context(Some(changed), Some(fallback.clone()), false);
        assert_eq!(gate(contested.ok().flatten()), Gate::SignInRequired);
        let opened =
            crate::select::resolve_context(Some(live), Some(fallback), false).expect("agreeing");
        let Gate::Open(open) = gate(opened) else {
            panic!("agreeing context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_support_fetch() {
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let stand_at = mount
            .find("crate::select::stand(\"SUPPORT\")")
            .expect("stand");
        let fallback_at = mount
            .find("crate::select::context(\"SUPPORT\")")
            .expect("fallback");
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let resolve_at = mount
            .find("crate::select::resolve_context(held_context, fallback, denied)")
            .expect("resolve");
        assert!(
            !mount.contains("crate::select::live_context"),
            "mount-only live snapshot must not return"
        );
        assert!(!source[..start].contains("fn live_context"));
        assert!(!source[..start].contains("fn company_selector"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        let user_at = mount.find(".with_context_user(user_id.clone())").expect("user");
        let view = mount.find("HomeView").expect("view");
        assert!(
            stand_at < fallback_at
                && fallback_at < boot
                && boot < resolve_at
                && resolve_at < gate_at
                && gate_at < port
                && port < user_at
                && user_at < view
        );
        let resolved = &mount[resolve_at..gate_at];
        assert!(resolved.contains(".ok()") && resolved.contains(".flatten()"));
        assert!(mount.contains(".with_context(scope.context.clone())"));
        assert!(source.contains("Sign in required"));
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
            Some("sales".to_owned()),
        )
        .expect("department");
        let scoped = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("bangkok".to_owned()),
            Some("sales".to_owned()),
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
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let tenant = tenant_key(&context);"));
        assert_eq!(mount.matches("key: \"{active.key()}-{tenant}\"").count(), 9);
        assert!(mount.contains("key: \"sup-portal-{tenant}-{open_portal_ticket_key}\""));
        assert!(mount.contains("key: \"sup-ticket-{tenant}-{id}\""));
        assert!(mount.contains("key: \"sup-desk-new-{tenant}-{kind}-{from}\""));
        assert!(mount.contains("key: \"sup-customer-portal-record-{tenant}-{id}\""));
        assert!(
            !mount.contains("key: \"{active.key()}\","),
            "unscoped screen key must not return"
        );
    }

    #[test]
    fn role_choice_remounts_on_tenant_switch_so_pending_read_and_pick_die() {
        let base = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("base");
        let branch = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("north".to_owned()),
            None,
        )
        .expect("branch");
        let reassigned =
            erpx_client::Context::new("co-acme", "as-9", 4, 2, None, None).expect("reassigned");
        assert_ne!(tenant_key(&base), tenant_key(&branch));
        assert_ne!(tenant_key(&base), tenant_key(&reassigned));
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let role_at = mount.find("Screen::RoleChoice => rsx!").expect("role mount");
        let role_mount = &mount[role_at..];
        assert!(mount.contains("let user = held_user.clone().unwrap_or_default();"));
        assert!(
            role_mount.contains(
                "key: \"{Screen::RoleChoice.key()}-{tenant}-{user}-{role.next}-{role.changed}\""
            )
        );
        assert!(!role_mount.contains("key: \"{Screen::RoleChoice.key()}-{tenant}\""));
        assert!(role_mount.contains("RoleChoiceView"));
    }

    #[test]
    fn entry_path_accepts_support_deep_links_only() {
        for path in [
            "/support/local",
            "/support/local/desk-new",
            "/support/local/ticket/supbrowser-desk-1",
            "/support/acme/desk/req-1",
            "/support/acme/case/case-1",
            "/support/acme/incident/inc-1",
            "/support/acme/session/ses-1",
            "/support/acme/portal/por-1",
        ] {
            assert!(entry_path(path), "{path}");
        }
        for path in [
            "/support",
            "/support/",
            "/support/local/unknown/req-1",
            "/support/local/ticket/",
            "/support/local/ticket/a/b",
            "/support/ACME/ticket/req-1",
            "/dom/support/local/ticket/req-1",
            "/support/local/desk-new/extra",
        ] {
            assert!(!entry_path(path), "{path}");
        }
    }

    #[test]
    fn desk_new_entry_parses_valid_kind_and_from_and_fails_closed() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=service&from=req-1".to_owned())
            ),
            Entry::Link(Link::DeskNew {
                kind: "service".to_owned(),
                from: "req-1".to_owned(),
            })
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?from=req-1&kind=equipment".to_owned())
            ),
            Entry::Link(Link::DeskNew {
                kind: "equipment".to_owned(),
                from: "req-1".to_owned(),
            })
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/desk-new".to_owned())),
            Entry::Link(Link::DeskNew {
                kind: "purchase".to_owned(),
                from: String::new(),
            })
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=purchase".to_owned())
            ),
            Entry::Link(Link::DeskNew {
                kind: "purchase".to_owned(),
                from: String::new(),
            })
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=bogus&from=req-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=service&from=has space".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/support/acme/desk-new?kind=service&from={}",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/other/desk-new?kind=service&from=req-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=service&kind=equipment".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=service&from=req-1&from=req-2".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=service&%6bind=equipment".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/desk-new?kind=service&from=req-1&%66rom=req-2".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn source_new_entry_parses_asset_handoff_and_fails_closed() {
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=5&new=1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::SourceNew {
                kind: "asset".to_owned(),
                id: "ast1".to_owned(),
                version: "5".to_owned(),
            })
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/support?sourceKind=asset&sourceId=ast%201%26x&sourceVersion=3&new=1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::SourceNew {
                kind: "asset".to_owned(),
                id: "ast 1&x".to_owned(),
                version: "3".to_owned(),
            })
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/support".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/other/support?sourceKind=asset&sourceId=ast1&sourceVersion=5&new=1"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        for raw in [
            "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=5",
            "/holdings/acme/support?sourceKind=bogus&sourceId=ast1&sourceVersion=5&new=1",
            "/holdings/acme/support?sourceKind=asset&sourceId=&sourceVersion=5&new=1",
            "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=0&new=1",
            "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=three&new=1",
            "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=9007199254740992&new=1",
            "/holdings/acme/support?sourceKind=asset&sourceId=ast%zz&sourceVersion=5&new=1",
            "/holdings/acme/support?sourceKind=asset&sourceKind=asset&sourceId=ast1&sourceVersion=5&new=1",
            "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceId=ast2&sourceVersion=5&new=1",
            "/holdings/acme/support?sourceKind=asset&%73ourceId=ast1&sourceId=ast2&sourceVersion=5&new=1",
            "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=5&sourceVersion=6&new=1",
            "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=5&new=1&new=0",
            "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=5&new=1&new=1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(entry_path("/holdings/acme/support"));
        assert!(!entry_path("/holdings/ACME/support"));
        let linked = entry_for(
            "acme",
            Some(
                "/holdings/acme/support?sourceKind=asset&sourceId=ast1&sourceVersion=5&new=1"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&Entry::Nav, &linked),
            Some((
                Screen::SourceNew,
                Some(Link::SourceNew {
                    kind: "asset".to_owned(),
                    id: "ast1".to_owned(),
                    version: "5".to_owned(),
                })
            ))
        );
        assert_eq!(Screen::SourceNew.key(), "sup-source-new");
        assert_eq!(Screen::SourceNew.label(), "New linked report");
        assert!(!Screen::all().contains(&Screen::SourceNew));
    }

    #[test]
    fn entry_path_rejects_bad_desk_new_and_portal_selectors() {
        for raw in [
            "/support/acme/desk-new?kind=bogus",
            "/support/acme/desk-new?kind=service&from=has space",
            "/support/acme/desk-new?kind=service&kind=equipment",
            "/support/acme/desk-new?kind=service&from=req-1&from=req-2",
            "/support/acme/desk-new?kind=service&%6bind=equipment",
            "/support/acme/desk-new?kind=service&from=req-1&%66rom=req-2",
            "/customer-portal/acme/tickets?ticket=pb1",
            "/customer-portal/acme/tickets#other-anchor",
            "/customer-portal/acme/tickets#support-ticket-",
            "/customer-portal/acme/tickets#support-ticket-has space",
            "/dom/customer-portal/acme/tickets?ticket=pb1",
        ] {
            assert!(!entry_path(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!entry_path(&format!(
            "/support/acme/desk-new?kind=service&from={}",
            "x".repeat(201)
        )));
        for raw in [
            "/support/acme/desk-new",
            "/support/acme/desk-new?kind=service&from=req-1",
            "/support/acme/desk-new?kind=service",
            "/support/acme/desk-new#top?kind=bogus",
            "/support/acme/desk-new#x?kind=service&from=req-1",
            "/customer-portal/acme/tickets",
            "/customer-portal/acme/tickets#support-ticket-pb1",
            "/dom/customer-portal/acme/tickets#support-ticket-pb1",
        ] {
            assert!(entry_path(raw), "{raw}");
        }
        for raw in [
            "/support/acme/desk-new#top?kind=bogus",
            "/support/acme/desk-new#x?kind=service&from=req-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::DeskNew {
                    kind: "purchase".to_owned(),
                    from: String::new(),
                }),
                "{raw}"
            );
        }
    }

    #[test]
    fn standalone_mounts_desk_new_behind_the_gate() {
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        let desk_new = mount.find("DeskNewView").expect("desk new view");
        assert!(gate_at < port && port < desk_new);
        assert!(mount.contains("Link::DeskNew"));
        assert!(mount.contains("Screen::DeskNew"));
        assert_eq!(Screen::DeskNew.key(), "sup-desk-new");
        assert_eq!(Screen::DeskNew.label(), "New desk request");
        assert!(!Screen::all().contains(&Screen::DeskNew));
    }

    #[test]
    fn second_window_opens_shell_sla_and_service_team_routes_only_in_its_workspace() {
        assert_eq!(
            entry_for("acme", Some("/support/acme/sla/sla-1".to_owned())),
            Entry::Link(Link::Sla("sla-1".to_owned(), None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/service-teams/team-1".to_owned())
            ),
            Entry::Link(Link::ServiceTeam("team-1".to_owned(), None))
        );
        assert_eq!(
            entry_for("acme", Some("/support/other/sla/sla-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "other",
                Some("/support/acme/service-teams/team-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert!(entry_path("/support/acme/sla/sla-1"));
        assert!(entry_path("/support/acme/service-teams/team-1"));
        assert_eq!(Screen::SlaRecord.key(), "sup-sla-record");
        assert_eq!(Screen::ServiceTeamRecord.key(), "sup-service-team-record");
        assert!(Screen::all().contains(&Screen::SlaRecord));
        assert!(Screen::all().contains(&Screen::ServiceTeamRecord));
    }

    #[test]
    fn ticket_sla_and_service_team_records_carry_exact_section_and_reject_bad_sections() {
        assert!(ticket_section_ok("overview"));
        assert!(!ticket_section_ok(""));
        assert!(!ticket_section_ok("history"));
        assert!(!ticket_section_ok("Overview"));
        assert!(sla_section_ok("overview"));
        assert!(!sla_section_ok("history"));
        assert!(service_team_section_ok("overview"));
        assert!(!service_team_section_ok("history"));
        for kind in ["ticket", "sla", "service-teams"] {
            let base = format!("/support/acme/{kind}/record-1");
            assert!(ticket_query_ok(&base));
            assert!(sla_query_ok(&base));
            assert!(service_team_query_ok(&base));
            assert!(ticket_query_ok(&format!("{base}?recordSection=overview")));
            assert!(!ticket_query_ok(&format!("{base}?recordSection=history")));
            assert!(!sla_query_ok(&format!("{base}?recordSection=history")));
            assert!(!service_team_query_ok(&format!("{base}?recordSection=history")));
            assert!(!ticket_query_ok(&format!("{base}?section=")));
            assert!(!ticket_query_ok(&format!("{base}?recordSection=%zz")));
            assert!(!ticket_query_ok(&format!("{base}?recordSection=over+view")));
        }
        let kinds: [(&str, &str, Link, Link, Screen); 3] = [
            (
                "ticket",
                "ticket-1",
                Link::Ticket("ticket-1".to_owned(), None),
                Link::Ticket("ticket-1".to_owned(), Some("overview".to_owned())),
                Screen::Ticket,
            ),
            (
                "sla",
                "sla-1",
                Link::Sla("sla-1".to_owned(), None),
                Link::Sla("sla-1".to_owned(), Some("overview".to_owned())),
                Screen::SlaRecord,
            ),
            (
                "service-teams",
                "team-1",
                Link::ServiceTeam("team-1".to_owned(), None),
                Link::ServiceTeam("team-1".to_owned(), Some("overview".to_owned())),
                Screen::ServiceTeamRecord,
            ),
        ];
        for (kind, id, plain, sectioned, screen) in kinds {
            let base = format!("/support/acme/{kind}/{id}");
            assert_eq!(
                entry_for("acme", Some(base.clone())),
                Entry::Link(plain.clone()),
                "{base}"
            );
            assert_eq!(
                entry_for("acme", Some(format!("{base}?recordSection=overview"))),
                Entry::Link(plain.clone()),
                "{base}"
            );
            assert_eq!(
                entry_for("acme", Some(format!("{base}/overview"))),
                Entry::Link(sectioned.clone()),
                "{base}"
            );
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!("{base}/overview?recordSection=overview&tab=activity"))
                ),
                Entry::Link(sectioned.clone()),
                "{base}"
            );
            assert_eq!(
                follow(&Entry::Nav, &Entry::Link(sectioned.clone())),
                Some((screen, Some(sectioned.clone())))
            );
            assert_eq!(
                route_action(screen, Some(&plain), false, &Entry::Nav, &Entry::Link(sectioned.clone())),
                RouteAction::Apply(screen, Some(sectioned.clone()))
            );
            assert_eq!(
                route_action(
                    screen,
                    Some(&plain),
                    true,
                    &Entry::Link(plain.clone()),
                    &Entry::Link(sectioned.clone())
                ),
                RouteAction::Defer(screen, Some(sectioned.clone()))
            );
            for raw in [
                format!("{base}/history"),
                format!("{base}/bogus-section"),
                format!("{base}/overview/extra"),
                format!("{base}/"),
                format!("{base}?recordSection=history"),
                format!("{base}?section="),
                format!("{base}/overview?recordSection=history"),
                format!("{base}?recordSection=%zz"),
                format!("/support/other/{kind}/{id}/overview"),
                format!("/support/ACME/{kind}/{id}/overview"),
            ] {
                assert_eq!(
                    entry_for("acme", Some(raw.clone())),
                    Entry::Unavailable,
                    "{raw}"
                );
            }
            assert!(entry_path(&base), "{base}");
            assert!(entry_path(&format!("{base}/overview")), "{base}");
            assert!(entry_path(&format!("{base}?recordSection=overview")), "{base}");
            for path in [
                format!("{base}/history"),
                format!("{base}?recordSection=history"),
                format!("{base}/overview?section=history"),
                format!("/support/ACME/{kind}/{id}/overview"),
            ] {
                assert!(!entry_path(&path), "{path}");
            }
        }
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        let view = mount.find("TicketView").expect("ticket view");
        assert!(gate_at < port && port < view);
        assert!(mount.contains("TicketView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_ticket_section.clone() }"));
        assert!(mount.contains("SlaRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_sla_section.clone() }"));
        assert!(mount.contains("ServiceTeamRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_team_section.clone() }"));
        assert_eq!(mount.matches("ticket_section.set(None);").count(), 2);
        assert_eq!(mount.matches("sla_section.set(None);").count(), 2);
        assert_eq!(mount.matches("team_section.set(None);").count(), 2);
        assert!(source.contains("TicketRecordSection(port.0, slug, id, section)"));
        assert!(source.contains("TicketRecord(port.0, slug, id)"));
        assert!(source.contains("SlaRecordSection(port.0, slug, id, section)"));
        assert!(source.contains("SlaRecord(port.0, slug, id)"));
        assert!(source.contains("ServiceTeamRecordSection(port.0, slug, id, section)"));
        assert!(source.contains("ServiceTeamRecord(port.0, slug, id)"));
    }

    #[test]
    fn back_navigation_defers_to_the_desk_guard_when_dirty_and_applies_when_clean() {
        let ticket = entry_for("acme", Some("/support/acme/ticket/ticket-1".to_owned()));
        let next_ticket =
            entry_for("acme", Some("/support/acme/ticket/ticket-2".to_owned()));
        let root = entry_for("acme", Some("/support/acme".to_owned()));
        let desk_new = entry_for(
            "acme",
            Some("/support/acme/desk-new?kind=service&from=req-1".to_owned()),
        );
        let current_ticket = Some(Link::Ticket("ticket-1".to_owned(), None));
        assert_eq!(
            route_action(Screen::Ticket, current_ticket.as_ref(), false, &ticket, &next_ticket),
            RouteAction::Apply(Screen::Ticket, Some(Link::Ticket("ticket-2".to_owned(), None)))
        );
        assert_eq!(
            route_action(Screen::Ticket, current_ticket.as_ref(), true, &ticket, &root),
            RouteAction::Defer(Screen::Home, None)
        );
        assert_eq!(
            route_action(Screen::Ticket, current_ticket.as_ref(), false, &ticket, &root),
            RouteAction::Apply(Screen::Home, None)
        );
        let current_desk_new = Some(Link::DeskNew {
            kind: "service".to_owned(),
            from: "req-1".to_owned(),
        });
        assert_eq!(
            route_action(
                Screen::DeskNew,
                current_desk_new.as_ref(),
                true,
                &desk_new,
                &ticket
            ),
            RouteAction::Defer(Screen::Ticket, Some(Link::Ticket("ticket-1".to_owned(), None)))
        );
        assert_eq!(
            route_action(Screen::Ticket, current_ticket.as_ref(), true, &ticket, &ticket),
            RouteAction::Stay
        );
        let foreign = entry_for("acme", Some("/support/other/ticket/ticket-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(
            route_action(Screen::Ticket, current_ticket.as_ref(), false, &ticket, &foreign),
            RouteAction::Stay
        );
    }

    #[test]
    fn service_landing_routes_to_scoped_ticket_desk_and_denies_foreign_slug() {
        let landing = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/customers/service".to_owned()),
        );
        assert_eq!(landing, Entry::Link(Link::DeskList));
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/customers-sales/customers/service".to_owned())
            ),
            landing
        );
        assert_eq!(
            follow(&Entry::Nav, &landing),
            Some((Screen::Desk, Some(Link::DeskList)))
        );
        let root = entry_for("acme", Some("/support/acme".to_owned()));
        assert_eq!(
            route_action(Screen::Desk, Some(&Link::DeskList), false, &landing, &root),
            RouteAction::Apply(Screen::Home, None)
        );
        assert_eq!(
            route_action(Screen::Desk, Some(&Link::DeskList), true, &landing, &root),
            RouteAction::Defer(Screen::Home, None)
        );
        for raw in [
            "/holdings/other/customers-sales/customers/service",
            "/holdings/other/@record/customers-sales/customers/service",
            "/holdings/ACME/customers-sales/customers/service",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/customers-sales/customers/service".to_owned()),
        );
        assert_eq!(
            route_action(
                Screen::Desk,
                Some(&Link::DeskList),
                false,
                &landing,
                &foreign
            ),
            RouteAction::Stay
        );
        assert!(entry_path("/holdings/acme/customers-sales/customers/service"));
        assert!(entry_path(
            "/holdings/acme/@record/customers-sales/customers/service"
        ));
        assert!(!entry_path("/holdings/ACME/customers-sales/customers/service"));
        assert_eq!(Screen::Desk.key(), "sup-desk");
    }

    #[test]
    fn services_desk_routes_to_scoped_desk_and_denies_foreign_slug() {
        let desk = entry_for("acme", Some("/holdings/acme/services/desk".to_owned()));
        assert_eq!(desk, Entry::Link(Link::DeskList));
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/services/desk".to_owned())
            ),
            desk
        );
        assert_eq!(
            follow(&Entry::Nav, &desk),
            Some((Screen::Desk, Some(Link::DeskList)))
        );
        for raw in [
            "/holdings/other/services/desk",
            "/holdings/other/@record/services/desk",
            "/holdings/ACME/services/desk",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        let foreign = entry_for("acme", Some("/holdings/other/services/desk".to_owned()));
        assert_eq!(
            route_action(Screen::Desk, Some(&Link::DeskList), false, &desk, &foreign),
            RouteAction::Stay
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/services/desk/extra".to_owned())),
            Entry::Link(Link::Desk("extra".to_owned(), None))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/services/desk/new".to_owned())),
            Entry::Nav
        );
        assert!(entry_path("/holdings/acme/services/desk"));
        assert!(entry_path("/holdings/acme/@record/services/desk"));
        assert!(!entry_path("/holdings/ACME/services/desk"));
    }

    #[test]
    fn branch_and_department_scoped_links_open_the_same_typed_support_views() {
        for (raw, want) in [
            (
                "/holdings/acme/branches/main/services/desk",
                Entry::Link(Link::DeskList),
            ),
            (
                "/holdings/acme/branches/main/services/desk/",
                Entry::Link(Link::DeskList),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/services/desk/req-1",
                Entry::Link(Link::Desk("req-1".to_owned(), None)),
            ),
            (
                "/holdings/acme/departments/ops/services/desk/req-1/overview",
                Entry::Link(Link::Desk(
                    "req-1".to_owned(),
                    Some("overview".to_owned()),
                )),
            ),
            (
                "/holdings/acme/branches/main/@record/services/desk/req-1",
                Entry::Link(Link::Desk("req-1".to_owned(), None)),
            ),
            (
                "/holdings/acme/branches/main/customers-sales/customers/service/cases",
                Entry::Link(Link::CaseList),
            ),
            (
                "/holdings/acme/departments/ops/customers-sales/customers/service/cases/case-1",
                Entry::Link(Link::Case("case-1".to_owned(), None)),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/customers-sales/customers/service/incidents/inc-1/overview",
                Entry::Link(Link::Incident(
                    "inc-1".to_owned(),
                    Some("overview".to_owned()),
                )),
            ),
            (
                "/holdings/acme/branches/main/customers-sales/customers/service/sessions",
                Entry::Link(Link::SessionList),
            ),
            (
                "/holdings/acme/departments/ops/customers-sales/customers/service/sla",
                Entry::Link(Link::SlaList),
            ),
            (
                "/holdings/acme/branches/main/customers-sales/customers/service/portal?ticketId=ticket-1",
                Entry::Link(Link::PortalList(Some("ticket-1".to_owned()))),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/customers-sales/customers/service/portal/por-1",
                Entry::Link(Link::PortalRecord("por-1".to_owned())),
            ),
            (
                "/holdings/acme/departments/ops/customers-sales/customers/service",
                Entry::Link(Link::DeskList),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/branches/main/services/desk".to_owned())
                )
            ),
            Some((Screen::Desk, Some(Link::DeskList)))
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some(
                        "/holdings/acme/departments/ops/customers-sales/customers/service/cases/case-1"
                            .to_owned()
                    )
                )
            ),
            Some((
                Screen::CaseRecord,
                Some(Link::Case("case-1".to_owned(), None))
            ))
        );
        for path in [
            "/holdings/acme/branches/main/services/desk",
            "/holdings/acme/branches/main/services/desk/",
            "/holdings/acme/branches/main/departments/ops/services/desk/req-1",
            "/holdings/acme/departments/ops/services/desk/req-1/overview",
            "/holdings/acme/branches/main/@record/services/desk/req-1",
            "/holdings/other/branches/main/services/desk",
            "/holdings/acme/branches/main/customers-sales/customers/service/cases",
            "/holdings/acme/departments/ops/customers-sales/customers/service/cases/case-1",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/customers/service/incidents/inc-1/overview",
            "/holdings/acme/branches/main/customers-sales/customers/service/sessions",
            "/holdings/acme/departments/ops/customers-sales/customers/service/sla",
            "/holdings/acme/branches/main/customers-sales/customers/service/portal?ticketId=ticket-1",
            "/holdings/acme/branches/main/departments/ops/customers-sales/customers/service/portal/por-1",
            "/holdings/acme/departments/ops/customers-sales/customers/service",
            "/holdings/acme/departments/ops/customers-sales/customers/service/cases/",
        ] {
            assert!(entry_path(path), "{path}");
        }
        for raw in [
            "/holdings/other/branches/main/services/desk",
            "/holdings/other/branches/main/departments/ops/customers-sales/customers/service/cases/case-1",
            "/holdings/acme/branches//services/desk/req-1",
            "/holdings/acme/branches/main/departments//services/desk/req-1",
            "/holdings/acme/departments/ops/branches/main/services/desk/req-1",
            "/holdings/acme/branches/main/branches/east/services/desk/req-1/overview",
            "/holdings/acme/branches/main/services/desk/req-1/history",
            "/holdings/acme/branches/main/customers-sales/customers/service/cases/case-1/history",
            "/holdings/acme/branches/@record/services/desk/req-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/branches/main/home",
            "/holdings/acme/branches/main/services/assets/register/ast-1",
            "/holdings/acme/branches/main/customers-sales/customers/service/bogus",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        for path in [
            "/holdings/acme/branches//services/desk/req-1",
            "/holdings/acme/departments/ops/branches/main/services/desk/req-1",
            "/holdings/acme/branches/main/services/desk/req-1/history",
            "/holdings/ACME/branches/main/services/desk/req-1",
        ] {
            assert!(!entry_path(path), "{path}");
        }
    }

    #[test]
    fn legacy_desk_records_open_scoped_screen_and_reject_bad_sections() {
        assert!(desk_section_ok("overview"));
        assert!(!desk_section_ok(""));
        assert!(!desk_section_ok("history"));
        assert!(!desk_section_ok("Overview"));
        assert!(desk_query_ok("/support/acme/desk/req-1"));
        assert!(desk_query_ok("/support/acme/desk/req-1?recordSection=overview"));
        assert!(desk_query_ok("/support/acme/desk/req-1?section=overview#top"));
        assert!(!desk_query_ok("/support/acme/desk/req-1?recordSection=history"));
        assert!(!desk_query_ok("/support/acme/desk/req-1?section="));
        assert!(desk_query_ok("/support/acme/desk/req-1?%72ecordSection=overview"));
        assert!(desk_query_ok("/support/acme/desk/req-1?recordSection=%6fverview"));
        assert!(!desk_query_ok("/support/acme/desk/req-1?%72ecordSection=history"));
        assert!(!desk_query_ok("/support/acme/desk/req-1?section=%68istory"));
        assert!(!desk_query_ok("/support/acme/desk/req-1?recordSection=%zz"));
        assert!(!desk_query_ok("/support/acme/desk/req-1?recordSection=over+view"));
        assert!(!desk_query_ok(
            "/support/acme/desk/req-1?section=overview&section=overview"
        ));
        let linked = Entry::Link(Link::Desk("req-1".to_owned(), None));
        for raw in [
            "/holdings/acme/services/desk/req-1",
            "/holdings/acme/@record/services/desk/req-1",
            "/holdings/acme/services/desk/req-1?recordSection=overview",
            "/holdings/acme/services/desk/req-1?tab=activity",
            "/support/acme/desk/req-1",
            "/support/acme/desk/req-1?section=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        let sectioned = Entry::Link(Link::Desk(
            "req-1".to_owned(),
            Some("overview".to_owned()),
        ));
        for raw in [
            "/holdings/acme/services/desk/req-1/overview",
            "/holdings/acme/@record/services/desk/req-1/overview",
            "/holdings/acme/services/desk/req-1/overview?recordSection=overview&tab=activity",
            "/support/acme/desk/req-1/overview",
            "/support/acme/desk/req-1/overview?tab=activity",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                sectioned,
                "{raw}"
            );
        }
        let canonical = entry_for(
            "acme",
            Some("/holdings/acme/services/desk/req-1/overview".to_owned()),
        );
        assert_eq!(canonical, sectioned);
        assert_eq!(
            follow(&Entry::Nav, &canonical),
            Some((
                Screen::DeskRecord,
                Some(Link::Desk("req-1".to_owned(), Some("overview".to_owned())))
            ))
        );
        let current = Some(Link::Desk("req-1".to_owned(), None));
        assert_eq!(
            route_action(Screen::DeskRecord, current.as_ref(), false, &Entry::Nav, &canonical),
            RouteAction::Apply(
                Screen::DeskRecord,
                Some(Link::Desk("req-1".to_owned(), Some("overview".to_owned())))
            )
        );
        assert_eq!(
            route_action(Screen::DeskRecord, current.as_ref(), true, &Entry::Nav, &canonical),
            RouteAction::Defer(
                Screen::DeskRecord,
                Some(Link::Desk("req-1".to_owned(), Some("overview".to_owned())))
            )
        );
        let dirty_next = entry_for(
            "acme",
            Some("/holdings/acme/services/desk/req-2/overview".to_owned()),
        );
        assert_eq!(
            route_action(Screen::DeskRecord, current.as_ref(), true, &linked, &dirty_next),
            RouteAction::Defer(
                Screen::DeskRecord,
                Some(Link::Desk("req-2".to_owned(), Some("overview".to_owned())))
            )
        );
        for raw in [
            "/holdings/acme/services/desk/req-1/history",
            "/holdings/acme/services/desk/req-1/bogus-section",
            "/holdings/acme/services/desk/req-1/overview/extra",
            "/holdings/acme/services/desk/req-1/",
            "/holdings/acme/services/desk/has space/overview",
            "/holdings/acme/services/desk/req-1?recordSection=history",
            "/holdings/acme/services/desk/req-1?section=",
            "/holdings/acme/services/desk/req-1/overview?section=history",
            "/holdings/acme/services/desk/req-1?%72ecordSection=history",
            "/holdings/acme/services/desk/req-1?section=overview&section=overview",
            "/holdings/acme/@record/services/desk/req-1/history",
            "/support/acme/desk/req-1/history",
            "/support/acme/desk/req-1/bogus-section",
            "/support/acme/desk/req-1?recordSection=history",
            "/support/acme/desk/req-1/overview/extra",
            "/holdings/other/services/desk/req-1",
            "/holdings/other/services/desk/req-1/overview",
            "/holdings/other/@record/services/desk/req-1/overview",
            "/holdings/ACME/services/desk/req-1",
            "/support/other/desk/req-1",
            "/support/other/desk/req-1/overview",
            "/support/ACME/desk/req-1/overview",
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
                    "/holdings/acme/services/desk/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/services/desk/new".to_owned())),
            Entry::Nav
        );
        for path in [
            "/holdings/acme/services/desk/req-1",
            "/holdings/acme/services/desk/req-1/overview",
            "/holdings/acme/@record/services/desk/req-1",
            "/holdings/acme/@record/services/desk/req-1/overview",
            "/support/acme/desk/req-1",
            "/support/acme/desk/req-1/overview",
            "/support/acme/desk/req-1?recordSection=overview",
            "/holdings/acme/services/desk/req-1?section=overview",
            "/holdings/acme/services/desk/req-1?tab=activity",
        ] {
            assert!(entry_path(path), "{path}");
        }
        for path in [
            "/holdings/acme/services/desk/req-1/history",
            "/holdings/acme/services/desk/req-1/bogus-section",
            "/support/acme/desk/req-1/history",
            "/holdings/ACME/services/desk/req-1",
            "/holdings/acme/services/desk/new",
            "/holdings/acme/services/desk/new/overview",
            "/support/acme/desk/req-1?section=overview&section=overview",
            "/support/acme/desk/req-1?recordSection=overview&section=overview",
            "/support/acme/desk/req-1?recordSection=history",
            "/holdings/acme/services/desk/req-1?recordSection=history",
            "/holdings/acme/@record/services/desk/req-1?%72ecordSection=overview&section=overview",
            "/holdings/acme/services/desk/req-1/overview?section=overview&section=overview",
        ] {
            assert!(!entry_path(path), "{path}");
        }
        let foreign =
            entry_for("acme", Some("/holdings/other/services/desk/req-1/overview".to_owned()));
        assert_eq!(
            route_action(Screen::DeskRecord, current.as_ref(), false, &linked, &foreign),
            RouteAction::Stay
        );
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        let view = mount.find("DeskRecordView").expect("desk view");
        assert!(gate_at < port && port < view);
        assert!(mount.contains("entry_for(&stand.slug, raw_route(&stand.slug))"));
        assert!(mount.contains("DeskRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_desk_section.clone() }"));
        assert_eq!(mount.matches("desk_section.set(None);").count(), 2);
        assert!(source.contains("DeskRecordSection(port.0, slug, id, section)"));
        assert!(source.contains("DeskRecord(port.0, slug, id)"));
    }

    #[test]
    fn holdings_desk_accepts_single_bundle_prefix_only() {
        let linked = Entry::Link(Link::Desk("req-1".to_owned(), None));
        let sectioned = Entry::Link(Link::Desk(
            "req-1".to_owned(),
            Some("overview".to_owned()),
        ));
        for raw in [
            "/blitz/holdings/acme/services/desk/req-1",
            "/dom/holdings/acme/services/desk/req-1",
            "/blitz/holdings/acme/@record/services/desk/req-1",
            "/dom/holdings/acme/branches/main/services/desk/req-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
            assert!(entry_path(raw), "{raw}");
        }
        for raw in [
            "/blitz/holdings/acme/services/desk/req-1/overview",
            "/dom/holdings/acme/services/desk/req-1/overview?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), sectioned, "{raw}");
            assert!(entry_path(raw), "{raw}");
        }
        assert!(entry_path("/blitz/holdings/acme/services/desk"));
        assert_eq!(
            entry_for("acme", Some("/blitz/holdings/acme/services/desk".to_owned())),
            Entry::Link(Link::DeskList)
        );
        let foreign = entry_for(
            "acme",
            Some("/blitz/holdings/other/services/desk/req-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert!(entry_path("/blitz/holdings/other/services/desk/req-1"));
        assert_eq!(
            route_action(
                Screen::DeskRecord,
                Some(&Link::Desk("req-1".to_owned(), None)),
                false,
                &linked,
                &foreign
            ),
            RouteAction::Stay
        );
        for raw in [
            "/blitz/holdings/acme/services/desk/req-1/history",
            "/blitz/holdings/acme/services/desk/req-1?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert!(!entry_path(raw), "{raw}");
        }
        for raw in [
            "/blitz/holdings/acme/services/desk/new",
            "/blitz/blitz/holdings/acme/services/desk/req-1",
            "/dom/blitz/holdings/acme/services/desk/req-1",
            "/blitz/support/acme/desk/req-1",
            "/dom/support/acme/desk/req-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
            assert!(!entry_path(raw), "{raw}");
        }
    }

    #[test]
    fn service_children_open_scoped_lists_not_home() {
        let root = entry_for("acme", Some("/support/acme".to_owned()));
        for (child, link, screen) in [
            ("cases", Link::CaseList, Screen::Case),
            ("incidents", Link::IncidentList, Screen::Incidents),
            ("sessions", Link::SessionList, Screen::Sessions),
            ("sla", Link::SlaList, Screen::Sla),
            ("portal", Link::PortalList(None), Screen::Portal),
        ] {
            for raw in [
                format!("/holdings/acme/customers-sales/customers/service/{child}"),
                format!(
                    "/holdings/acme/@record/customers-sales/customers/service/{child}"
                ),
            ] {
                let entry = entry_for("acme", Some(raw.clone()));
                assert_eq!(entry, Entry::Link(link.clone()), "{raw}");
                assert_eq!(
                    follow(&Entry::Nav, &entry),
                    Some((screen, Some(link.clone()))),
                    "{raw}"
                );
                assert!(entry_path(&raw), "{raw}");
                let foreign = entry_for(
                    "acme",
                    Some(raw.replacen("/holdings/acme", "/holdings/other", 1)),
                );
                assert_eq!(foreign, Entry::Unavailable, "{raw}");
                assert_eq!(
                    route_action(screen, Some(&link), false, &entry, &foreign),
                    RouteAction::Stay,
                    "{raw}"
                );
                assert_eq!(
                    route_action(screen, Some(&link), true, &entry, &root),
                    RouteAction::Defer(Screen::Home, None),
                    "{raw}"
                );
            }
            let bad = format!("/holdings/ACME/customers-sales/customers/service/{child}");
            assert!(!entry_path(&bad), "{bad}");
            assert_eq!(
                entry_for("acme", Some(bad.clone())),
                Entry::Unavailable,
                "{bad}"
            );
            let unknown = format!(
                "/holdings/acme/customers-sales/customers/service/{child}x"
            );
            assert!(!entry_path(&unknown), "{unknown}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/customers/service/bogus".to_owned())
            ),
            Entry::Nav
        );
        assert!(!entry_path(
            "/holdings/acme/customers-sales/customers/service/bogus"
        ));
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        for link in ["CaseList", "IncidentList", "SessionList", "SlaList", "PortalList"] {
            assert!(mount.contains(&format!("Link::{link}")), "{link}");
        }
    }

    #[test]
    fn bare_list_trailing_slash_opens_same_list_and_records_stay_denied() {
        for (raw, link, screen) in [
            (
                "/holdings/acme/customers-sales/customers/service/",
                Link::DeskList,
                Screen::Desk,
            ),
            (
                "/holdings/acme/@record/customers-sales/customers/service/",
                Link::DeskList,
                Screen::Desk,
            ),
            (
                "/holdings/acme/customers-sales/customers/service/cases/",
                Link::CaseList,
                Screen::Case,
            ),
            (
                "/holdings/acme/@record/customers-sales/customers/service/cases/",
                Link::CaseList,
                Screen::Case,
            ),
            (
                "/holdings/acme/customers-sales/customers/service/incidents/",
                Link::IncidentList,
                Screen::Incidents,
            ),
            (
                "/holdings/acme/customers-sales/customers/service/sessions/",
                Link::SessionList,
                Screen::Sessions,
            ),
            (
                "/holdings/acme/customers-sales/customers/service/sla/",
                Link::SlaList,
                Screen::Sla,
            ),
            (
                "/holdings/acme/customers-sales/customers/service/portal/",
                Link::PortalList(None),
                Screen::Portal,
            ),
            (
                "/holdings/acme/customers-sales/customers/service/portal/?ticketId=ticket-1",
                Link::PortalList(Some("ticket-1".to_owned())),
                Screen::Portal,
            ),
            (
                "/holdings/acme/services/desk/",
                Link::DeskList,
                Screen::Desk,
            ),
            (
                "/holdings/acme/@record/services/desk/",
                Link::DeskList,
                Screen::Desk,
            ),
        ] {
            let entry = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(entry, Entry::Link(link.clone()), "{raw}");
            assert_eq!(
                follow(&Entry::Nav, &entry),
                Some((screen, Some(link))),
                "{raw}"
            );
            assert!(entry_path(raw), "{raw}");
            let foreign = entry_for(
                "acme",
                Some(raw.replacen("/holdings/acme", "/holdings/other", 1)),
            );
            assert_eq!(foreign, Entry::Unavailable, "{raw}");
        }
        for raw in [
            "/holdings/acme/customers-sales/customers/service/cases//",
            "/holdings/acme/services/desk//",
            "/holdings/acme/services/desk/req-1/",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/",
            "/holdings/acme/@record/services/desk/req-1/overview/",
            "/holdings/acme/customers-sales/customers/service/portal/?ticketId=",
            "/support/acme/ticket/cases/",
            "/support/acme/ticket/portal/",
            "/support/acme/portal/service/",
            "/support/acme/sla/portal/",
            "/support/cases/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert!(!entry_path(raw), "{raw}");
        }
    }

    #[test]
    fn holdings_portal_ticket_selection_survives_route_selection() {
        assert!(portal_query_ok("/x"));
        assert!(portal_query_ok("/x?ticketId=ticket-1"));
        assert!(portal_query_ok("/x?ticketId=%74icket-1"));
        assert!(portal_query_ok("/x?tab=activity"));
        assert!(portal_query_ok("/x?tab=activity&ticketId=ticket-1"));
        assert!(!portal_query_ok("/x?ticketId="));
        assert!(!portal_query_ok("/x?ticketId"));
        assert!(!portal_query_ok("/x?ticketId=%20"));
        assert!(!portal_query_ok("/x?ticketId=a%20b"));
        assert!(!portal_query_ok("/x?ticketId=a+b"));
        assert!(!portal_query_ok("/x?ticketId=a&ticketId=b"));
        assert!(!portal_query_ok("/x?ticketId=a&ticketId=a"));
        assert!(!portal_query_ok(&format!("/x?ticketId={}", "x".repeat(201))));
        assert!(portal_query_ok(&format!("/x?ticketId={}", "x".repeat(200))));
        let list = Entry::Link(Link::PortalList(Some("ticket-1".to_owned())));
        for raw in [
            "/holdings/acme/customers-sales/customers/service/portal?ticketId=ticket-1",
            "/holdings/acme/@record/customers-sales/customers/service/portal?ticketId=ticket-1",
            "/holdings/acme/customers-sales/customers/service/portal?tab=activity&ticketId=ticket-1",
            "/holdings/acme/customers-sales/customers/service/portal?ticketId=ticket-1#top",
            "/holdings/acme/customers-sales/customers/service/portal?ticketId=%74icket-1",
        ] {
            let entry = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(entry, list, "{raw}");
            assert_eq!(
                follow(&Entry::Nav, &entry),
                Some((
                    Screen::Portal,
                    Some(Link::PortalList(Some("ticket-1".to_owned())))
                )),
                "{raw}"
            );
            assert!(entry_path(raw), "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/customers/service/portal".to_owned())
            ),
            Entry::Link(Link::PortalList(None))
        );
        let next = entry_for(
            "acme",
            Some(
                "/holdings/acme/customers-sales/customers/service/portal?ticketId=ticket-2"
                    .to_owned(),
            ),
        );
        assert_eq!(
            route_action(
                Screen::Portal,
                Some(&Link::PortalList(Some("ticket-1".to_owned()))),
                false,
                &list,
                &next,
            ),
            RouteAction::Apply(
                Screen::Portal,
                Some(Link::PortalList(Some("ticket-2".to_owned())))
            )
        );
        assert_eq!(
            route_action(
                Screen::Portal,
                Some(&Link::PortalList(Some("ticket-1".to_owned()))),
                true,
                &list,
                &next,
            ),
            RouteAction::Defer(
                Screen::Portal,
                Some(Link::PortalList(Some("ticket-2".to_owned())))
            )
        );
        assert_eq!(
            route_action(
                Screen::Portal,
                Some(&Link::PortalList(Some("ticket-1".to_owned()))),
                false,
                &list,
                &list,
            ),
            RouteAction::Stay
        );
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(mount.contains(
            "PortalView { port: view.clone(), slug: slug.clone(), ticket: open_portal_ticket.clone() }"
        ));
        assert!(mount.contains("Screen::Portal => Some(Link::PortalList(portal_ticket.peek().clone()))"));
        for raw in [
            "/holdings/acme/customers-sales/customers/service/portal?ticketId=",
            "/holdings/acme/customers-sales/customers/service/portal?ticketId",
            "/holdings/acme/customers-sales/customers/service/portal?ticketId=a&ticketId=b",
            "/holdings/acme/customers-sales/customers/service/portal?ticketId=a%20b",
            "/holdings/other/customers-sales/customers/service/portal?ticketId=ticket-1",
            "/holdings/other/@record/customers-sales/customers/service/portal?ticketId=ticket-1",
            "/holdings/ACME/customers-sales/customers/service/portal?ticketId=ticket-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            if !raw.contains("/holdings/other/") {
                assert!(!entry_path(raw), "{raw}");
            }
            let foreign = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(
                route_action(
                    Screen::Portal,
                    Some(&Link::PortalList(Some("ticket-1".to_owned()))),
                    false,
                    &list,
                    &foreign,
                ),
                RouteAction::Stay,
                "{raw}"
            );
        }
        assert!(entry_path(
            "/holdings/other/customers-sales/customers/service/portal?ticketId=ticket-1"
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/customers/service/portal?ticketId={}",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert!(!entry_path(&format!(
            "/holdings/acme/customers-sales/customers/service/portal?ticketId={}",
            "x".repeat(201)
        )));
    }

    #[test]
    fn customer_portal_link_opens_recipient_record_in_matching_workspace_only() {
        let record = entry_for(
            "acme",
            Some("/customer-portal/acme/tickets#support-ticket-pb1".to_owned()),
        );
        assert_eq!(record, Entry::Link(Link::CustomerPortal("pb1".to_owned())));
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/customer-portal/acme/tickets#support-ticket-pb1".to_owned())
            ),
            record
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/blitz/customer-portal/acme/tickets#support-ticket-pb1".to_owned())
            ),
            record
        );
        assert_eq!(
            entry_for("acme", Some("/customer-portal/acme/tickets".to_owned())),
            Entry::Link(Link::CustomerPortalList)
        );
        assert!(entry_path("/customer-portal/acme/tickets"));
        assert!(entry_path("/dom/customer-portal/acme/tickets"));
        assert!(entry_path("/customer-portal/acme/tickets#support-ticket-pb1"));
        assert!(!entry_path("/customer-portal/ACME/tickets"));
        assert_eq!(
            entry_for(
                "acme",
                Some("/customer-portal/other/tickets#support-ticket-pb1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "other",
                Some("/customer-portal/acme/tickets#support-ticket-pb1".to_owned())
            ),
            Entry::Unavailable
        );
        for raw in [
            "/customer-portal/acme/tickets#support-ticket-",
            "/customer-portal/acme/tickets#support-ticket-has space",
            "/customer-portal/acme/tickets#support-ticket- pb1",
            "/customer-portal/acme/tickets#support-ticket-pb1 ",
            "/customer-portal/acme/tickets#other-anchor",
            "/customer-portal/acme/tickets?ticket=pb1",
            "/customer-portal/acme/tickets/extra",
            "/customer-portal/acme/bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert!(!entry_path(raw), "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/customer-portal/acme/tickets#support-ticket-{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/customer-portal/enroll".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/customer-portal/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(Screen::CustomerPortal.key(), "sup-customer-portal");
        assert_eq!(
            Screen::CustomerPortalRecord.key(),
            "sup-customer-portal-record"
        );
        assert!(!Screen::all().contains(&Screen::CustomerPortal));
        assert!(!Screen::all().contains(&Screen::CustomerPortalRecord));
    }

    #[test]
    fn customer_portal_back_and_context_switch_pass_the_desk_guard() {
        let record = entry_for(
            "acme",
            Some("/customer-portal/acme/tickets#support-ticket-pb1".to_owned()),
        );
        let next_record = entry_for(
            "acme",
            Some("/customer-portal/acme/tickets#support-ticket-pb2".to_owned()),
        );
        let list = entry_for("acme", Some("/customer-portal/acme/tickets".to_owned()));
        let root = entry_for("acme", Some("/support/acme".to_owned()));
        let current = Some(Link::CustomerPortal("pb1".to_owned()));
        assert_eq!(
            route_action(
                Screen::CustomerPortalRecord,
                current.as_ref(),
                false,
                &record,
                &next_record
            ),
            RouteAction::Apply(
                Screen::CustomerPortalRecord,
                Some(Link::CustomerPortal("pb2".to_owned()))
            )
        );
        assert_eq!(
            route_action(Screen::CustomerPortalRecord, current.as_ref(), false, &record, &list),
            RouteAction::Apply(Screen::CustomerPortal, Some(Link::CustomerPortalList))
        );
        assert_eq!(
            route_action(Screen::CustomerPortalRecord, current.as_ref(), true, &record, &root),
            RouteAction::Defer(Screen::Home, None)
        );
        assert_eq!(
            route_action(Screen::CustomerPortalRecord, current.as_ref(), false, &record, &root),
            RouteAction::Apply(Screen::Home, None)
        );
        let foreign = entry_for(
            "acme",
            Some("/customer-portal/other/tickets#support-ticket-pb1".to_owned()),
        );
        assert_eq!(
            route_action(
                Screen::CustomerPortalRecord,
                current.as_ref(),
                false,
                &record,
                &foreign
            ),
            RouteAction::Stay
        );
        assert_eq!(
            route_action(
                Screen::CustomerPortal,
                Some(&Link::CustomerPortalList),
                true,
                &list,
                &list
            ),
            RouteAction::Stay
        );
    }

    #[test]
    fn customer_portal_views_mount_behind_the_gate() {
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        let view = mount.find("CustomerPortalRecordView").expect("customer portal view");
        assert!(gate_at < port && port < view);
        assert!(mount.contains("Link::CustomerPortal"));
        assert!(mount.contains("Screen::CustomerPortalRecord"));
    }

    #[test]
    fn route_tick_is_read_first_and_back_navigation_passes_the_guard() {
        let source = include_str!("support.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert_eq!(
            mount.matches("crate::select::use_route_tick()").count(),
            1
        );
        let tick = mount
            .find("crate::select::use_route_tick()")
            .expect("route tick");
        let stand = mount.find("crate::select::stand").expect("stand");
        let gate_at = mount.find("Gate::Open").expect("gate");
        assert!(tick < stand && stand < gate_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(mount.contains("if prev_entry != entry || *seen_tick.read() != route_tick"));
        assert!(mount.contains("Screen::CustomerPortal => Some(Link::CustomerPortalList)"));
        assert!(mount.contains("route_action("));
        assert!(!mount.contains("let effect_entry"));
        assert!(mount.contains("pending_route"));
        assert!(!mount.contains("pending_screen"));
    }

    #[test]
    fn port_scope_stable_until_actor_header_slug_or_context_changes() {
        let ctx = |company: &str| {
            erpx_client::Context::new(company, "as-7", 4, 2, None, None).expect("context")
        };
        let context = ctx("co-acme");
        let headers = vec![("host".to_owned(), "acme.example".to_owned())];
        let cookie = vec![
            ("host".to_owned(), "acme.example".to_owned()),
            ("cookie".to_owned(), "session=a".to_owned()),
        ];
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
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, Some("u-2"))
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &cookie, &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope("https://api.example.test", "acme", &headers, &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "beacon", &headers, &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &ctx("co-other"),
                Some("u-1")
            )
        );
        assert_eq!(tenant_key(&context), tenant_key(&ctx("co-acme")));
    }

    #[test]
    fn standalone_port_is_memoized_until_scope_changes() {
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let memo_at = mount.find("let mut memo = use_signal").expect("memo");
        let gate_at = mount.find("let Gate::Open(context) = opened").expect("gate");
        assert!(memo_at < gate_at);
        assert!(mount.contains("current.0.as_ref() != Some(&scope) || current.1.is_none()"));
        assert!(mount.contains("memoized support port"));
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(mount.contains("let tenant = tenant_key(&context);"));
    }

    #[test]
    fn canonical_case_links_resolve_with_current_native_port() {
        assert!(case_section_ok("overview"));
        assert!(!case_section_ok(""));
        assert!(!case_section_ok("history"));
        assert!(!case_section_ok("Overview"));
        assert!(case_query_ok("/support/acme/case/case-1"));
        assert!(case_query_ok("/support/acme/case/case-1?recordSection=overview"));
        assert!(case_query_ok("/support/acme/case/case-1?section=overview#top"));
        assert!(!case_query_ok("/support/acme/case/case-1?recordSection=history"));
        assert!(!case_query_ok("/support/acme/case/case-1?section="));
        assert!(case_query_ok("/support/acme/case/case-1?%72ecordSection=overview"));
        assert!(case_query_ok("/support/acme/case/case-1?recordSection=%6fverview"));
        assert!(!case_query_ok("/support/acme/case/case-1?%72ecordSection=history"));
        assert!(!case_query_ok("/support/acme/case/case-1?section=%68istory"));
        assert!(!case_query_ok("/support/acme/case/case-1?recordSection=%zz"));
        assert!(!case_query_ok("/support/acme/case/case-1?recordSection=over+view"));
        assert!(!case_query_ok(
            "/support/acme/case/case-1?section=overview&section=overview"
        ));
        assert!(!case_query_ok(
            "/support/acme/case/case-1?section=overview&recordSection=overview"
        ));
        assert!(!case_query_ok(
            "/support/acme/case/case-1?recordSection=overview&%72ecordSection=history"
        ));
        let linked = Entry::Link(Link::Case("case-1".to_owned(), None));
        for raw in [
            "/support/acme/case/case-1",
            "/support/acme/case/case-1?recordSection=overview",
            "/support/acme/case/case-1?section=overview",
            "/support/acme/case/case-1?%72ecordSection=overview",
            "/support/acme/case/case-1?recordSection=%6fverview",
            "/holdings/acme/customers-sales/customers/service/cases/case-1",
            "/holdings/acme/@record/customers-sales/customers/service/cases/case-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        let sectioned = Entry::Link(Link::Case(
            "case-1".to_owned(),
            Some("overview".to_owned()),
        ));
        for raw in [
            "/support/acme/case/case-1/overview",
            "/support/acme/case/case-1/overview?recordSection=overview",
            "/support/acme/case/case-1/overview?tab=activity",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/overview",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/overview?recordSection=overview&tab=activity",
            "/holdings/acme/@record/customers-sales/customers/service/cases/case-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), sectioned, "{raw}");
        }
        let canonical = entry_for(
            "acme",
            Some(
                "/holdings/acme/customers-sales/customers/service/cases/case-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(canonical, sectioned);
        assert_eq!(
            follow(&Entry::Nav, &canonical),
            Some((
                Screen::CaseRecord,
                Some(Link::Case("case-1".to_owned(), Some("overview".to_owned())))
            ))
        );
        let current = Some(Link::Case("case-1".to_owned(), None));
        assert_eq!(
            route_action(Screen::CaseRecord, current.as_ref(), false, &Entry::Nav, &canonical),
            RouteAction::Apply(
                Screen::CaseRecord,
                Some(Link::Case("case-1".to_owned(), Some("overview".to_owned())))
            )
        );
        assert_eq!(
            route_action(Screen::CaseRecord, current.as_ref(), true, &Entry::Nav, &canonical),
            RouteAction::Defer(
                Screen::CaseRecord,
                Some(Link::Case("case-1".to_owned(), Some("overview".to_owned())))
            )
        );
        let dirty_next = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/customers/service/cases/case-2/overview".to_owned()),
        );
        assert_eq!(
            route_action(Screen::CaseRecord, current.as_ref(), true, &linked, &dirty_next),
            RouteAction::Defer(
                Screen::CaseRecord,
                Some(Link::Case("case-2".to_owned(), Some("overview".to_owned())))
            )
        );
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        let view = mount.find("CaseRecordView").expect("case view");
        assert!(gate_at < port && port < view);
        assert!(mount.contains("entry_for(&stand.slug, raw_route(&stand.slug))"));
        assert!(mount.contains("CaseRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_case_section.clone() }"));
        assert_eq!(mount.matches("case_section.set(None);").count(), 2);
        assert!(source.contains("CaseRecordSection(port.0, slug, id, section)"));
        assert!(source.contains("CaseRecord(port.0, slug, id)"));
    }

    #[test]
    fn case_back_forward_reconciles_diverged_screen_and_new_id() {
        let first = entry_for("acme", Some("/support/acme/case/case-1".to_owned()));
        let second = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/customers/service/cases/case-2/overview".to_owned()),
        );
        let root = entry_for("acme", Some("/support/acme".to_owned()));
        let foreign = entry_for("acme", Some("/support/other/case/case-1".to_owned()));
        let at_first = Some(Link::Case("case-1".to_owned(), None));
        assert_eq!(
            route_action(Screen::Case, Some(&Link::CaseList), false, &first, &first),
            RouteAction::Apply(
                Screen::CaseRecord,
                Some(Link::Case("case-1".to_owned(), None))
            )
        );
        assert_eq!(
            route_action(Screen::Case, Some(&Link::CaseList), true, &first, &first),
            RouteAction::Defer(
                Screen::CaseRecord,
                Some(Link::Case("case-1".to_owned(), None))
            )
        );
        assert_eq!(
            route_action(
                Screen::CaseRecord,
                at_first.as_ref(),
                false,
                &first,
                &first
            ),
            RouteAction::Stay
        );
        assert_eq!(
            route_action(
                Screen::CaseRecord,
                at_first.as_ref(),
                false,
                &first,
                &second
            ),
            RouteAction::Apply(
                Screen::CaseRecord,
                Some(Link::Case("case-2".to_owned(), Some("overview".to_owned())))
            )
        );
        assert_eq!(
            route_action(
                Screen::CaseRecord,
                at_first.as_ref(),
                false,
                &first,
                &root
            ),
            RouteAction::Apply(Screen::Home, None)
        );
        assert_eq!(
            route_action(
                Screen::CaseRecord,
                at_first.as_ref(),
                false,
                &first,
                &foreign
            ),
            RouteAction::Stay
        );
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(mount.contains("key: \"sup-case-record-{tenant}-{id}\""));
        assert!(mount.contains("route_action("));
        assert!(mount.contains("*seen_tick.read() != route_tick"));
    }

    #[test]
    fn case_query_shared_boundaries_hold_in_entry_for() {
        let linked = Entry::Link(Link::Case("case-1".to_owned(), None));
        for raw in [
            "/support/acme/case/case-1?&section=overview",
            "/support/acme/case/case-1?section=overview&&tab=activity",
            "/support/acme/case/case-1?section=overview#recordSection=history",
            "/holdings/acme/customers-sales/customers/service/cases/case-1?recordSection=overview&",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        for raw in [
            "/support/acme/case/case-1?%zz=tab&section=overview",
            "/support/acme/case/case-1?recordSection=overview&record%53ection=overview",
            "/holdings/acme/customers-sales/customers/service/cases/case-1?recordSection=overview&recordSection=%zz",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn case_links_distinguish_unknown_section_denied_record_and_no_selection() {
        for raw in [
            "/support/acme/case/case-1/history",
            "/support/acme/case/case-1/documents",
            "/support/acme/case/case-1/Overview",
            "/support/acme/case/case-1/ overview",
            "/support/acme/case/case-1/",
            "/support/acme/case/case-1/overview/extra",
            "/support/acme/case//overview",
            "/support/acme/case/has space/overview",
            "/support/acme/case/case-1?recordSection=history",
            "/support/acme/case/case-1?section=history",
            "/support/acme/case/case-1?section=",
            "/support/acme/case/case-1/overview?section=history",
            "/support/acme/case/case-1?%72ecordSection=history",
            "/support/acme/case/case-1/overview?%72ecordSection=history",
            "/support/acme/case/case-1?record%53ection=history",
            "/support/acme/case/case-1?%73ection=history",
            "/support/acme/case/case-1?section=%68istory",
            "/support/acme/case/case-1?%72ecordSection=%68istory",
            "/support/acme/case/case-1?recordSection=%zz",
            "/support/acme/case/case-1?recordSection=over+view",
            "/support/acme/case/case-1?section=overview&section=overview",
            "/support/acme/case/case-1?recordSection=overview&recordSection=overview",
            "/support/acme/case/case-1?section=overview&recordSection=history",
            "/support/acme/case/case-1?recordSection=overview&%72ecordSection=history",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/history",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/overview/extra",
            "/holdings/acme/customers-sales/customers/service/cases/has space/overview",
            "/holdings/acme/customers-sales/customers/service/cases/case-1?recordSection=history",
            "/holdings/acme/customers-sales/customers/service/cases/case-1?%73ection=history",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/overview?section=overview&section=overview",
            "/holdings/acme/@record/customers-sales/customers/service/cases/case-1/history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/support/other/case/case-1",
            "/support/other/case/case-1/overview",
            "/support/ACME/case/case-1/overview",
            "/holdings/other/customers-sales/customers/service/cases/case-1",
            "/holdings/other/customers-sales/customers/service/cases/case-1/overview",
            "/holdings/other/customers-sales/customers/service/cases",
            "/holdings/other/@record/customers-sales/customers/service/cases/case-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(entry_for("acme", None), Entry::Nav);
        for raw in [
            "/support/acme",
            "/holdings/acme/customers-sales/customers/service/casesXYZ/case-1/overview",
            "/holdings/acme/home",
            "/holdings/acme/administration/agents/records/agent_assignment/asg-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some(format!("/support/acme/case/{}/overview", "x".repeat(201)))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/customers/service/cases/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        for path in [
            "/support/acme/case/case-1",
            "/support/acme/case/case-1/overview",
            "/holdings/acme/customers-sales/customers/service/cases/case-1",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/overview",
            "/holdings/acme/@record/customers-sales/customers/service/cases/case-1/overview",
        ] {
            assert!(entry_path(path), "{path}");
        }
        for path in [
            "/support/acme/case/case-1/history",
            "/support/acme/case/case-1/",
            "/support/ACME/case/case-1/overview",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/history",
            "/holdings/acme/@record/customers-sales/customers/service/cases/case-1/history",
        ] {
            assert!(!entry_path(path), "{path}");
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/customers-sales/customers/service/cases/case-1/overview".to_owned()),
        );
        let current = Some(Link::Case("case-1".to_owned(), None));
        let linked = entry_for("acme", Some("/support/acme/case/case-1/overview".to_owned()));
        assert_eq!(
            route_action(Screen::CaseRecord, current.as_ref(), false, &linked, &foreign),
            RouteAction::Stay
        );
    }

    #[test]
    fn canonical_session_links_resolve_with_current_native_port() {
        assert!(session_section_ok("overview"));
        assert!(!session_section_ok(""));
        assert!(!session_section_ok("history"));
        assert!(!session_section_ok("Overview"));
        assert!(session_query_ok("/support/acme/session/session-1"));
        assert!(session_query_ok(
            "/support/acme/session/session-1?recordSection=overview"
        ));
        assert!(session_query_ok(
            "/support/acme/session/session-1?section=overview#top"
        ));
        assert!(!session_query_ok(
            "/support/acme/session/session-1?recordSection=history"
        ));
        assert!(!session_query_ok("/support/acme/session/session-1?section="));
        assert!(session_query_ok(
            "/support/acme/session/session-1?%72ecordSection=overview"
        ));
        assert!(session_query_ok(
            "/support/acme/session/session-1?recordSection=%6fverview"
        ));
        assert!(!session_query_ok(
            "/support/acme/session/session-1?%72ecordSection=history"
        ));
        assert!(!session_query_ok(
            "/support/acme/session/session-1?section=%68istory"
        ));
        assert!(!session_query_ok(
            "/support/acme/session/session-1?recordSection=%zz"
        ));
        assert!(!session_query_ok(
            "/support/acme/session/session-1?recordSection=over+view"
        ));
        assert!(!session_query_ok(
            "/support/acme/session/session-1?section=overview&section=overview"
        ));
        assert!(!session_query_ok(
            "/support/acme/session/session-1?section=overview&recordSection=overview"
        ));
        assert!(!session_query_ok(
            "/support/acme/session/session-1?recordSection=overview&%72ecordSection=history"
        ));
        let linked = Entry::Link(Link::Session("session-1".to_owned(), None));
        for raw in [
            "/support/acme/session/session-1",
            "/support/acme/session/session-1?recordSection=overview",
            "/support/acme/session/session-1?section=overview",
            "/support/acme/session/session-1?%72ecordSection=overview",
            "/support/acme/session/session-1?recordSection=%6fverview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        let sectioned = Entry::Link(Link::Session(
            "session-1".to_owned(),
            Some("overview".to_owned()),
        ));
        for raw in [
            "/support/acme/session/session-1/overview",
            "/support/acme/session/session-1/overview?recordSection=overview",
            "/support/acme/session/session-1/overview?tab=activity",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                sectioned,
                "{raw}"
            );
        }
        let canonical =
            entry_for("acme", Some("/support/acme/session/session-1/overview".to_owned()));
        assert_eq!(canonical, sectioned);
        assert_eq!(
            follow(&Entry::Nav, &canonical),
            Some((
                Screen::Session,
                Some(Link::Session(
                    "session-1".to_owned(),
                    Some("overview".to_owned())
                ))
            ))
        );
        let current = Some(Link::Session("session-1".to_owned(), None));
        assert_eq!(
            route_action(Screen::Session, current.as_ref(), false, &Entry::Nav, &canonical),
            RouteAction::Apply(
                Screen::Session,
                Some(Link::Session(
                    "session-1".to_owned(),
                    Some("overview".to_owned())
                ))
            )
        );
        assert_eq!(
            route_action(Screen::Session, current.as_ref(), true, &Entry::Nav, &canonical),
            RouteAction::Defer(
                Screen::Session,
                Some(Link::Session(
                    "session-1".to_owned(),
                    Some("overview".to_owned())
                ))
            )
        );
        let dirty_next = entry_for(
            "acme",
            Some("/support/acme/session/session-2/overview".to_owned()),
        );
        assert_eq!(
            route_action(Screen::Session, current.as_ref(), true, &linked, &dirty_next),
            RouteAction::Defer(
                Screen::Session,
                Some(Link::Session(
                    "session-2".to_owned(),
                    Some("overview".to_owned())
                ))
            )
        );
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        let view = mount.find("SessionView").expect("session view");
        assert!(gate_at < port && port < view);
        assert!(mount.contains("entry_for(&stand.slug, raw_route(&stand.slug))"));
        assert!(mount.contains("SessionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_session_section.clone() }"));
        assert_eq!(mount.matches("session_section.set(None);").count(), 2);
        assert!(source.contains("SessionRecordSection(port.0, slug, id, section)"));
        assert!(source.contains("SessionRecord(port.0, slug, id)"));
    }

    #[test]
    fn session_links_distinguish_unknown_section_denied_record_and_no_selection() {
        for raw in [
            "/support/acme/session/session-1/history",
            "/support/acme/session/session-1/documents",
            "/support/acme/session/session-1/Overview",
            "/support/acme/session/session-1/ overview",
            "/support/acme/session/session-1/",
            "/support/acme/session/session-1/overview/extra",
            "/support/acme/session//overview",
            "/support/acme/session/has space/overview",
            "/support/acme/session/session-1?recordSection=history",
            "/support/acme/session/session-1?section=history",
            "/support/acme/session/session-1?section=",
            "/support/acme/session/session-1/overview?section=history",
            "/support/acme/session/session-1?%72ecordSection=history",
            "/support/acme/session/session-1/overview?%72ecordSection=history",
            "/support/acme/session/session-1?record%53ection=history",
            "/support/acme/session/session-1?%73ection=history",
            "/support/acme/session/session-1?section=%68istory",
            "/support/acme/session/session-1?%72ecordSection=%68istory",
            "/support/acme/session/session-1?recordSection=%zz",
            "/support/acme/session/session-1?recordSection=over+view",
            "/support/acme/session/session-1?section=overview&section=overview",
            "/support/acme/session/session-1?recordSection=overview&recordSection=overview",
            "/support/acme/session/session-1?section=overview&recordSection=history",
            "/support/acme/session/session-1?recordSection=overview&%72ecordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/support/other/session/session-1",
            "/support/other/session/session-1/overview",
            "/support/ACME/session/session-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(entry_for("acme", None), Entry::Nav);
        for raw in ["/support/acme", "/", "/nowhere"] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/support/acme/session/{}/overview", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        for path in [
            "/support/acme/session/session-1",
            "/support/acme/session/session-1/overview",
        ] {
            assert!(entry_path(path), "{path}");
        }
        for path in [
            "/support/acme/session/session-1/history",
            "/support/acme/session/session-1/",
            "/support/ACME/session/session-1/overview",
        ] {
            assert!(!entry_path(path), "{path}");
        }
        let foreign = entry_for(
            "acme",
            Some("/support/other/session/session-1/overview".to_owned()),
        );
        let current = Some(Link::Session("session-1".to_owned(), None));
        let linked = entry_for("acme", Some("/support/acme/session/session-1/overview".to_owned()));
        assert_eq!(
            route_action(Screen::Session, current.as_ref(), false, &linked, &foreign),
            RouteAction::Stay
        );
    }

    #[test]
    fn holdings_incident_session_portal_records_open_scoped_screens_only() {
        assert!(incident_section_ok("overview"));
        assert!(!incident_section_ok("history"));
        let root = entry_for("acme", Some("/support/acme".to_owned()));
        let base = "/holdings/acme/customers-sales/customers/service";
        let record_base = "/holdings/acme/@record/customers-sales/customers/service";
        for (child, id, link, screen) in [
            (
                "incidents",
                "inc-1",
                Link::Incident("inc-1".to_owned(), None),
                Screen::Incident,
            ),
            (
                "sessions",
                "ses-1",
                Link::Session("ses-1".to_owned(), None),
                Screen::Session,
            ),
        ] {
            for raw in [
                format!("{base}/{child}/{id}"),
                format!("{base}/{child}/{id}/overview"),
                format!("{record_base}/{child}/{id}"),
                format!("{record_base}/{child}/{id}/overview"),
            ] {
                let expected = if raw.ends_with("/overview") {
                    match child {
                        "incidents" => Link::Incident(
                            id.to_owned(),
                            Some("overview".to_owned()),
                        ),
                        _ => Link::Session(
                            id.to_owned(),
                            Some("overview".to_owned()),
                        ),
                    }
                } else {
                    link.clone()
                };
                let entry = entry_for("acme", Some(raw.clone()));
                assert_eq!(entry, Entry::Link(expected.clone()), "{raw}");
                assert_eq!(
                    follow(&Entry::Nav, &entry),
                    Some((screen, Some(expected.clone()))),
                    "{raw}"
                );
                assert!(entry_path(&raw), "{raw}");
                let foreign = entry_for(
                    "acme",
                    Some(raw.replacen("/holdings/acme", "/holdings/other", 1)),
                );
                assert_eq!(foreign, Entry::Unavailable, "{raw}");
                assert_eq!(
                    route_action(screen, Some(&expected), false, &entry, &foreign),
                    RouteAction::Stay,
                    "{raw}"
                );
                assert_eq!(
                    route_action(screen, Some(&expected), true, &entry, &root),
                    RouteAction::Defer(Screen::Home, None),
                    "{raw}"
                );
            }
            for raw in [
                format!("{base}/{child}/{id}/history"),
                format!("{base}/{child}/{id}/overview/extra"),
                format!("{base}/{child}/has space/overview"),
            ] {
                assert_eq!(
                    entry_for("acme", Some(raw.clone())),
                    Entry::Unavailable,
                    "{raw}"
                );
                assert!(!entry_path(&raw), "{raw}");
            }
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/incidents/inc-1?tab=activity"))
            ),
            Entry::Link(Link::Incident("inc-1".to_owned(), None))
        );
        assert!(incident_query_ok("/x?recordSection=overview"));
        assert!(incident_query_ok("/x?tab=activity"));
        for raw in [
            format!("{base}/incidents/inc-1?recordSection=history"),
            format!("{base}/incidents/inc-1/overview?section=history"),
            format!("{base}/incidents/inc-1?section="),
            format!("{base}/incidents/inc-1?%72ecordSection=history"),
            format!("{base}/incidents/inc-1?section=%68istory"),
            format!("{base}/incidents/inc-1?section=overview&section=overview"),
            format!("{record_base}/incidents/inc-1?recordSection=history"),
            "/support/acme/incident/inc-1?recordSection=history".to_owned(),
            "/support/acme/incident/inc-1?section=history".to_owned(),
            "/support/other/incident/inc-1".to_owned(),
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
                Some("/support/acme/incident/inc-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Incident("inc-1".to_owned(), None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/incident/inc-1/overview".to_owned())
            ),
            Entry::Link(Link::Incident(
                "inc-1".to_owned(),
                Some("overview".to_owned())
            ))
        );
        assert!(entry_path("/support/acme/incident/inc-1/overview"));
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/incident/inc-1/history".to_owned())
            ),
            Entry::Unavailable
        );
        assert!(!entry_path("/support/acme/incident/inc-1/history"));
        for raw in [
            "/support/acme/incident/inc-1?section=overview&section=overview".to_owned(),
            "/support/acme/incident/inc-1?recordSection=overview&section=overview".to_owned(),
            "/support/acme/incident/inc-1?recordSection=history".to_owned(),
            format!("{base}/incidents/inc-1?%72ecordSection=overview&section=overview"),
            format!("{record_base}/incidents/inc-1?recordSection=%zz"),
            format!("{base}/incidents/inc-1/overview?section=overview&section=overview"),
        ] {
            assert!(!entry_path(&raw), "{raw}");
        }
        assert!(entry_path("/support/acme/incident/inc-1?recordSection=overview"));
        assert!(entry_path(&format!("{base}/incidents/inc-1?tab=activity")));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/sessions/ses-1?recordSection=overview"))
            ),
            Entry::Link(Link::Session("ses-1".to_owned(), None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/sessions/ses-1?recordSection=history"))
            ),
            Entry::Unavailable
        );
        let portal = Link::PortalRecord("por-1".to_owned());
        for raw in [
            format!("{base}/portal/por-1"),
            format!("{record_base}/portal/por-1"),
        ] {
            let entry = entry_for("acme", Some(raw.clone()));
            assert_eq!(entry, Entry::Link(portal.clone()), "{raw}");
            assert_eq!(
                follow(&Entry::Nav, &entry),
                Some((Screen::PortalRecord, Some(portal.clone()))),
                "{raw}"
            );
            assert!(entry_path(&raw), "{raw}");
            let foreign = entry_for(
                "acme",
                Some(raw.replacen("/holdings/acme", "/holdings/other", 1)),
            );
            assert_eq!(
                route_action(Screen::PortalRecord, Some(&portal), false, &entry, &foreign),
                RouteAction::Stay,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some(format!("{base}/portal/por-1/overview"))),
            Entry::Unavailable
        );
        assert!(!entry_path(&format!("{base}/portal/por-1/overview")));
        assert_eq!(
            entry_for("acme", Some(format!("{base}/sla/pol-1"))),
            Entry::Nav
        );
        assert!(!entry_path(&format!("{base}/sla/pol-1")));
        assert!(!entry_path(
            "/holdings/ACME/customers-sales/customers/service/incidents/inc-1"
        ));
        let source = include_str!("support.rs");
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSupportPort::new").expect("port");
        for view in ["IncidentView", "SessionView", "PortalRecordView"] {
            let view_at = mount.find(view).expect("record view");
            assert!(gate_at < port && port < view_at, "{view}");
        }
        assert!(mount.contains("entry_for(&stand.slug, raw_route(&stand.slug))"));
        assert!(mount.contains("IncidentView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_incident_section.clone() }"));
        assert_eq!(mount.matches("incident_section.set(None);").count(), 2);
        assert!(source.contains("IncidentRecordSection(port.0, slug, id, section)"));
        assert!(source.contains("IncidentRecord(port.0, slug, id)"));
    }

    #[test]
    fn entry_path_matches_bare_path_and_guards_case_session_queries() {
        for path in [
            "/support/acme/desk/req-1/overview?recordSection=overview",
            "/support/acme/desk/req-1/overview#top",
            "/support/acme/case/case-1/overview?recordSection=overview",
            "/support/acme/case/case-1?recordSection=overview",
            "/support/acme/session/session-1/overview?recordSection=overview",
            "/support/acme/session/session-1?section=overview",
            "/support/acme/desk-new?kind=service",
            "/holdings/acme/services/desk/req-1/overview?recordSection=overview",
            "/holdings/acme/customers-sales/customers/service/cases/case-1?recordSection=overview",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/overview?recordSection=overview",
            "/holdings/acme/@record/customers-sales/customers/service/cases/case-1/overview?recordSection=overview",
            "/holdings/acme/customers-sales/customers/service/sessions/ses-1?recordSection=overview",
            "/holdings/acme/@record/customers-sales/customers/service/sessions/ses-1/overview?section=overview",
            "/holdings/acme/customers-sales/customers/service/incidents/inc-1/overview?recordSection=overview",
            "/support/acme/incident/inc-1/overview",
            "/support/acme/incident/inc-1/overview?recordSection=overview",
        ] {
            assert!(entry_path(path), "{path}");
        }
        for path in [
            "/support/acme/case/case-1?section=overview&section=overview",
            "/support/acme/case/case-1/overview?section=overview&section=overview",
            "/support/acme/case/case-1/overview?recordSection=history",
            "/support/acme/session/session-1?recordSection=history",
            "/support/acme/session/session-1/overview?recordSection=%zz",
            "/support/acme/desk/req-1/overview?recordSection=history",
            "/holdings/acme/customers-sales/customers/service/cases/case-1?recordSection=history",
            "/holdings/acme/@record/customers-sales/customers/service/cases/case-1/overview?section=overview&section=overview",
            "/holdings/acme/customers-sales/customers/service/sessions/ses-1?section=history",
            "/holdings/acme/@record/customers-sales/customers/service/sessions/ses-1/overview?%72ecordSection=history",
            "/support/acme/incident/inc-1/history",
            "/support/acme/incident/inc-1/overview?section=history",
        ] {
            assert!(!entry_path(path), "{path}");
        }
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fcustomers-sales%2Fcustomers%2Fservice";
        let role = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/customers-sales/customers/service".to_owned(),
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
                next: "/holdings/acme/customers-sales/customers/service".to_owned(),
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
        assert!(entry_path(&format!(
            "/holdings/acme/choose-work-role?companyId=co-acme&next={next}"
        )));
        assert!(entry_path(&format!(
            "/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=access-changed&extra=1#frag"
        )));
        for raw in [
            "/holdings/acme/choose-work-role".to_owned(),
            format!("/holdings/acme/choose-work-role?companyId=co-acme&companyId=co-other&next={next}"),
            format!("/holdings/acme/choose-work-role?companyId=co-acme&next={next}&next={next}"),
            format!("/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=a&notice=b"),
            format!("/holdings/acme/choose-work-role?companyId=co-acme&next=%zz"),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"
                .to_owned(),
            "/holdings/acme/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
        ] {
            assert!(!entry_path(&raw), "{raw}");
        }
        assert!(entry_path(&format!(
            "/choose-work-role?companyId=co-acme&next={next}"
        )));
        assert!(entry_path(&format!(
            "/choose-work-role?companyId=co-acme&next={next}&notice=access-changed&extra=1#frag"
        )));
        for raw in [
            "/choose-work-role".to_owned(),
            format!("/choose-work-role?companyId=co-acme&companyId=co-other&next={next}"),
            format!("/choose-work-role?companyId=co-acme&next={next}&next={next}"),
            format!("/choose-work-role?companyId=co-acme&next={next}&notice=a&notice=b"),
            format!("/choose-work-role?companyId=co-acme&next=%zz"),
            format!("/choose-work-role?companyId=co-acme&next={next}&&notice=access-changed"),
        ] {
            assert!(!entry_path(&raw), "{raw}");
            assert_eq!(entry_for("acme", Some(raw.clone())), Entry::Unavailable, "{raw}");
        }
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
            format!("/holdings/%61cme/choose-work-role?companyId=co-acme&next={next}"),
            format!("/support/acme/choose-work-role?companyId=co-acme&next={next}"),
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
                "",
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
                    next: "/holdings/acme/customers-sales/customers/service".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &role), None);
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/choose-work-role?companyId=co-acme".to_owned()),
        );
        assert_eq!(follow(&role, &foreign), None);
        assert_eq!(
            follow(&role, &entry_for("acme", Some("/support/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        let ticket = entry_for("acme", Some("/support/acme/ticket/ticket-1".to_owned()));
        let current = Some(Link::Ticket("ticket-1".to_owned(), None));
        let role_link = Some(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/customers-sales/customers/service".to_owned(),
            changed: false,
        }));
        assert_eq!(
            route_action(Screen::Ticket, current.as_ref(), true, &ticket, &role),
            RouteAction::Defer(Screen::RoleChoice, role_link.clone())
        );
        assert_eq!(
            route_action(Screen::Ticket, current.as_ref(), false, &ticket, &role),
            RouteAction::Apply(Screen::RoleChoice, role_link)
        );
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "sup-role-choice");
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
        let source = include_str!("support.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("role.next.split('/').nth(2) != Some(slug)"));
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("role.company == context.company()"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_at = mount
            .find("role.company == context.company()")
            .expect("role gate");
        assert!(gate_at < role_at);
    }

    #[test]
    fn launch_continues_only_for_the_signed_in_company_and_holding() {
        let launch = Entry::Link(Link::Launch(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/home".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome".to_owned()),
            ),
            launch
        );
        assert_eq!(continued_entry("acme", launch.clone(), "co-acme"), Entry::Nav);
        assert_eq!(
            continued_entry("acme", launch.clone(), "co-other"),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/home".to_owned(),
                changed: true,
            }))
        );
        let record_launch = entry_for(
            "acme",
            Some(
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fcustomers%2Fservice%2Fcases%2Fcase-1"
                    .to_owned(),
            ),
        );
        assert_eq!(
            continued_entry("acme", record_launch.clone(), "co-acme"),
            Entry::Link(Link::Case("case-1".to_owned(), None))
        );
        assert_eq!(
            follow(&Entry::Nav, &record_launch),
            Some((
                Screen::Home,
                Some(Link::Launch(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/customers-sales/customers/service/cases/case-1"
                        .to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned()),
            ),
            Entry::Unavailable
        );
        for raw in [
            "/launch",
            "/launch?next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme",
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome",
            "/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert!(!entry_path(raw), "{raw}");
        }
        assert!(entry_path(
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"
        ));
        for raw in [
            "/launch?companyId=co-acme&companyId=co-other&next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&notice=a&notice=b",
            "/launch?companyId=co-acme&next=%zz",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&&notice=access-changed",
        ] {
            assert!(!entry_path(raw), "{raw}");
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(launch_entry_for("acme", None), Entry::Unavailable);
        let source = include_str!("support.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn launch_entry_for(slug: &str, query: Option<&str>)"));
        assert!(production.contains("fn continued_entry(slug: &str, entry: Entry, company: &str)"));
        let start = source.find("pub fn SupportStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("continued_entry("));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let continued_at = mount.find("continued_entry(").expect("launch continuation");
        assert!(gate_at < continued_at);
    }
}
