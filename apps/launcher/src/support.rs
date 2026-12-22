use std::sync::Arc;

use dioxus::prelude::*;
use erpx_support_product_ui::{
    CaseList, CaseRecord, CustomerPortalList, CustomerPortalRecord, DeskList, DeskNew,
    DeskNewGuard, DeskRecord, HttpSupportPort, IncidentList, IncidentRecord, PortalList,
    PortalRecord, ServiceTeamList, ServiceTeamRecord, SessionList, SessionRecord, SlaList,
    SlaRecord, SupportHome, SupportPort, TicketList, TicketNewFromSource, TicketRecord,
    desk_request_kind,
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

fn case_section_ok(section: &str) -> bool {
    section == "overview"
}

fn case_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn session_section_ok(section: &str) -> bool {
    section == "overview"
}

fn session_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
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
    Ticket(String),
    DeskList,
    CaseList,
    IncidentList,
    SessionList,
    SlaList,
    PortalList,
    Desk(String),
    DeskNew { kind: String, from: String },
    SourceNew {
        kind: String,
        id: String,
        version: String,
    },
    Case(String),
    Incident(String),
    Session(String),
    Sla(String),
    ServiceTeam(String),
    PortalRecord(String),
    CustomerPortalList,
    CustomerPortal(String),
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
                        .and_then(clean_id)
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
    if path.starts_with("/holdings/") {
        return case_entry(path, slug, &raw);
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
        return Entry::Link(Link::Case(id.to_owned()));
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
        return Entry::Link(Link::Session(id.to_owned()));
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "support" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    match parts[3] {
        "ticket" => Entry::Link(Link::Ticket(id.to_owned())),
        "desk" => Entry::Link(Link::Desk(id.to_owned())),
        "case" if case_query_ok(&raw) => Entry::Link(Link::Case(id.to_owned())),
        "incident" => Entry::Link(Link::Incident(id.to_owned())),
        "session" if session_query_ok(&raw) => Entry::Link(Link::Session(id.to_owned())),
        "sla" => Entry::Link(Link::Sla(id.to_owned())),
        "service-teams" => Entry::Link(Link::ServiceTeam(id.to_owned())),
        "portal" => Entry::Link(Link::PortalRecord(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn case_entry(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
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
        Some(&"portal") => Some(Link::PortalList),
        _ => None,
    };
    if parts.len() == at + 4 {
        return match bare {
            Some(link) => Entry::Link(link),
            None => Entry::Nav,
        };
    }
    if parts.get(at + 3) != Some(&"cases") {
        return Entry::Nav;
    }
    let id_at = at + 4;
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.trim() != id || clean_id(id).is_none() || !case_query_ok(raw) {
        return Entry::Unavailable;
    }
    if parts.len() == id_at + 2 && !case_section_ok(parts[id_at + 1]) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Case(id.to_owned()))
}

#[allow(dead_code)]
pub(crate) fn entry_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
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
        return valid_slug(slug);
    }
    match parts.as_slice() {
        ["", "support", slug] => valid_slug(slug),
        ["", "support", slug, "desk-new"] => valid_slug(slug),
        ["", "holdings", slug, "support"] => valid_slug(slug),
        ["", "support", slug, "case", id, section] => {
            valid_slug(slug)
                && case_section_ok(section)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "support", slug, "session", id, section] => {
            valid_slug(slug)
                && session_section_ok(section)
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "customers-sales", "customers", "service"] => valid_slug(slug),
        ["", "holdings", slug, "@record", "customers-sales", "customers", "service"] => {
            valid_slug(slug)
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
            valid_slug(slug) && clean_id(id).is_some_and(|value| value == *id)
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
                && clean_id(id).is_some_and(|value| value == *id)
        }
        ["", "holdings", slug, "@record", "customers-sales", "customers", "service", "cases", id] => {
            valid_slug(slug) && clean_id(id).is_some_and(|value| value == *id)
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
                && clean_id(id).is_some_and(|value| value == *id)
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
                && clean_id(id).is_some_and(|value| value == *id)
        }
        _ => false,
    }
}

fn desk_new_entry(raw: &str) -> Entry {
    let query = raw
        .split_once('?')
        .map(|(_, query)| query.split('#').next().unwrap_or_default())
        .unwrap_or_default();
    let mut kind: Option<&str> = None;
    let mut from: Option<&str> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        match name {
            "kind" if kind.is_none() => kind = Some(value),
            "from" if from.is_none() => from = Some(value),
            _ => {}
        }
    }
    let Some(kind) = desk_request_kind(kind.unwrap_or_default()) else {
        return Entry::Unavailable;
    };
    let from = match from.unwrap_or_default().trim() {
        "" => String::new(),
        value => match clean_id(value) {
            Some(id) => id,
            None => return Entry::Unavailable,
        },
    };
    Entry::Link(Link::DeskNew {
        kind: kind.to_owned(),
        from,
    })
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
        let decoded_name = source_query_id(name);
        match decoded_name.as_deref() {
            Some("sourceKind") if kind.is_none() => kind = Some(value),
            Some("sourceId") if id.is_none() => id = Some(value),
            Some("sourceVersion") if version.is_none() => version = Some(value),
            Some("new") if fresh.is_none() => fresh = Some(value),
            Some("sourceKind" | "sourceId" | "sourceVersion" | "new") => {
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
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Ticket(_) => Screen::Ticket,
                Link::DeskList => Screen::Desk,
                Link::CaseList => Screen::Case,
                Link::IncidentList => Screen::Incidents,
                Link::SessionList => Screen::Sessions,
                Link::SlaList => Screen::Sla,
                Link::PortalList => Screen::Portal,
                Link::Desk(_) => Screen::DeskRecord,
                Link::DeskNew { .. } => Screen::DeskNew,
                Link::SourceNew { .. } => Screen::SourceNew,
                Link::Case(_) => Screen::CaseRecord,
                Link::Incident(_) => Screen::Incident,
                Link::Session(_) => Screen::Session,
                Link::Sla(_) => Screen::SlaRecord,
                Link::ServiceTeam(_) => Screen::ServiceTeamRecord,
                Link::PortalRecord(_) => Screen::PortalRecord,
                Link::CustomerPortalList => Screen::CustomerPortal,
                Link::CustomerPortal(_) => Screen::CustomerPortalRecord,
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
    let Some((target, link)) = follow(prev, next) else {
        return RouteAction::Stay;
    };
    if dirty && (target != current || link.as_ref() != current_link) {
        return RouteAction::Defer(target, link);
    }
    RouteAction::Apply(target, link)
}

fn apply_link(
    link: Option<Link>,
    mut ticket_text: Signal<String>,
    mut ticket_id: Signal<Option<String>>,
    mut desk_text: Signal<String>,
    mut desk_id: Signal<Option<String>>,
    mut case_text: Signal<String>,
    mut case_id: Signal<Option<String>>,
    mut incident_text: Signal<String>,
    mut incident_id: Signal<Option<String>>,
    mut session_text: Signal<String>,
    mut session_id: Signal<Option<String>>,
    mut sla_text: Signal<String>,
    mut sla_id: Signal<Option<String>>,
    mut team_text: Signal<String>,
    mut team_id: Signal<Option<String>>,
    mut portal_text: Signal<String>,
    mut portal_id: Signal<Option<String>>,
    mut desk_new: Signal<Option<(String, String)>>,
    mut customer_id: Signal<Option<String>>,
    mut source_new: Signal<Option<(String, String, String)>>,
) {
    match link {
        Some(Link::Ticket(id)) => {
            ticket_text.set(id.clone());
            ticket_id.set(Some(id));
        }
        Some(
            Link::DeskList
            | Link::CaseList
            | Link::IncidentList
            | Link::SessionList
            | Link::SlaList
            | Link::PortalList,
        ) => {}
        Some(Link::Desk(id)) => {
            desk_text.set(id.clone());
            desk_id.set(Some(id));
        }
        Some(Link::DeskNew { kind, from }) => {
            desk_new.set(Some((kind, from)));
        }
        Some(Link::SourceNew { kind, id, version }) => {
            source_new.set(Some((kind, id, version)));
        }
        Some(Link::Case(id)) => {
            case_text.set(id.clone());
            case_id.set(Some(id));
        }
        Some(Link::Incident(id)) => {
            incident_text.set(id.clone());
            incident_id.set(Some(id));
        }
        Some(Link::Session(id)) => {
            session_text.set(id.clone());
            session_id.set(Some(id));
        }
        Some(Link::Sla(id)) => {
            sla_text.set(id.clone());
            sla_id.set(Some(id));
        }
        Some(Link::ServiceTeam(id)) => {
            team_text.set(id.clone());
            team_id.set(Some(id));
        }
        Some(Link::PortalRecord(id)) => {
            portal_text.set(id.clone());
            portal_id.set(Some(id));
        }
        Some(Link::CustomerPortal(id)) => {
            customer_id.set(Some(id));
        }
        Some(Link::CustomerPortalList) => {}
        None => {}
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

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    SupportHome(port.0, slug)
}

#[component]
fn TicketsView(port: Port, slug: String) -> Element {
    TicketList(port.0, slug)
}

#[component]
fn TicketView(port: Port, slug: String, id: String) -> Element {
    TicketRecord(port.0, slug, id)
}

#[component]
fn DeskView(port: Port, slug: String) -> Element {
    DeskList(port.0, slug)
}

#[component]
fn DeskRecordView(port: Port, slug: String, id: String) -> Element {
    DeskRecord(port.0, slug, id)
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
fn CaseRecordView(port: Port, slug: String, id: String) -> Element {
    CaseRecord(port.0, slug, id)
}

#[component]
fn IncidentsView(port: Port, slug: String) -> Element {
    IncidentList(port.0, slug)
}

#[component]
fn IncidentView(port: Port, slug: String, id: String) -> Element {
    IncidentRecord(port.0, slug, id)
}

#[component]
fn SessionsView(port: Port, slug: String) -> Element {
    SessionList(port.0, slug)
}

#[component]
fn SessionView(port: Port, slug: String, id: String) -> Element {
    SessionRecord(port.0, slug, id)
}

#[component]
fn SlaView(port: Port, slug: String) -> Element {
    SlaList(port.0, slug)
}

#[component]
fn SlaRecordView(port: Port, slug: String, id: String) -> Element {
    SlaRecord(port.0, slug, id)
}

#[component]
fn PortalView(port: Port, slug: String) -> Element {
    PortalList(port.0, slug)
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
fn ServiceTeamRecordView(port: Port, slug: String, id: String) -> Element {
    ServiceTeamRecord(port.0, slug, id)
}

#[component]
fn CustomerPortalView(port: Port, slug: String) -> Element {
    CustomerPortalList(port.0, slug)
}

#[component]
fn CustomerPortalRecordView(port: Port, slug: String, id: String) -> Element {
    CustomerPortalRecord(port.0, slug, id)
}

#[component]
pub fn SupportStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("SUPPORT");
    let fallback = crate::select::context("SUPPORT");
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
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Support sign in required",
                    h2 { class: "sup-h2", "Sign in required" }
                    p { class: "sup-muted", "Sign in and choose a company workspace to open Support." }
                }
            }
        };
    };
    let tenant = tenant_key(&context);
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut http = HttpSupportPort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone());
        if let Some(user_id) = &scope.user {
            http = http.with_context_user(user_id.clone());
        }
        let built: Arc<dyn SupportPort> = Arc::new(http);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port: Arc<dyn SupportPort> = memo.read().clone().1.expect("memoized support port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Ticket(_)) => Screen::Ticket,
        Entry::Link(Link::DeskList) => Screen::Desk,
        Entry::Link(Link::CaseList) => Screen::Case,
        Entry::Link(Link::IncidentList) => Screen::Incidents,
        Entry::Link(Link::SessionList) => Screen::Sessions,
        Entry::Link(Link::SlaList) => Screen::Sla,
        Entry::Link(Link::PortalList) => Screen::Portal,
        Entry::Link(Link::Desk(_)) => Screen::DeskRecord,
        Entry::Link(Link::DeskNew { .. }) => Screen::DeskNew,
        Entry::Link(Link::SourceNew { .. }) => Screen::SourceNew,
        Entry::Link(Link::Case(_)) => Screen::CaseRecord,
        Entry::Link(Link::Incident(_)) => Screen::Incident,
        Entry::Link(Link::Session(_)) => Screen::Session,
        Entry::Link(Link::Sla(_)) => Screen::SlaRecord,
        Entry::Link(Link::ServiceTeam(_)) => Screen::ServiceTeamRecord,
        Entry::Link(Link::PortalRecord(_)) => Screen::PortalRecord,
        Entry::Link(Link::CustomerPortalList) => Screen::CustomerPortal,
        Entry::Link(Link::CustomerPortal(_)) => Screen::CustomerPortalRecord,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_ticket = match &entry {
        Entry::Link(Link::Ticket(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_desk = match &entry {
        Entry::Link(Link::Desk(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_case = match &entry {
        Entry::Link(Link::Case(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_incident = match &entry {
        Entry::Link(Link::Incident(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_session = match &entry {
        Entry::Link(Link::Session(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_sla = match &entry {
        Entry::Link(Link::Sla(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_team = match &entry {
        Entry::Link(Link::ServiceTeam(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_portal = match &entry {
        Entry::Link(Link::PortalRecord(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_desk_new = match &entry {
        Entry::Link(Link::DeskNew { kind, from }) => Some((kind.clone(), from.clone())),
        _ => None,
    };
    let linked_customer_portal = match &entry {
        Entry::Link(Link::CustomerPortal(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_source_new = match &entry {
        Entry::Link(Link::SourceNew { kind, id, version }) => {
            Some((kind.clone(), id.clone(), version.clone()))
        }
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut ticket_text = use_signal(|| linked_ticket.clone().unwrap_or_default());
    let mut ticket_id = use_signal(|| linked_ticket.clone());
    let mut desk_text = use_signal(|| linked_desk.clone().unwrap_or_default());
    let mut desk_id = use_signal(|| linked_desk.clone());
    let mut case_text = use_signal(|| linked_case.clone().unwrap_or_default());
    let mut case_id = use_signal(|| linked_case.clone());
    let mut incident_text = use_signal(|| linked_incident.clone().unwrap_or_default());
    let mut incident_id = use_signal(|| linked_incident.clone());
    let mut session_text = use_signal(|| linked_session.clone().unwrap_or_default());
    let mut session_id = use_signal(|| linked_session.clone());
    let mut sla_text = use_signal(|| linked_sla.clone().unwrap_or_default());
    let mut sla_id = use_signal(|| linked_sla.clone());
    let mut team_text = use_signal(|| linked_team.clone().unwrap_or_default());
    let mut team_id = use_signal(|| linked_team.clone());
    let mut portal_text = use_signal(|| linked_portal.clone().unwrap_or_default());
    let mut portal_id = use_signal(|| linked_portal.clone());
    let desk_new = use_signal(|| linked_desk_new.clone());
    let customer_id = use_signal(|| linked_customer_portal.clone());
    let source_new = use_signal(|| linked_source_new.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let mut pending_route = use_signal(|| None::<(Screen, Option<Link>)>);
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            let current = *screen.peek();
            let current_link = match current {
                Screen::Ticket => ticket_id.peek().clone().map(Link::Ticket),
                Screen::Desk => Some(Link::DeskList),
                Screen::Case => Some(Link::CaseList),
                Screen::Incidents => Some(Link::IncidentList),
                Screen::Sessions => Some(Link::SessionList),
                Screen::Sla => Some(Link::SlaList),
                Screen::Portal => Some(Link::PortalList),
                Screen::DeskRecord => desk_id.peek().clone().map(Link::Desk),
                Screen::DeskNew => desk_new
                    .peek()
                    .clone()
                    .map(|(kind, from)| Link::DeskNew { kind, from }),
                Screen::SourceNew => source_new
                    .peek()
                    .clone()
                    .map(|(kind, id, version)| Link::SourceNew { kind, id, version }),
                Screen::CaseRecord => case_id.peek().clone().map(Link::Case),
                Screen::Incident => incident_id.peek().clone().map(Link::Incident),
                Screen::Session => session_id.peek().clone().map(Link::Session),
                Screen::SlaRecord => sla_id.peek().clone().map(Link::Sla),
                Screen::ServiceTeamRecord => {
                    team_id.peek().clone().map(Link::ServiceTeam)
                }
                Screen::PortalRecord => portal_id.peek().clone().map(Link::PortalRecord),
                Screen::CustomerPortalRecord => {
                    customer_id.peek().clone().map(Link::CustomerPortal)
                }
                _ => None,
            };
            match route_action(
                current,
                current_link.as_ref(),
                *desk_dirty.peek(),
                &prev,
                &effect_entry,
            ) {
                RouteAction::Stay => {}
                RouteAction::Apply(target, link) => {
                    screen.set(target);
                    apply_link(
                        link,
                        ticket_text,
                        ticket_id,
                        desk_text,
                        desk_id,
                        case_text,
                        case_id,
                        incident_text,
                        incident_id,
                        session_text,
                        session_id,
                        sla_text,
                        sla_id,
                        team_text,
                        team_id,
                        portal_text,
                        portal_id,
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
    });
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
                    desk_text,
                    desk_id,
                    case_text,
                    case_id,
                    incident_text,
                    incident_id,
                    session_text,
                    session_id,
                    sla_text,
                    sla_id,
                    team_text,
                    team_id,
                    portal_text,
                    portal_id,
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
    let desk_value = desk_text.read().clone();
    let open_desk = desk_id.read().clone();
    let case_value = case_text.read().clone();
    let open_case = case_id.read().clone();
    let incident_value = incident_text.read().clone();
    let open_incident = incident_id.read().clone();
    let session_value = session_text.read().clone();
    let open_session = session_id.read().clone();
    let sla_value = sla_text.read().clone();
    let open_sla = sla_id.read().clone();
    let team_value = team_text.read().clone();
    let open_team = team_id.read().clone();
    let portal_value = portal_text.read().clone();
    let open_portal = portal_id.read().clone();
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
                        TicketView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
                        DeskRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
                        CaseRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
                        IncidentView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
                        SessionView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
                        SlaRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Portal => rsx! {
            div { key: "{active.key()}-{tenant}",
                PortalView { port: view.clone(), slug: slug.clone() }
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
                        ServiceTeamRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
        Entry, Gate, Link, RouteAction, Screen, case_query_ok, case_section_ok, clean_id,
        entry_for, entry_path, follow, gate, lookup_ready, port_scope, route_action,
        session_query_ok, session_section_ok, tenant_key,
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
            Entry::Link(Link::Ticket("ticket-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/desk/ticket-1".to_owned())),
            Entry::Link(Link::Desk("ticket-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/case/ticket-1".to_owned())),
            Entry::Link(Link::Case("ticket-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/incident/incident-1".to_owned())),
            Entry::Link(Link::Incident("incident-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/support/acme/session/session-1".to_owned())),
            Entry::Link(Link::Session("session-1".to_owned()))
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
            Entry::Link(Link::Ticket("ticket-1".to_owned()))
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
        assert!(mount.contains("Sign in required"));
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
        assert_eq!(mount.matches("key: \"{active.key()}-{tenant}\"").count(), 10);
        assert!(mount.contains("key: \"sup-ticket-{tenant}-{id}\""));
        assert!(mount.contains("key: \"sup-desk-new-{tenant}-{kind}-{from}\""));
        assert!(mount.contains("key: \"sup-customer-portal-record-{tenant}-{id}\""));
        assert!(
            !mount.contains("key: \"{active.key()}\","),
            "unscoped screen key must not return"
        );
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
            Entry::Link(Link::Sla("sla-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/support/acme/service-teams/team-1".to_owned())
            ),
            Entry::Link(Link::ServiceTeam("team-1".to_owned()))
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
    fn back_navigation_defers_to_the_desk_guard_when_dirty_and_applies_when_clean() {
        let ticket = entry_for("acme", Some("/support/acme/ticket/ticket-1".to_owned()));
        let next_ticket =
            entry_for("acme", Some("/support/acme/ticket/ticket-2".to_owned()));
        let root = entry_for("acme", Some("/support/acme".to_owned()));
        let desk_new = entry_for(
            "acme",
            Some("/support/acme/desk-new?kind=service&from=req-1".to_owned()),
        );
        let current_ticket = Some(Link::Ticket("ticket-1".to_owned()));
        assert_eq!(
            route_action(Screen::Ticket, current_ticket.as_ref(), false, &ticket, &next_ticket),
            RouteAction::Apply(Screen::Ticket, Some(Link::Ticket("ticket-2".to_owned())))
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
            RouteAction::Defer(Screen::Ticket, Some(Link::Ticket("ticket-1".to_owned())))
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
    fn service_children_open_scoped_lists_not_home() {
        let root = entry_for("acme", Some("/support/acme".to_owned()));
        for (child, link, screen) in [
            ("cases", Link::CaseList, Screen::Case),
            ("incidents", Link::IncidentList, Screen::Incidents),
            ("sessions", Link::SessionList, Screen::Sessions),
            ("sla", Link::SlaList, Screen::Sla),
            ("portal", Link::PortalList, Screen::Portal),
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
        assert!(mount.contains("if prev != effect_entry"));
        assert!(mount.contains("route_action("));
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
        let linked = Entry::Link(Link::Case("case-1".to_owned()));
        for raw in [
            "/support/acme/case/case-1",
            "/support/acme/case/case-1/overview",
            "/support/acme/case/case-1?recordSection=overview",
            "/support/acme/case/case-1?section=overview",
            "/support/acme/case/case-1/overview?recordSection=overview",
            "/support/acme/case/case-1?%72ecordSection=overview",
            "/support/acme/case/case-1?recordSection=%6fverview",
            "/support/acme/case/case-1/overview?tab=activity",
            "/holdings/acme/customers-sales/customers/service/cases/case-1",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/overview",
            "/holdings/acme/customers-sales/customers/service/cases/case-1/overview?recordSection=overview&tab=activity",
            "/holdings/acme/@record/customers-sales/customers/service/cases/case-1",
            "/holdings/acme/@record/customers-sales/customers/service/cases/case-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        let canonical = entry_for(
            "acme",
            Some(
                "/holdings/acme/customers-sales/customers/service/cases/case-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&Entry::Nav, &canonical),
            Some((Screen::CaseRecord, Some(Link::Case("case-1".to_owned()))))
        );
        let current = Some(Link::Case("case-1".to_owned()));
        assert_eq!(
            route_action(Screen::CaseRecord, current.as_ref(), false, &Entry::Nav, &canonical),
            RouteAction::Apply(Screen::CaseRecord, Some(Link::Case("case-1".to_owned())))
        );
        assert_eq!(
            route_action(Screen::CaseRecord, current.as_ref(), true, &Entry::Nav, &canonical),
            RouteAction::Apply(Screen::CaseRecord, Some(Link::Case("case-1".to_owned())))
        );
        let dirty_next = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/customers/service/cases/case-2/overview".to_owned()),
        );
        assert_eq!(
            route_action(Screen::CaseRecord, current.as_ref(), true, &linked, &dirty_next),
            RouteAction::Defer(Screen::CaseRecord, Some(Link::Case("case-2".to_owned())))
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
        assert!(mount.contains("CaseRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }"));
    }

    #[test]
    fn case_query_shared_boundaries_hold_in_entry_for() {
        let linked = Entry::Link(Link::Case("case-1".to_owned()));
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
            "/holdings/acme/customers-sales/customers/service/cases/",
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
            "/holdings/acme/customers-sales/customers/service/incidents/inc-1/overview",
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
        let current = Some(Link::Case("case-1".to_owned()));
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
        let linked = Entry::Link(Link::Session("session-1".to_owned()));
        for raw in [
            "/support/acme/session/session-1",
            "/support/acme/session/session-1/overview",
            "/support/acme/session/session-1?recordSection=overview",
            "/support/acme/session/session-1?section=overview",
            "/support/acme/session/session-1/overview?recordSection=overview",
            "/support/acme/session/session-1?%72ecordSection=overview",
            "/support/acme/session/session-1?recordSection=%6fverview",
            "/support/acme/session/session-1/overview?tab=activity",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        let canonical =
            entry_for("acme", Some("/support/acme/session/session-1/overview".to_owned()));
        assert_eq!(
            follow(&Entry::Nav, &canonical),
            Some((Screen::Session, Some(Link::Session("session-1".to_owned()))))
        );
        let current = Some(Link::Session("session-1".to_owned()));
        assert_eq!(
            route_action(Screen::Session, current.as_ref(), false, &Entry::Nav, &canonical),
            RouteAction::Apply(Screen::Session, Some(Link::Session("session-1".to_owned())))
        );
        assert_eq!(
            route_action(Screen::Session, current.as_ref(), true, &Entry::Nav, &canonical),
            RouteAction::Apply(Screen::Session, Some(Link::Session("session-1".to_owned())))
        );
        let dirty_next = entry_for(
            "acme",
            Some("/support/acme/session/session-2/overview".to_owned()),
        );
        assert_eq!(
            route_action(Screen::Session, current.as_ref(), true, &linked, &dirty_next),
            RouteAction::Defer(Screen::Session, Some(Link::Session("session-2".to_owned())))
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
        assert!(mount.contains("SessionView { port: view.clone(), slug: slug.clone(), id: id.clone() }"));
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
        let current = Some(Link::Session("session-1".to_owned()));
        let linked = entry_for("acme", Some("/support/acme/session/session-1/overview".to_owned()));
        assert_eq!(
            route_action(Screen::Session, current.as_ref(), false, &linked, &foreign),
            RouteAction::Stay
        );
    }
}
