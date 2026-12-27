use std::sync::Arc;

use dioxus::prelude::*;
use erpx_service_product_ui::{
    AgreementScreen, CollaborationList, CustomerPreparationScreen, ExceptionList, ExceptionRecord,
    ExecutiveEvidenceScreen, ExecutiveScreen, HttpServicePort, InboxList, InitialCountRecordScreen,
    InitialCountScreen, JobList, JobRecordSection, OrderCreateScreen, PartsPrerequisitesScreen,
    PartsSetupScreen, RequestScreen, ServiceHome, ServicePort, SupportRecord,
    job_record_section_or_default, job_record_section_supported,
};

use erpx_service_product_ui::screens::ServiceSettingsScreen;

use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap, go,
    launch_path, pick_still_valid, role_query, roles_revoked, selected_still_valid, visible_options,
};
use crate::select::{Gate, gate, record_section_from_raw, record_section_query_ok};

#[derive(Clone)]
struct Port(Arc<dyn ServicePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Index,
    Jobs,
    Job,
    Exceptions,
    Exception,
    Support,
    Collaboration,
    Evidence,
    Reports,
    PartsPrerequisites,
    Customers,
    Request,
    Order,
    Agreements,
    PartsSetup,
    InitialCounts,
    InitialCount,
    Inbox,
    Settings,
    RoleChoice,
    Launch,
}

impl Screen {
    fn all() -> [Screen; 20] {
        [
            Screen::Home,
            Screen::Index,
            Screen::Jobs,
            Screen::Job,
            Screen::Exceptions,
            Screen::Exception,
            Screen::Support,
            Screen::Collaboration,
            Screen::Evidence,
            Screen::Reports,
            Screen::PartsPrerequisites,
            Screen::Customers,
            Screen::Request,
            Screen::Order,
            Screen::Agreements,
            Screen::PartsSetup,
            Screen::InitialCounts,
            Screen::InitialCount,
            Screen::Inbox,
            Screen::Settings,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "svc-home",
            Screen::Index => "svc-index",
            Screen::Jobs => "svc-jobs",
            Screen::Job => "svc-job",
            Screen::Exceptions => "svc-exceptions",
            Screen::Exception => "svc-exception",
            Screen::Support => "svc-support",
            Screen::Collaboration => "svc-collaboration",
            Screen::Evidence => "svc-evidence",
            Screen::Reports => "svc-reports",
            Screen::PartsPrerequisites => "svc-parts-prerequisites",
            Screen::Customers => "svc-customers",
            Screen::Request => "svc-request",
            Screen::Order => "svc-order",
            Screen::Agreements => "svc-agreements",
            Screen::PartsSetup => "svc-parts-setup",
            Screen::InitialCounts => "svc-initial-counts",
            Screen::InitialCount => "svc-initial-count",
            Screen::Inbox => "svc-inbox",
            Screen::Settings => "svc-settings",
            Screen::RoleChoice => "svc-role-choice",
            Screen::Launch => "svc-launch",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Index => "Services",
            Screen::Jobs => "Jobs",
            Screen::Job => "Job",
            Screen::Exceptions => "Exceptions",
            Screen::Exception => "Exception",
            Screen::Support => "Support",
            Screen::Collaboration => "Collaboration",
            Screen::Evidence => "Field visit evidence",
            Screen::Reports => "Field reports",
            Screen::PartsPrerequisites => "Service parts prerequisites",
            Screen::Customers => "Customers",
            Screen::Request => "Service request",
            Screen::Order => "New order",
            Screen::Agreements => "Agreements",
            Screen::PartsSetup => "Parts setup",
            Screen::InitialCounts => "Initial stock counts",
            Screen::InitialCount => "Initial stock count",
            Screen::Inbox => "Inbox",
            Screen::Settings => "Settings",
            Screen::RoleChoice => "Work role",
            Screen::Launch => "Launch",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.len() <= 256
        && text != "."
        && text != ".."
        && !text.contains('/')
        && !text.contains('\\')
        && !text
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_id(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex_value)?;
            let low = bytes.get(index + 2).copied().and_then(hex_value)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn link_id(raw: &str) -> Option<String> {
    let decoded = decode_id(raw)?;
    (decoded.trim() == decoded && id_ok(&decoded)).then_some(decoded)
}

fn section_ok(section: &str) -> bool {
    job_record_section_supported(section)
}

fn section_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn job_section_for(path_section: Option<&str>, raw: &str) -> Option<&'static str> {
    if !section_query_ok(raw) {
        return None;
    }
    let query = record_section_from_raw(raw, &["overview"]).ok()?;
    if let (Some(path), Some(query)) = (path_section, query.as_deref()) {
        if path != query {
            return None;
        }
    }
    job_record_section_or_default(path_section.or(query.as_deref()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Job(String, &'static str),
    Exception(String),
    Support(String),
    InitialCount(String),
    RoleChoice(RoleEntry),
    Launch(RoleEntry),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    List(Screen),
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
    if role.next.split('/').nth(2) != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Launch(role))
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let head = raw.split('#').next().unwrap_or_default();
    let query = head.split_once('?').map(|(_, query)| query);
    if path == "/launch" || path.starts_with("/launch/") {
        if path != "/launch" {
            return Entry::Unavailable;
        }
        return launch_entry_for(slug, query);
    }
    if path == "/choose-work-role" || path.starts_with("/choose-work-role/") {
        if path != "/choose-work-role" {
            return Entry::Unavailable;
        }
        return role_entry_for(slug, query);
    }
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 4 && parts[3] == "launch" {
            if parts[2] != slug || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return launch_entry_for(slug, query);
        }
        if parts.len() >= 4 && parts[3] == "choose-work-role" {
            if parts[2] != slug || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry_for(slug, query);
        }
    }
    if path
        .split('/')
        .any(|segment| segment == "choose-work-role" || segment == "launch")
    {
        return Entry::Unavailable;
    }
    if let Some(rest) = path.strip_prefix("/field-service/") {
        let mut parts = rest.split('/');
        let raw_id = parts.next().unwrap_or_default();
        let section = parts.next();
        if raw_id == "settings" {
            return match (section, parts.next(), parts.next()) {
                (None, None, None) if section_query_ok(&raw) => Entry::List(Screen::Settings),
                (Some("parts"), None, None) if section_query_ok(&raw) => {
                    Entry::List(Screen::PartsSetup)
                }
                (Some("initial-stock"), None, None) if section_query_ok(&raw) => {
                    Entry::List(Screen::InitialCounts)
                }
                (Some("initial-stock"), Some(id), None) if section_query_ok(&raw) => {
                    match link_id(id) {
                        Some(id) => Entry::Link(Link::InitialCount(id)),
                        None => Entry::Unavailable,
                    }
                }
                _ => Entry::Unavailable,
            };
        }
        if raw_id == "collaboration" {
            return match (section, parts.next()) {
                (None, None) if section_query_ok(&raw) => Entry::List(Screen::Collaboration),
                _ => Entry::Unavailable,
            };
        }
        if raw_id == "operations" {
            return match (section, parts.next()) {
                (None, None) if section_query_ok(&raw) => Entry::List(Screen::Exceptions),
                (Some(id), None) if section_query_ok(&raw) => match link_id(id) {
                    Some(id) => Entry::Link(Link::Exception(id)),
                    None => Entry::Unavailable,
                },
                _ => Entry::Unavailable,
            };
        }
        if raw_id == "support" {
            return match (section, parts.next()) {
                (Some(id), None) if section_query_ok(&raw) => match link_id(id) {
                    Some(id) => Entry::Link(Link::Support(id)),
                    None => Entry::Unavailable,
                },
                _ => Entry::Unavailable,
            };
        }
        if parts.next().is_some()
            || section.is_some_and(|section| !section_ok(section))
            || !section_query_ok(&raw)
        {
            return Entry::Unavailable;
        }
        return match (link_id(raw_id), job_section_for(section, &raw)) {
            (Some(id), Some(section)) => Entry::Link(Link::Job(id, section)),
            _ => Entry::Unavailable,
        };
    }
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        let scope_at = if parts.get(3) == Some(&"branches")
            && parts.get(5) == Some(&"departments")
        {
            Some(7)
        } else if matches!(parts.get(3), Some(&"branches" | &"departments")) {
            Some(5)
        } else {
            None
        };
        if let Some(at) = scope_at
            && matches!(parts.get(at), Some(&"services" | &"@record"))
        {
            if parts.get(2).copied() != Some(slug) {
                return Entry::Unavailable;
            }
            let branch = parts.get(4).and_then(|seg| link_id(seg));
            let department = if at == 7 {
                parts.get(6).and_then(|seg| link_id(seg))
            } else {
                Some(String::new())
            };
            if branch.as_deref() == Some("@record")
                || department.as_deref() == Some("@record")
                || branch.is_none()
                || (at == 7 && department.is_none())
            {
                return Entry::Unavailable;
            }
            let suffix = raw
                .split('#')
                .next()
                .unwrap_or_default()
                .split_once('?')
                .map(|(_, query)| format!("?{query}"))
                .unwrap_or_default();
            return entry_for(
                slug,
                Some(format!(
                    "/holdings/{slug}/{}{suffix}",
                    parts[at..].join("/")
                )),
            );
        }
        if parts.len() == 7
            && parts[1] == "holdings"
            && parts[3] == "@record"
            && parts[4] == "services"
            && parts[5] == "field-service"
            && parts[6] == "settings"
        {
            return if parts[2] == slug && section_query_ok(&raw) {
                Entry::List(Screen::Settings)
            } else {
                Entry::Unavailable
            };
        }
        if parts.len() == 8
            && parts[1] == "holdings"
            && parts[3] == "@record"
            && parts[4] == "services"
            && parts[5] == "field-service"
            && parts[6] == "settings"
            && parts[7] == "parts"
        {
            return if parts[2] == slug && section_query_ok(&raw) {
                Entry::List(Screen::PartsSetup)
            } else {
                Entry::Unavailable
            };
        }
        if parts.len() == 8
            && parts[1] == "holdings"
            && parts[3] == "@record"
            && parts[4] == "services"
            && parts[5] == "field-service"
            && parts[6] == "settings"
            && parts[7] == "initial-stock"
        {
            return if parts[2] == slug && section_query_ok(&raw) {
                Entry::List(Screen::InitialCounts)
            } else {
                Entry::Unavailable
            };
        }
        if parts.len() == 9
            && parts[1] == "holdings"
            && parts[3] == "@record"
            && parts[4] == "services"
            && parts[5] == "field-service"
            && parts[6] == "settings"
            && parts[7] == "initial-stock"
        {
            return if parts[2] == slug && section_query_ok(&raw) {
                match link_id(parts[8]) {
                    Some(id) => Entry::Link(Link::InitialCount(id)),
                    None => Entry::Unavailable,
                }
            } else {
                Entry::Unavailable
            };
        }
        if parts.len() == 8
            && parts[1] == "holdings"
            && parts[3] == "@record"
            && parts[4] == "services"
            && parts[5] == "field-service"
            && parts[6] == "support"
        {
            return if parts[2] == slug && section_query_ok(&raw) {
                match link_id(parts[7]) {
                    Some(id) => Entry::Link(Link::Support(id)),
                    None => Entry::Unavailable,
                }
            } else {
                Entry::Unavailable
            };
        }
        if parts.len() > 7
            && parts[3] == "@record"
            && parts[4] == "services"
            && parts[5] == "field-service"
            && parts[6] == "settings"
        {
            return Entry::Unavailable;
        }
        if parts.len() >= 7
            && parts[3] == "@record"
            && parts[4] == "services"
            && parts[5] == "field-service"
        {
            if parts[2] != slug || parts.len() > 8 {
                return Entry::Unavailable;
            }
            if matches!(parts[6], "collaboration" | "operations" | "support") {
                return Entry::Unavailable;
            }
            let section = if parts.len() == 8 {
                Some(parts[7])
            } else {
                None
            };
            if section.is_some_and(|section| !section_ok(section)) || !section_query_ok(&raw) {
                return Entry::Unavailable;
            }
            return match (link_id(parts[6]), job_section_for(section, &raw)) {
                (Some(id), Some(section)) => Entry::Link(Link::Job(id, section)),
                _ => Entry::Unavailable,
            };
        }
        if parts.len() < 4 || parts[1] != "holdings" || parts[3] != "services" {
            return Entry::Nav;
        }
        if parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts.len() == 4 {
            return if section_query_ok(&raw) {
                Entry::List(Screen::Index)
            } else {
                Entry::Unavailable
            };
        }
        if parts[4] != "field-service" {
            return Entry::Unavailable;
        }
        if parts.len() == 5 {
            return if section_query_ok(&raw) {
                Entry::List(Screen::Jobs)
            } else {
                Entry::Unavailable
            };
        }
        if parts[5] == "settings" {
            if parts.len() == 7 && parts[6] == "parts" {
                return if section_query_ok(&raw) {
                    Entry::List(Screen::PartsSetup)
                } else {
                    Entry::Unavailable
                };
            }
            if parts.len() == 7 && parts[6] == "initial-stock" {
                return if section_query_ok(&raw) {
                    Entry::List(Screen::InitialCounts)
                } else {
                    Entry::Unavailable
                };
            }
            if parts.len() == 8 && parts[6] == "initial-stock" {
                return if section_query_ok(&raw) {
                    match link_id(parts[7]) {
                        Some(id) => Entry::Link(Link::InitialCount(id)),
                        None => Entry::Unavailable,
                    }
                } else {
                    Entry::Unavailable
                };
            }
            return if parts.len() == 6 && section_query_ok(&raw) {
                Entry::List(Screen::Settings)
            } else {
                Entry::Unavailable
            };
        }
        if parts[5] == "collaboration" {
            return if parts.len() == 6 && section_query_ok(&raw) {
                Entry::List(Screen::Collaboration)
            } else {
                Entry::Unavailable
            };
        }
        if parts[5] == "operations" {
            if parts.len() == 6 && section_query_ok(&raw) {
                return Entry::List(Screen::Exceptions);
            }
            return if parts.len() == 7 && section_query_ok(&raw) {
                match link_id(parts[6]) {
                    Some(id) => Entry::Link(Link::Exception(id)),
                    None => Entry::Unavailable,
                }
            } else {
                Entry::Unavailable
            };
        }
        if parts[5] == "support" {
            return if parts.len() == 7 && section_query_ok(&raw) {
                match link_id(parts[6]) {
                    Some(id) => Entry::Link(Link::Support(id)),
                    None => Entry::Unavailable,
                }
            } else {
                Entry::Unavailable
            };
        }
        if parts.len() > 7 {
            return Entry::Unavailable;
        }
        let section = if parts.len() == 7 {
            Some(parts[6])
        } else {
            None
        };
        if section.is_some_and(|section| !section_ok(section)) || !section_query_ok(&raw) {
            return Entry::Unavailable;
        }
        return match (link_id(parts[5]), job_section_for(section, &raw)) {
            (Some(id), Some(section)) => Entry::Link(Link::Job(id, section)),
            _ => Entry::Unavailable,
        };
    }
    if let Some(rest) = path.strip_prefix("/services/field-service/") {
        let suffix = raw
            .split('#')
            .next()
            .unwrap_or_default()
            .split_once('?')
            .map(|(_, query)| format!("?{query}"))
            .unwrap_or_default();
        return entry_for(slug, Some(format!("/field-service/{rest}{suffix}")));
    }
    if !path.starts_with("/service/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "service" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4
        && parts[0].is_empty()
        && parts[1] == "service"
        && parts[2] == slug
        && parts[3] == "field-service"
    {
        return if section_query_ok(&raw) {
            Entry::List(Screen::Jobs)
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() == 6
        && parts[0].is_empty()
        && parts[1] == "service"
        && parts[2] == slug
        && parts[3] == "field-service"
        && parts[4] == "settings"
        && parts[5] == "parts"
    {
        return if section_query_ok(&raw) {
            Entry::List(Screen::PartsSetup)
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() == 6
        && parts[0].is_empty()
        && parts[1] == "service"
        && parts[2] == slug
        && parts[3] == "field-service"
        && parts[4] == "settings"
        && parts[5] == "initial-stock"
    {
        return if section_query_ok(&raw) {
            Entry::List(Screen::InitialCounts)
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() == 7
        && parts[0].is_empty()
        && parts[1] == "service"
        && parts[2] == slug
        && parts[3] == "field-service"
        && parts[4] == "settings"
        && parts[5] == "initial-stock"
    {
        return if section_query_ok(&raw) {
            match link_id(parts[6]) {
                Some(id) => Entry::Link(Link::InitialCount(id)),
                None => Entry::Unavailable,
            }
        } else {
            Entry::Unavailable
        };
    }
    if (parts.len() == 5 || parts.len() == 6)
        && parts[0].is_empty()
        && parts[1] == "service"
        && parts[2] == slug
        && parts[3] == "field-service"
        && parts[4] == "settings"
    {
        return if parts.len() == 5 && section_query_ok(&raw) {
            Entry::List(Screen::Settings)
        } else {
            Entry::Unavailable
        };
    }
    if (parts.len() != 5 && parts.len() != 6)
        || parts[0] != ""
        || parts[1] != "service"
        || parts[2] != slug
    {
        return Entry::Unavailable;
    }
    if parts[3] == "field-service" && parts[4] == "collaboration" {
        return if parts.len() == 5 && section_query_ok(&raw) {
            Entry::List(Screen::Collaboration)
        } else {
            Entry::Unavailable
        };
    }
    if parts[3] == "field-service" && parts[4] == "operations" {
        if parts.len() == 5 && section_query_ok(&raw) {
            return Entry::List(Screen::Exceptions);
        }
        return if parts.len() == 6 && section_query_ok(&raw) {
            match link_id(parts[5]) {
                Some(id) => Entry::Link(Link::Exception(id)),
                None => Entry::Unavailable,
            }
        } else {
            Entry::Unavailable
        };
    }
    if parts[3] == "field-service" && parts[4] == "support" {
        return if parts.len() == 6 && section_query_ok(&raw) {
            match link_id(parts[5]) {
                Some(id) => Entry::Link(Link::Support(id)),
                None => Entry::Unavailable,
            }
        } else {
            Entry::Unavailable
        };
    }
    let Some(id) = link_id(parts[4]) else {
        return Entry::Unavailable;
    };
    let job_kind = matches!(parts[3], "job" | "field-service");
    if parts.len() == 6 && (!job_kind || !section_ok(parts[5])) {
        return Entry::Unavailable;
    }
    if !section_query_ok(&raw) {
        return Entry::Unavailable;
    }
    let job_section = if job_kind {
        let path_section = if parts.len() == 6 {
            Some(parts[5])
        } else {
            None
        };
        job_section_for(path_section, &raw)
    } else {
        None
    };
    if job_kind && job_section.is_none() {
        return Entry::Unavailable;
    }
    match parts[3] {
        "job" | "field-service" => match job_section {
            Some(section) => Entry::Link(Link::Job(id, section)),
            None => Entry::Unavailable,
        },
        "exception" => Entry::Link(Link::Exception(id)),
        "support" => Entry::Link(Link::Support(id)),
        "initial-count" => Entry::Link(Link::InitialCount(id)),
        _ => Entry::Unavailable,
    }
}

fn screen_for(entry: &Entry) -> Screen {
    match entry {
        Entry::Link(Link::Job(..)) => Screen::Job,
        Entry::Link(Link::Exception(_)) => Screen::Exception,
        Entry::Link(Link::Support(_)) => Screen::Support,
        Entry::Link(Link::InitialCount(_)) => Screen::InitialCount,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Link(Link::Launch(_)) => Screen::Launch,
        Entry::List(list) => *list,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    }
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::List(list) => Some((*list, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Job(..) => Screen::Job,
                Link::Exception(_) => Screen::Exception,
                Link::Support(_) => Screen::Support,
                Link::InitialCount(_) => Screen::InitialCount,
                Link::RoleChoice(_) => Screen::RoleChoice,
                Link::Launch(_) => Screen::Launch,
            },
            Some(link.clone()),
        )),
    }
}

fn next_attempt(attempt: u64) -> u64 {
    attempt.wrapping_add(1)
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

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        location_path()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_SERVICE_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn return_to() -> Option<String> {
    location_path()
}

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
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

fn detail_stamp(context: &erpx_client::Context, user: Option<&str>) -> String {
    format!(
        "{}-{}-{}-{}-{}-{}-{}",
        context.company(),
        context.assignment(),
        context.revision(),
        context.assignment_version(),
        context.branch().unwrap_or_default(),
        context.department().unwrap_or_default(),
        user.unwrap_or_default()
    )
}

fn port_key(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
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
    fn push_digest(out: &mut String, value: &str) {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in value.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        out.push_str(&format!("{hash:016x};"));
    }
    let mut out = format!("{}\u{1f}", detail_stamp(context, user));
    push(&mut out, base);
    push(&mut out, slug);
    out.push_str(&headers.len().to_string());
    out.push(':');
    let mut stamped: Vec<String> = headers
        .iter()
        .map(|(name, value)| {
            let mut line = String::new();
            push(&mut line, name);
            push_digest(&mut line, value);
            line
        })
        .collect();
    stamped.sort();
    for line in &stamped {
        push(&mut out, line);
    }
    out.push(';');
    push(&mut out, context.company());
    push(&mut out, context.assignment());
    push(&mut out, &context.revision().to_string());
    push(&mut out, &context.assignment_version().to_string());
    push_opt(&mut out, context.branch());
    push_opt(&mut out, context.department());
    push_opt(&mut out, context.module());
    push_opt(&mut out, context.destination());
    match context.proof() {
        Some(proof) => push_digest(&mut out, proof),
        None => out.push_str("-;"),
    }
    out
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_SERVICE_JOB_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/service/{slug}/job/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SERVICE_EXCEPTION_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/service/{slug}/exception/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SERVICE_INITIAL_COUNT_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/service/{slug}/initial-count/{id}"));
    }
    crate::select::setting("ERPX_SERVICE_SUPPORT_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/service/{slug}/support/{id}"))
}

fn services_index_links(slug: &str) -> [(&'static str, String); 6] {
    let base = format!("/holdings/{slug}/services/field-service");
    [
        (Screen::Jobs.label(), base.clone()),
        (
            Screen::Collaboration.label(),
            format!("{base}/collaboration"),
        ),
        (Screen::Exceptions.label(), format!("{base}/operations")),
        (Screen::Settings.label(), format!("{base}/settings")),
        (Screen::PartsSetup.label(), format!("{base}/settings/parts")),
        (
            Screen::InitialCounts.label(),
            format!("{base}/settings/initial-stock"),
        ),
    ]
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    ServiceHome(port.0, slug)
}

#[component]
fn ServicesIndexView(slug: String) -> Element {
    rsx! {
        div { class: "svc-root",
            section { class: "svc-card", aria_label: "Services",
                h2 { class: "svc-h2", "Services" }
                p { class: "svc-muted", "Choose a page in your current work scope." }
                div { class: "svc-form",
                    for (label, href) in services_index_links(&slug) {
                        a { key: "{href}", class: "svc-btn svc-btn-ghost", href: "{href}", "{label}" }
                    }
                }
            }
        }
    }
}

#[component]
fn JobsView(port: Port, slug: String) -> Element {
    JobList(port.0, slug)
}

#[component]
fn JobView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    let Some(section) = job_record_section_or_default(Some(section)) else {
        return rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Job record",
                    p { class: "svc-muted", "Job not found" }
                }
            }
        };
    };
    JobRecordSection(port.0, slug, id, section.to_owned())
}

#[component]
fn ExceptionsView(port: Port, slug: String) -> Element {
    ExceptionList(port.0, slug)
}

#[component]
fn ExceptionView(port: Port, slug: String, id: String) -> Element {
    ExceptionRecord(port.0, slug, id)
}

#[component]
fn SupportView(port: Port, slug: String, id: String) -> Element {
    SupportRecord(port.0, slug, id)
}

#[component]
fn CollaborationView(port: Port, slug: String) -> Element {
    CollaborationList(port.0, slug)
}

#[component]
fn EvidenceView(port: Port, slug: String) -> Element {
    ExecutiveEvidenceScreen(port.0, slug)
}

#[component]
fn ReportsView(port: Port, slug: String) -> Element {
    ExecutiveScreen(port.0, slug)
}

#[component]
fn PartsPrerequisitesView(port: Port, slug: String) -> Element {
    PartsPrerequisitesScreen(port.0, slug)
}

#[component]
fn CustomersView(port: Port, slug: String) -> Element {
    CustomerPreparationScreen(port.0, slug)
}

#[component]
fn RequestView(port: Port, slug: String) -> Element {
    RequestScreen(port.0, slug)
}

#[component]
fn OrderView(port: Port, slug: String) -> Element {
    OrderCreateScreen(port.0, slug)
}

#[component]
fn AgreementsView(port: Port, slug: String) -> Element {
    AgreementScreen(port.0, slug)
}

#[component]
fn PartsSetupView(port: Port, slug: String) -> Element {
    PartsSetupScreen(port.0, slug)
}

#[component]
fn InitialCountsView(port: Port, slug: String) -> Element {
    InitialCountScreen(port.0, slug)
}

#[component]
fn InitialCountView(port: Port, slug: String, id: String) -> Element {
    InitialCountRecordScreen(port.0, slug, id)
}

#[component]
fn InboxView(port: Port, slug: String) -> Element {
    InboxList(port.0, slug)
}

#[component]
fn SettingsView(port: Port, slug: String) -> Element {
    ServiceSettingsScreen(port.0, slug)
}

fn launch_key(port_key: &str, role: &RoleEntry) -> String {
    format!(
        "{}-{port_key}\u{1f}{}\u{1f}{}\u{1f}{}",
        Screen::Launch.key(),
        role.company,
        role.next,
        role.changed
    )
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
        div { class: "svc-root",
            section { class: "svc-card", aria_label: "Choose a work role",
                h2 { class: "svc-h2", "Choose a work role" }
                p { class: "svc-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "svc-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "svc-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "svc-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "svc-muted", role: "alert", "{error}" }
                        button {
                            class: "svc-btn svc-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "svc-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}", class: "svc-form",
                                strong { "{option.label}" }
                                button {
                                    class: "svc-btn svc-btn-ghost",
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
                        a { class: "svc-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "svc-btn",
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
fn LaunchView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let mut epoch = use_signal(|| 0u64);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let ready = matches!(&got, Some(Ok(list)) if selected_still_valid(list, &company));
    let revoked = matches!(&got, Some(Ok(list)) if roles_revoked(list, &company));
    let company_effect = company.clone();
    let next_effect = next.clone();
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            if selected_still_valid(list, &company_effect) {
                go(&next_effect);
            }
        }
    });
    rsx! {
        div { class: "svc-root",
            section { class: "svc-card", aria_label: "Open Service workspace",
                h2 { class: "svc-h2", "Open workspace" }
                match got {
                    None => rsx! { p { class: "svc-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "svc-muted", role: "alert", "{error}" }
                        button {
                            class: "svc-btn svc-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next_epoch = epoch.read().wrapping_add(1);
                                epoch.set(next_epoch);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if ready => rsx! {
                        p { class: "svc-muted", "Opening your workspace…" }
                        a { class: "svc-btn", href: "{next}", "Open workspace" }
                    },
                    Some(Ok(_)) => rsx! {
                        RoleChoiceView { port: port.clone(), company: company.clone(), next: next.clone(), changed: changed || revoked }
                    },
                }
            }
        }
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
            div { class: "svc-root",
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
                div { class: "svc-root",
                    section { class: "svc-card", aria_label: "Service sign in required",
                        h2 { class: "svc-h2", "Sign in required" }
                        p { class: "svc-muted", "Sign in and choose a company workspace to open Service." }
                        a { class: "svc-btn", href: "{href}", "Sign in to Account" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ServiceStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("SERVICE");
    let fallback = crate::select::context("SERVICE");
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required();
    }
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let Gate::Open(context) = gate(held_context) else {
        return sign_in_required();
    };
    let role_company = context.company().to_owned();
    let stamp = detail_stamp(&context, held_user.as_deref());
    let key = port_key(&stand.base, &stand.slug, &stand.headers, &context, held_user.as_deref());
    let mut port_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn ServicePort>>)
    });
    let current = port_memo.read().clone();
    if current.0 != key || current.1.is_none() {
        let mut http = HttpServicePort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context);
        if let Some(user_id) = held_user.clone() {
            http = http.with_context_user(user_id);
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(upload) = erpx_ui::live_transport().visit_upload_transport(&stand.base, &stand.slug) {
                http = http.with_document_transport(upload);
            }
        }
        let built: Arc<dyn ServicePort> = Arc::new(http);
        port_memo.set((key.clone(), Some(built)));
    }
    let port = port_memo.read().clone().1.expect("memoized service port");
    let mut role_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn RolePort>>)
    });
    let role_current = role_memo.read().clone();
    if role_current.0 != key || role_current.1.is_none() {
        let built: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            role_company.clone(),
            erpx_ui::live_transport(),
        ));
        role_memo.set((key.clone(), Some(built)));
    }
    let role_port: Arc<dyn RolePort> =
        role_memo.read().clone().1.expect("memoized role port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = screen_for(&entry);
    let linked_job = match &entry {
        Entry::Link(Link::Job(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_job_section = match &entry {
        Entry::Link(Link::Job(_, section)) => *section,
        _ => job_record_section_or_default(None).expect("overview job section default"),
    };
    let linked_exc = match &entry {
        Entry::Link(Link::Exception(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_sup = match &entry {
        Entry::Link(Link::Support(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_init = match &entry {
        Entry::Link(Link::InitialCount(id)) => Some(id.clone()),
        _ => None,
    };
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let launch_now = match &entry {
        Entry::Link(Link::Launch(role)) => Some(role.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut job_text = use_signal(|| linked_job.clone().unwrap_or_default());
    let mut job_id = use_signal(|| linked_job.clone());
    let mut job_section = use_signal(|| linked_job_section);
    let mut exc_text = use_signal(|| linked_exc.clone().unwrap_or_default());
    let mut exc_id = use_signal(|| linked_exc.clone());
    let mut sup_text = use_signal(|| linked_sup.clone().unwrap_or_default());
    let mut sup_id = use_signal(|| linked_sup.clone());
    let mut init_text = use_signal(|| linked_init.clone().unwrap_or_default());
    let mut init_id = use_signal(|| linked_init.clone());
    let mut job_attempt = use_signal(|| 0u64);
    let mut exc_attempt = use_signal(|| 0u64);
    let mut sup_attempt = use_signal(|| 0u64);
    let mut init_attempt = use_signal(|| 0u64);
    let mut seen_entry = use_signal(|| entry.clone());
    let _seen_route = route_tick;
    let prev_entry = seen_entry.read().clone();
    if prev_entry != entry {
        seen_entry.set(entry.clone());
        if let Some((target, link)) = follow(&prev_entry, &entry) {
            screen.set(target);
            match link {
                Some(Link::Job(id, section)) => {
                    job_text.set(id.clone());
                    job_id.set(Some(id));
                    job_section.set(section);
                    let cur = *job_attempt.read();
                    job_attempt.set(next_attempt(cur));
                }
                Some(Link::Exception(id)) => {
                    exc_text.set(id.clone());
                    exc_id.set(Some(id));
                    let cur = *exc_attempt.read();
                    exc_attempt.set(next_attempt(cur));
                }
                Some(Link::Support(id)) => {
                    sup_text.set(id.clone());
                    sup_id.set(Some(id));
                    let cur = *sup_attempt.read();
                    sup_attempt.set(next_attempt(cur));
                }
                Some(Link::InitialCount(id)) => {
                    init_text.set(id.clone());
                    init_id.set(Some(id));
                    let cur = *init_attempt.read();
                    init_attempt.set(next_attempt(cur));
                }
                Some(Link::RoleChoice(_)) => {}
                Some(Link::Launch(_)) => {}
                None => {}
            }
        }
    }
    let active = *screen.read();
    let job_value = job_text.read().clone();
    let open_job = job_id.read().clone();
    let open_job_section = *job_section.read();
    let exc_value = exc_text.read().clone();
    let open_exc = exc_id.read().clone();
    let sup_value = sup_text.read().clone();
    let open_sup = sup_id.read().clone();
    let init_value = init_text.read().clone();
    let open_init = init_id.read().clone();
    let job_try = *job_attempt.read();
    let exc_try = *exc_attempt.read();
    let sup_try = *sup_attempt.read();
    let init_try = *init_attempt.read();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Service record link unavailable",
                    h2 { class: "svc-h2", "Record link unavailable" }
                    p { class: "svc-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{Screen::Home.key()}-{stamp}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Index => rsx! {
            div { key: "{Screen::Index.key()}-{stamp}",
                ServicesIndexView { slug: slug.clone() }
            }
        },
        Screen::Jobs => rsx! {
            div { key: "{Screen::Jobs.key()}-{stamp}",
                JobsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Job => rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Job lookup",
                    h2 { class: "svc-h2", "Job" }
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            input {
                                class: "svc-input",
                                type: "text",
                                value: "{job_value}",
                                placeholder: "Job number",
                                aria_label: "Job number",
                                oninput: move |evt| job_text.set(evt.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Enter) {
                                        if let Some(query) = clean_id(&job_text.read()) {
                                            job_id.set(Some(query));
                                            job_section.set(
                                                job_record_section_or_default(None)
                                                    .expect("overview job section default"),
                                            );
                                            let cur = *job_attempt.read();
                                            job_attempt.set(next_attempt(cur));
                                        }
                                    }
                                },
                            }
                        }
                        button {
                            class: "svc-btn",
                            type: "button",
                            disabled: !id_ok(&job_value),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&job_text.read()) {
                                    job_id.set(Some(query));
                                    job_section.set(
                                        job_record_section_or_default(None)
                                            .expect("overview job section default"),
                                    );
                                    let cur = *job_attempt.read();
                                    job_attempt.set(next_attempt(cur));
                                }
                            },
                            "Open job"
                        }
                    }
                }
            }
            if let Some(id) = &open_job {
                div { key: "svc-job-{id}-{stamp}-{job_try}",
                    JobView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_job_section }
                }
            }
        },
        Screen::Exceptions => rsx! {
            div { key: "{Screen::Exceptions.key()}-{stamp}",
                ExceptionsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Exception => rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Exception lookup",
                    h2 { class: "svc-h2", "Exception" }
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            input {
                                class: "svc-input",
                                type: "text",
                                value: "{exc_value}",
                                placeholder: "Exception number",
                                aria_label: "Exception number",
                                oninput: move |evt| exc_text.set(evt.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Enter) {
                                        if let Some(query) = clean_id(&exc_text.read()) {
                                            exc_id.set(Some(query));
                                            let cur = *exc_attempt.read();
                                            exc_attempt.set(next_attempt(cur));
                                        }
                                    }
                                },
                            }
                        }
                        button {
                            class: "svc-btn",
                            type: "button",
                            disabled: !id_ok(&exc_value),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&exc_text.read()) {
                                    exc_id.set(Some(query));
                                    let cur = *exc_attempt.read();
                                    exc_attempt.set(next_attempt(cur));
                                }
                            },
                            "Open exception"
                        }
                    }
                }
            }
            if let Some(id) = &open_exc {
                div { key: "svc-exception-{id}-{stamp}-{exc_try}",
                    ExceptionView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Support => rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Support case lookup",
                    h2 { class: "svc-h2", "Support" }
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            input {
                                class: "svc-input",
                                type: "text",
                                value: "{sup_value}",
                                placeholder: "Support case number",
                                aria_label: "Support case number",
                                oninput: move |evt| sup_text.set(evt.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Enter) {
                                        if let Some(query) = clean_id(&sup_text.read()) {
                                            sup_id.set(Some(query));
                                            let cur = *sup_attempt.read();
                                            sup_attempt.set(next_attempt(cur));
                                        }
                                    }
                                },
                            }
                        }
                        button {
                            class: "svc-btn",
                            type: "button",
                            disabled: !id_ok(&sup_value),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&sup_text.read()) {
                                    sup_id.set(Some(query));
                                    let cur = *sup_attempt.read();
                                    sup_attempt.set(next_attempt(cur));
                                }
                            },
                            "Open support case"
                        }
                    }
                }
            }
            if let Some(id) = &open_sup {
                div { key: "svc-support-{id}-{stamp}-{sup_try}",
                    SupportView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Collaboration => rsx! {
            div { key: "{Screen::Collaboration.key()}-{stamp}",
                CollaborationView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Evidence => rsx! {
            div { key: "{Screen::Evidence.key()}-{stamp}",
                EvidenceView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reports => rsx! {
            div { key: "{Screen::Reports.key()}-{stamp}",
                ReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PartsPrerequisites => rsx! {
            div { key: "{Screen::PartsPrerequisites.key()}-{stamp}",
                PartsPrerequisitesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Customers => rsx! {
            div { key: "{Screen::Customers.key()}-{stamp}",
                CustomersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Request => rsx! {
            div { key: "{Screen::Request.key()}-{stamp}",
                RequestView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Order => rsx! {
            div { key: "{Screen::Order.key()}-{stamp}",
                OrderView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Agreements => rsx! {
            div { key: "{Screen::Agreements.key()}-{stamp}",
                AgreementsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PartsSetup => rsx! {
            div { key: "{Screen::PartsSetup.key()}-{stamp}",
                PartsSetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::InitialCounts => rsx! {
            div { key: "{Screen::InitialCounts.key()}-{stamp}",
                InitialCountsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::InitialCount => rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Initial stock count lookup",
                    h2 { class: "svc-h2", "Initial stock count" }
                    div { class: "svc-form",
                        div { class: "svc-filter",
                            input {
                                class: "svc-input",
                                type: "text",
                                value: "{init_value}",
                                placeholder: "Initial count number",
                                aria_label: "Initial count number",
                                oninput: move |evt| init_text.set(evt.value()),
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Enter) {
                                        if let Some(query) = clean_id(&init_text.read()) {
                                            init_id.set(Some(query));
                                            let cur = *init_attempt.read();
                                            init_attempt.set(next_attempt(cur));
                                        }
                                    }
                                },
                            }
                        }
                        button {
                            class: "svc-btn",
                            type: "button",
                            disabled: !id_ok(&init_value),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&init_text.read()) {
                                    init_id.set(Some(query));
                                    let cur = *init_attempt.read();
                                    init_attempt.set(next_attempt(cur));
                                }
                            },
                            "Open initial count"
                        }
                    }
                }
            }
            if let Some(id) = &open_init {
                div { key: "svc-initial-count-{id}-{stamp}-{init_try}",
                    InitialCountView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Inbox => rsx! {
            div { key: "{Screen::Inbox.key()}-{stamp}",
                InboxView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settings => rsx! {
            div { key: "{Screen::Settings.key()}-{stamp}",
                SettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == role_company => rsx! {
                    div { key: "{Screen::RoleChoice.key()}-{key}-{role.company}-{role.next}-{role.changed}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        section { class: "svc-card", aria_label: "Service work role link unavailable",
                            h2 { class: "svc-h2", "Work role link unavailable" }
                            p { class: "svc-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
        Screen::Launch => rsx! {
            match &launch_now {
                Some(launch) if launch.company == role_company => rsx! {
                    div { key: "{launch_key(&key, launch)}",
                        LaunchView { port: RoleWrap(role_port.clone()), company: launch.company.clone(), next: launch.next.clone(), changed: launch.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::Launch.key()}",
                        section { class: "svc-card", aria_label: "Service work role link unavailable",
                            h2 { class: "svc-h2", "Work role link unavailable" }
                            p { class: "svc-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
    };
    rsx! {
        nav { class: "svc-actions", aria_label: "Service screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "svc-btn" } else { "svc-btn svc-btn-ghost" },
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
        Entry, Gate, Link, RoleEntry, Screen, account_login_href, clean_id, detail_stamp,
        entry_for, follow, gate, id_ok, job_section_for, launch_key, login_expired, login_next,
        login_path, next_attempt, port_key, role_row_key, screen_for, section_ok,
        services_index_links,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 20);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("job-1"));
        assert!(id_ok("  job-1  "));
        assert!(id_ok("job:2026.01_1"));
        assert!(id_ok(&"x".repeat(256)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("job\n1"));
        assert!(!id_ok("job 1"));
        assert!(!id_ok("job/1"));
        assert!(!id_ok("job\\1"));
        assert!(!id_ok("."));
        assert!(!id_ok(".."));
        assert!(!id_ok(&"x".repeat(257)));
        assert_eq!(clean_id("  job-1  ").as_deref(), Some("job-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("job 1"), None);
        assert_eq!(clean_id("."), None);
        assert_eq!(clean_id(&"x".repeat(257)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/service/acme/job/job-1".to_owned())),
            Entry::Link(Link::Job("job-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/exception/exc-1".to_owned())),
            Entry::Link(Link::Exception("exc-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/support/ticket-1".to_owned())),
            Entry::Link(Link::Support("ticket-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/service/acme/initial-count/count-1".to_owned())
            ),
            Entry::Link(Link::InitialCount("count-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/service/acme/job/job-1?tab=visits".to_owned())
            ),
            Entry::Link(Link::Job("job-1".to_owned(), "overview"))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/service/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/service/other/job/job-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/job/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/job".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/service//acme/job/job-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/job/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/support/.".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/support/..".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/service/other/initial-count/count-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/initial-count/.".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/service/acme/job/{}", "x".repeat(257)))
            ),
            Entry::Unavailable
        );
        for route in [
            "/service/acme/exception/exc-1?recordSection=bogus",
            "/service/acme/exception/exc-1?section=history",
            "/service/acme/exception/exc-1?recordSection=overview&section=overview",
            "/service/acme/support/ticket-1?recordSection=bogus",
            "/service/acme/initial-count/count-1?recordSection=bogus",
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
                Some("/service/acme/exception/exc-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Exception("exc-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/service/acme/support/ticket-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Support("ticket-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/service/acme/initial-count/count-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::InitialCount("count-1".to_owned()))
        );
    }

    #[test]
    fn second_window_route_opens_its_record_screen_in_the_matching_workspace() {
        for (route, screen) in [
            ("/service/acme/job/job-1", Screen::Job),
            ("/service/acme/exception/exc-1", Screen::Exception),
            ("/service/acme/support/ticket-1", Screen::Support),
            (
                "/service/acme/initial-count/count-1",
                Screen::InitialCount,
            ),
        ] {
            assert_eq!(
                screen_for(&entry_for("acme", Some(route.to_owned()))),
                screen
            );
        }
        assert_eq!(screen_for(&entry_for("acme", None)), Screen::Home);
        let foreign = entry_for("acme", Some("/service/other/exception/exc-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(screen_for(&foreign), Screen::Home);
    }

    #[test]
    fn scoped_holding_links_open_the_same_field_service_entries() {
        for (route, entry) in [
            (
                "/holdings/acme/branches/main/services/field-service/job-1/overview",
                Entry::Link(Link::Job("job-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/departments/ops/services/field-service/job-1",
                Entry::Link(Link::Job("job-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/services/field-service/operations/op-1",
                Entry::Link(Link::Exception("op-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/services/field-service/support/ticket-1",
                Entry::Link(Link::Support("ticket-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/services/field-service/settings/initial-stock/count-1",
                Entry::Link(Link::InitialCount("count-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/services/field-service/settings/parts",
                Entry::List(Screen::PartsSetup),
            ),
            (
                "/holdings/acme/branches/main/services/field-service/settings/initial-stock",
                Entry::List(Screen::InitialCounts),
            ),
            (
                "/holdings/acme/branches/main/services/field-service/settings",
                Entry::List(Screen::Settings),
            ),
            (
                "/holdings/acme/branches/main/services/field-service/collaboration",
                Entry::List(Screen::Collaboration),
            ),
            (
                "/holdings/acme/branches/main/services/field-service/operations",
                Entry::List(Screen::Exceptions),
            ),
            (
                "/holdings/acme/branches/main/services/field-service",
                Entry::List(Screen::Jobs),
            ),
            (
                "/holdings/acme/branches/main/@record/services/field-service/job-1/overview",
                Entry::Link(Link::Job("job-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/departments/ops/@record/services/field-service/settings/initial-stock/count-1",
                Entry::Link(Link::InitialCount("count-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/services/field-service/support/ticket-1",
                Entry::Link(Link::Support("ticket-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/services/field-service/job-1?recordSection=overview",
                Entry::Link(Link::Job("job-1".to_owned(), "overview")),
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                entry,
                "{route}"
            );
        }
        for route in [
            "/holdings/other/branches/main/services/field-service/job-1",
            "/holdings/acme/branches/%2E%2E/services/field-service/job-1",
            "/holdings/acme/branches/a%2Fb/services/field-service/job-1",
            "/holdings/acme/branches/@record/services/field-service/job-1",
            "/holdings/acme/branches/%40record/services/field-service/job-1",
            "/holdings/acme/branches//services/field-service/job-1",
            "/holdings/acme/branches/main/departments/%zz/services/field-service/job-1",
            "/holdings/acme/branches/main/services/field-service/job-1?recordSection=bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/branches/main".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/branches/main/other".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/branches/other/services/field-service/job-1"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
    }

    #[test]
    fn same_window_navigation_follows_the_new_entry_and_keeps_manual_picks() {
        let first = entry_for("acme", Some("/service/acme/job/job-1".to_owned()));
        let second = entry_for("acme", Some("/service/acme/exception/exc-1".to_owned()));
        assert_eq!(
            follow(&first, &second),
            Some((Screen::Exception, Some(Link::Exception("exc-1".to_owned()))))
        );
        let next_job = entry_for("acme", Some("/service/acme/job/job-2".to_owned()));
        assert_eq!(
            follow(&first, &next_job),
            Some((Screen::Job, Some(Link::Job("job-2".to_owned(), "overview"))))
        );
        let next_support = entry_for("acme", Some("/service/acme/support/ticket-1".to_owned()));
        assert_eq!(
            follow(&first, &next_support),
            Some((Screen::Support, Some(Link::Support("ticket-1".to_owned()))))
        );
        let next_count =
            entry_for("acme", Some("/service/acme/initial-count/count-1".to_owned()));
        assert_eq!(
            follow(&first, &next_count),
            Some((
                Screen::InitialCount,
                Some(Link::InitialCount("count-1".to_owned()))
            ))
        );
        let root = entry_for("acme", Some("/service/acme".to_owned()));
        assert_eq!(follow(&second, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/service/other/job/job-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Job, Some(Link::Job("job-1".to_owned(), "overview"))))
        );
    }

    #[test]
    fn field_service_card_link_opens_its_job_record_and_fails_closed() {
        let bare = entry_for("acme", Some("/field-service/job-1".to_owned()));
        assert_eq!(bare, Entry::Link(Link::Job("job-1".to_owned(), "overview")));
        assert_eq!(screen_for(&bare), Screen::Job);
        assert_eq!(
            entry_for(
                "acme",
                Some("/service/acme/field-service/job-1".to_owned())
            ),
            bare
        );
        assert_eq!(
            entry_for("acme", Some("/field-service/job-1?tab=visits".to_owned())),
            bare
        );
        assert_eq!(follow(&Entry::Nav, &bare), Some((Screen::Job, Some(Link::Job("job-1".to_owned(), "overview")))));
        assert_eq!(
            follow(&bare, &entry_for("acme", Some("/service/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert_eq!(
            entry_for("acme", Some("/service/other/field-service/job-1".to_owned())),
            Entry::Unavailable
        );
        for malformed in [
            "/field-service/",
            "/field-service/job/1",
            "/field-service/has space",
            "/field-service/.",
            "/field-service/..",
        ] {
            assert_eq!(
                entry_for("acme", Some(malformed.to_owned())),
                Entry::Unavailable
            );
        }
        assert_eq!(
            entry_for("acme", Some(format!("/field-service/{}", "x".repeat(257)))),
            Entry::Unavailable
        );
    }
    #[test]
    fn bare_services_field_service_deep_link_opens_its_job_and_fails_closed() {
        let bare = entry_for("acme", Some("/field-service/job-1".to_owned()));
        let services = entry_for("acme", Some("/services/field-service/job-1".to_owned()));
        assert_eq!(services, Entry::Link(Link::Job("job-1".to_owned(), "overview")));
        assert_eq!(services, bare);
        assert_eq!(screen_for(&services), Screen::Job);
        assert_eq!(
            entry_for("acme", Some("/services/field-service/job-1/overview".to_owned())),
            bare
        );
        assert_eq!(
            entry_for("acme", Some("/services/field-service/job-1?tab=visits".to_owned())),
            bare
        );
        assert_eq!(
            entry_for("acme", Some("/services/field-service/settings".to_owned())),
            entry_for("acme", Some("/field-service/settings".to_owned()))
        );
        for malformed in [
            "/services/field-service/",
            "/services/field-service/job/1",
            "/services/field-service/has space",
            "/services/field-service/.",
            "/services/field-service/..",
            "/services/field-service/job-1/bogus",
            "/services/field-service/job-1/history",
            "/services/field-service/job-1?recordSection=bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(malformed.to_owned())),
                Entry::Unavailable,
                "{malformed}"
            );
        }
        assert_eq!(
            entry_for("acme", Some(format!("/services/field-service/{}", "x".repeat(257)))),
            Entry::Unavailable
        );
    }

    #[test]
    fn field_service_record_section_defaults_to_overview_and_rejects_invalid() {
        let job = Entry::Link(Link::Job("job-1".to_owned(), "overview"));
        assert!(section_ok("overview"));
        assert!(!section_ok(""));
        assert!(!section_ok("bogus"));
        assert!(!section_ok(".."));
        for route in [
            "/field-service/job-1",
            "/field-service/job-1/overview",
            "/service/acme/field-service/job-1",
            "/service/acme/field-service/job-1/overview",
            "/service/acme/job/job-1/overview",
            "/field-service/job-1/overview?tab=visits",
            "/service/acme/field-service/job-1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), job, "{route}");
        }
        assert_eq!(
            screen_for(&entry_for(
                "acme",
                Some("/field-service/job-1/overview".to_owned())
            )),
            Screen::Job
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/service/acme/field-service/job-1/overview".to_owned())
                )
            ),
            Some((Screen::Job, Some(Link::Job("job-1".to_owned(), "overview"))))
        );
        assert_eq!(
            follow(
                &job,
                &entry_for("acme", Some("/field-service/job-2/overview".to_owned()))
            ),
            Some((Screen::Job, Some(Link::Job("job-2".to_owned(), "overview"))))
        );
        for route in [
            "/field-service/job-1/bogus",
            "/field-service/job-1/history",
            "/field-service/job-1/Overview",
            "/field-service/job-1/over%76iew",
            "/field-service/job-1/",
            "/field-service/job-1/overview/extra",
            "/service/acme/field-service/job-1/bogus",
            "/service/acme/job/job-1/bogus",
            "/service/acme/exception/exc-1/overview",
            "/service/acme/support/ticket-1/overview",
            "/service/acme/initial-count/count-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        for route in [
            "/field-service/job-1/..",
            "/field-service/job-1/.",
            "/field-service/job-1/%2E%2E",
            "/field-service/job-1/%2e%2e",
            "/field-service/%2E%2E/overview",
            "/service/acme/field-service/job-1/..",
            "/service/acme/field-service/job-1/%2E%2E",
            "/service/acme/field-service/../overview",
            "/service/acme/field-service/job-1/overview/..",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        for route in [
            "/service/other/field-service/job-1/overview",
            "/service/other/job/job-1/overview",
            "/service/other/field-service/job-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        for route in [
            "/field-service/job-1?recordSection=bogus",
            "/field-service/job-1/overview?recordSection=bogus",
            "/field-service/job-1/overview?section=history",
            "/service/acme/field-service/job-1?recordSection=bogus",
            "/service/acme/job/job-1?section=bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
    }

    #[test]
    fn job_section_query_rejects_encoded_conflicts_and_repeated_keys() {
        let job = Entry::Link(Link::Job("job-1".to_owned(), "overview"));
        for route in [
            "/service/acme/job/job-1?recordSection=overview",
            "/service/acme/job/job-1?record%53ection=over%76iew",
            "/service/acme/field-service/job-1?section=overview&tab=visits",
            "/field-service/job-1?record%53ection=overview",
            "/field-service/job-1/overview?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), job, "{route}");
        }
        for route in [
            "/service/acme/job/job-1?recordSection=overview&recordSection=overview",
            "/service/acme/job/job-1?recordSection=overview&section=overview",
            "/service/acme/job/job-1?section=overview&record%53ection=overview",
            "/service/acme/job/job-1?record%53ection=bogus",
            "/service/acme/job/job-1?recordSection=over%2",
            "/service/acme/job/job-1?recordSection=%zz",
            "/service/acme/job/job-1?recordSection=%ff",
            "/field-service/job-1?recordSection=overview&section=history",
            "/field-service/job-1?record%53ection=overview&recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
    }

    #[test]
    fn job_route_threads_overview_section_to_job_view_and_rejects_invalid() {
        let job = Entry::Link(Link::Job("job-1".to_owned(), "overview"));
        for route in [
            "/field-service/job-1",
            "/field-service/job-1/overview",
            "/service/acme/job/job-1",
            "/service/acme/job/job-1/overview",
            "/service/acme/field-service/job-1/overview?recordSection=overview",
            "/service/acme/job/job-1?section=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), job, "{route}");
            assert_eq!(screen_for(&job), Screen::Job);
        }
        assert_eq!(
            job_section_for(None, "/service/acme/job/job-1"),
            Some("overview")
        );
        assert_eq!(
            job_section_for(
                Some("overview"),
                "/service/acme/job/job-1?recordSection=overview"
            ),
            Some("overview")
        );
        assert_eq!(job_section_for(Some("bogus"), "/service/acme/job/job-1"), None);
        assert_eq!(
            job_section_for(None, "/service/acme/job/job-1?recordSection=bogus"),
            None
        );
        assert_eq!(
            job_section_for(
                None,
                "/service/acme/job/job-1?recordSection=overview&section=overview"
            ),
            None
        );
        for route in [
            "/field-service/job-1/bogus",
            "/service/acme/job/job-1/history",
            "/service/acme/job/job-1?recordSection=bogus",
            "/service/acme/job/job-1?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/service/acme/job/job-1/overview".to_owned())
                )
            ),
            Some((Screen::Job, Some(Link::Job("job-1".to_owned(), "overview"))))
        );
        let source = include_str!("service.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(
            production.contains("JobRecordSection(port.0, slug, id, section.to_owned())")
        );
        assert!(production.contains("job_record_section_or_default(Some(section))"));
        assert!(production.contains("job_record_section_supported(section)"));
        assert!(!production.contains("JobRecord(port.0, slug, id)"));
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("job_section.set(section)"));
        assert!(mount.contains("section: open_job_section"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let view_at = mount.find("JobView").expect("job view");
        assert!(gate_at < view_at);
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
        assert!(login_path(Some("/login?next=%2Fservice%2Facme%2Fjob%2Fjob-1#top")));
        assert!(login_path(Some("/login?connection=not-a-directory")));
        for route in [
            "/login/",
            "/loginx",
            "/LOGIN",
            "/login/extra",
            "/service/acme/login",
            "/service/other/login",
            "",
            "/",
        ] {
            assert!(!login_path(Some(route)), "{route}");
        }
        assert!(!login_path(None));
        assert_eq!(
            entry_for("acme", Some("/service/other/job/job-1".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("service.rs");
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let login_at = mount.find("login_path(raw.as_deref())").expect("login alias");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpServicePort::new").expect("port");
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
        let signed_in = "/login?reason=sign_in&next=%2Fservice%2Facme%2Fjob%2Fjob-1";
        assert_eq!(
            login_next(Some(signed_in)).as_deref(),
            Some("/service/acme/job/job-1")
        );
        assert_eq!(login_expired(Some(signed_in)), Some(true));
        assert_eq!(
            login_next(Some("/login?next=%2Fservice%2Facme&reason=sign_in")).as_deref(),
            Some("/service/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fservice%2Facme#top")).as_deref(),
            Some("/service/acme")
        );
        assert_eq!(
            login_next(Some("/login?n%65xt=%2Fservice%2Facme")).as_deref(),
            Some("/service/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fservice%2Facme%23top")).as_deref(),
            Some("/service/acme#top")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fservice%2Facme%3Ftab%3Dvisits")).as_deref(),
            Some("/service/acme?tab=visits")
        );
        assert_eq!(
            login_next(Some("/service/acme/job/job-1")).as_deref(),
            Some("/service/acme/job/job-1")
        );
        assert_eq!(login_expired(Some("/service/acme?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login")), None);
        assert_eq!(login_next(Some("/login?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login?next=")), None);
        assert_eq!(login_next(Some("/login#next=%2Fservice%2Facme")), None);
        assert_eq!(
            login_next(Some("/login?next=%2Fservice%2Facme&next=%2Flogin")),
            None
        );
        assert_eq!(
            login_expired(Some("/login?reason=sign_in&reason=other&next=%2Fservice%2Facme")),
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
        let blocked = login_next(Some("/login?next=%2Flogin%3Fnext%3D%252Fservice%252Facme"))
            .expect("decoded next");
        assert_eq!(blocked, "/login?next=%2Fservice%2Facme");
        assert_eq!(
            account_login_href(Some(blocked)),
            "https://account-dev-erpx.jesadakorn.com/login"
        );
    }

    #[test]
    fn account_login_href_carries_only_validated_service_returns() {
        let origin = crate::select::ACCOUNT_ORIGIN;
        assert_eq!(
            account_login_href(Some("/service/acme/job/job-1".to_owned())),
            format!("{origin}/login?next=/service/acme/job/job-1")
        );
        assert_eq!(
            account_login_href(Some("/service/acme/job/job-1?tab=visits".to_owned())),
            format!("{origin}/login?next=/service/acme/job/job-1%3Ftab%3Dvisits")
        );
        assert_eq!(
            account_login_href(login_next(Some(
                "/login?next=%2Fservice%2Facme%2Fjob%2Fjob-1"
            ))),
            format!("{origin}/login?next=/service/acme/job/job-1")
        );
        for rejected in [
            None,
            Some(String::new()),
            Some("https://evil.example/login".to_owned()),
            Some("//evil.example/login".to_owned()),
            Some("/login".to_owned()),
            Some("/login?next=%2Fservice%2Facme".to_owned()),
            Some("/sso/authorize".to_owned()),
            Some("/api/auth/sign-in".to_owned()),
            Some("/product-entry".to_owned()),
            Some("/%6cogin".to_owned()),
            Some("/login%2fextra".to_owned()),
            Some("/%73so/authorize".to_owned()),
            Some("/service/acme/job/job-1?token=secret".to_owned()),
            Some("/service/acme/job/job-1?code=secret".to_owned()),
            Some("/service/acme/job/job-1?state=secret".to_owned()),
            Some("/service/acme/job/job-1?session_token=secret".to_owned()),
            Some("/service/acme/job/job-1?error=secret".to_owned()),
            Some("/service/acme/job/job-1?%74oken=secret".to_owned()),
            Some("/service/acme/job/job-1?Token=secret".to_owned()),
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
    fn return_path_accepts_service_paths_and_rejects_open_redirects() {
        assert!(erpx_ui::valid_return_path("/"));
        assert!(erpx_ui::valid_return_path("/service/acme"));
        assert!(erpx_ui::valid_return_path("/service/acme/job/job-1?tab=visits"));
        assert!(!erpx_ui::valid_return_path("https://evil.example/login"));
        assert!(!erpx_ui::valid_return_path("//evil.example/login"));
        assert!(!erpx_ui::valid_return_path("/\\evil.example"));
        assert!(!erpx_ui::valid_return_path("/%2f%2fevil.example"));
        assert!(!erpx_ui::valid_return_path("/%5cevil.example"));
        assert!(!erpx_ui::valid_return_path("relative/path"));
        assert!(!erpx_ui::valid_return_path("/has space"));
        assert!(!erpx_ui::valid_return_path("/service/acme/job/has space"));
    }

    #[test]
    fn detail_stamp_changes_with_role_or_user_and_is_stable_otherwise() {
        let base = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let stamp = detail_stamp(&base, Some("u-1"));
        assert_eq!(stamp, detail_stamp(&base, Some("u-1")));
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
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context"),
        ] {
            assert_ne!(stamp, detail_stamp(&changed, Some("u-1")));
        }
        assert_ne!(stamp, detail_stamp(&base, Some("u-2")));
        assert_ne!(stamp, detail_stamp(&base, None));
    }

    #[test]
    fn revoked_bootstrap_or_role_change_closes_gate_before_detail() {
        let prior = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let revoked =
            crate::select::resolve_context(Some(prior.clone()), Some(prior.clone()), true)
                .ok()
                .flatten();
        assert_eq!(gate(revoked), Gate::SignInRequired);
        let revoked_fallback_only =
            crate::select::resolve_context(None, Some(prior.clone()), true)
                .ok()
                .flatten();
        assert_eq!(gate(revoked_fallback_only), Gate::SignInRequired);
        for contested in [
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
                crate::select::resolve_context(Some(prior.clone()), Some(contested), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(mismatched), Gate::SignInRequired);
        }
        let agreed =
            crate::select::resolve_context(Some(prior.clone()), Some(prior.clone()), false)
                .ok()
                .flatten();
        assert!(matches!(gate(agreed), Gate::Open(_)));
    }

    #[test]
    fn contested_module_destination_or_proof_closes_gate_before_detail() {
        let prior = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context")
        .with_module("service")
        .with_destination("service")
        .with_proof("proof-1");
        for changed in [
            prior.clone().with_module("other"),
            prior.clone().with_destination("other"),
            prior.clone().with_proof("proof-2"),
        ] {
            let contested =
                crate::select::resolve_context(Some(prior.clone()), Some(changed), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(contested), Gate::SignInRequired);
        }
        let agreed =
            crate::select::resolve_context(Some(prior.clone()), Some(prior), false)
                .ok()
                .flatten();
        assert!(matches!(gate(agreed), Gate::Open(_)));
    }

    #[test]
    fn service_port_arc_stable_across_lookup_rerenders() {
        let base_context = |branch: Option<&str>, department: Option<&str>| {
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                branch.map(str::to_owned),
                department.map(str::to_owned),
            )
            .expect("context")
        };
        let headers = vec![("host".to_owned(), "acme.example".to_owned())];
        let context = base_context(Some("main"), Some("ops"));
        let first = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1"),
            )
        );
        assert!(first.starts_with(&detail_stamp(&context, Some("u-1"))));
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3101",
                "acme",
                &headers,
                &context,
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "north", &headers, &context, Some("u-1"))
        );
        let other_headers = vec![("host".to_owned(), "north.example".to_owned())];
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &other_headers,
                &context,
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2"),
            )
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        assert!(!first.contains("acme.example"));
        let secret_headers = vec![
            ("cookie".to_owned(), "session=secret-value".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        let secret_key = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &secret_headers,
            &context,
            Some("u-1"),
        );
        assert!(!secret_key.contains("secret-value"));
        assert!(!secret_key.contains("session=secret-value"));
        let mut reordered = secret_headers.clone();
        reordered.reverse();
        assert_eq!(
            secret_key,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &reordered,
                &context,
                Some("u-1"),
            )
        );
        let rotated_headers = vec![
            ("cookie".to_owned(), "session=rotated-value".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        assert_ne!(
            secret_key,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &rotated_headers,
                &context,
                Some("u-1"),
            )
        );
        let proof_key = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context.clone().with_proof("proof-secret"),
            Some("u-1"),
        );
        assert!(!proof_key.contains("proof-secret"));
        assert_ne!(first, proof_key);
        let collide_a = erpx_client::Context::new(
            "co-acme-x",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let collide_b = erpx_client::Context::new(
            "co-acme",
            "x-as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_eq!(
            detail_stamp(&collide_a, Some("u-1")),
            detail_stamp(&collide_b, Some("u-1"))
        );
        assert_ne!(
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &collide_a,
                Some("u-1"),
            ),
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &collide_b,
                Some("u-1"),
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
            base_context(Some("east"), Some("ops")),
            base_context(None, Some("ops")),
            base_context(Some("main"), Some("sales")),
            base_context(Some("main"), None),
            context.clone().with_module("service"),
            context.clone().with_destination("service"),
            context.clone().with_proof("proof-1"),
        ] {
            assert_ne!(
                first,
                port_key(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1"),
                )
            );
        }
        let source = include_str!("service.rs");
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains(
            "port_key(&stand.base, &stand.slug, &stand.headers, &context, held_user.as_deref())"
        ));
        assert_eq!(mount.matches("HttpServicePort::new").count(), 1);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        let key_at = mount.find("let key = port_key").expect("port key");
        let memo_at = mount.find("port_memo").expect("memo");
        let port_at = mount.find("HttpServicePort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(key_at < memo_at && memo_at < port_at && port_at < view);
        assert!(mount.contains("current.0 != key || current.1.is_none()"));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_service_fetch() {
        let source = include_str!("service.rs");
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpServicePort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        let resolved = mount.find("resolve_context").expect("resolved context");
        assert!(mount.contains(
            "let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);"
        ));
        assert_eq!(
            mount.matches("crate::select::use_bound_context(&stand)").count(),
            1
        );
        assert!(
            !mount.contains(".or(fallback)"),
            "denied or contested context must not fall back insecurely"
        );
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        let fallback_at = mount
            .find("crate::select::context(\"SERVICE\")")
            .expect("fallback");
        assert!(fallback_at < boot && boot < resolved && resolved < gate_at);
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(
            !mount.contains("crate::select::live_context"),
            "mount-only live snapshot must not return"
        );
        assert!(!source.contains(concat!("fn live_", "context(")));
        assert!(!source.contains(concat!("fn company_", "selector()")));
        assert!(mount.contains("detail_stamp(&context, held_user.as_deref())"));
        assert!(mount.contains("svc-job-{id}-{stamp}"));
        assert!(mount.contains("svc-exception-{id}-{stamp}"));
        assert!(mount.contains("svc-support-{id}-{stamp}"));
        assert!(mount.contains("svc-initial-count-{id}-{stamp}"));
        assert!(mount.contains("key: \"{Screen::Home.key()}-{stamp}\""));
        assert!(mount.contains("key: \"{Screen::Order.key()}-{stamp}\""));
        assert!(mount.contains("key: \"{Screen::Inbox.key()}-{stamp}\""));
        assert!(!mount.contains("key: \"{Screen::Home.key()}\","));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(source.contains("Sign in required"));
    }

    #[test]
    fn shared_route_tick_hook_replaces_local_popstate_watch_before_gate() {
        let source = include_str!("service.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn ServiceStandalone").expect("mount");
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
        let first = entry_for("acme", Some("/service/acme/job/job-1".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let foreign = entry_for("acme", Some("/service/other/job/job-1".to_owned()));
        assert_eq!(follow(&first, &foreign), None);
        let moved = entry_for("acme", Some("/service/acme/job/job-2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Job, Some(Link::Job("job-2".to_owned(), "overview"))))
        );
    }

    #[test]
    fn same_route_record_id_change_syncs_before_render_and_bumps_attempt_key() {
        let first = entry_for("acme", Some("/service/acme/job/job-1".to_owned()));
        let moved = entry_for("acme", Some("/service/acme/job/job-2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Job, Some(Link::Job("job-2".to_owned(), "overview"))))
        );
        assert_eq!(next_attempt(0), 1);
        assert_eq!(next_attempt(41), 42);
        assert_eq!(next_attempt(u64::MAX), 0);
        let source = include_str!("service.rs");
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(
            !mount.contains("use_effect(move || {"),
            "navigation sync must not wait on an effect that never reads the route"
        );
        let gate_at = mount.find("Gate::Open").expect("gate");
        let sync_at = mount.find("if prev_entry != entry").expect("render sync");
        let active_at = mount.find("let active = *screen.read();").expect("active");
        assert!(gate_at < sync_at && sync_at < active_at);
        assert_eq!(mount.matches("job_attempt.set(next_attempt(cur))").count(), 3);
        assert_eq!(mount.matches("exc_attempt.set(next_attempt(cur))").count(), 3);
        assert_eq!(mount.matches("sup_attempt.set(next_attempt(cur))").count(), 3);
        assert_eq!(mount.matches("init_attempt.set(next_attempt(cur))").count(), 3);
        assert!(mount.contains("svc-job-{id}-{stamp}-{job_try}"));
        assert!(mount.contains("svc-exception-{id}-{stamp}-{exc_try}"));
        assert!(mount.contains("svc-support-{id}-{stamp}-{sup_try}"));
        assert!(mount.contains("svc-initial-count-{id}-{stamp}-{init_try}"));
        assert!(!mount.contains("next_attempt(*job_attempt.read())"));
        assert!(!mount.contains("next_attempt(*exc_attempt.read())"));
        assert!(!mount.contains("next_attempt(*sup_attempt.read())"));
        assert!(!mount.contains("next_attempt(*init_attempt.read())"));
    }

    #[test]
    fn encoded_id_segment_decodes_once_and_round_trips_through_navigation() {
        let job = entry_for(
            "acme",
            Some("/service/acme/job/job%3A2026.01_1".to_owned()),
        );
        assert_eq!(job, Entry::Link(Link::Job("job:2026.01_1".to_owned(), "overview")));
        assert_eq!(screen_for(&job), Screen::Job);
        assert_eq!(
            follow(&Entry::Nav, &job),
            Some((Screen::Job, Some(Link::Job("job:2026.01_1".to_owned(), "overview"))))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/service/acme/exception/%E0%B9%84%E0%B8%9F%E0%B8%A5%E0%B9%8C-1".to_owned())
            ),
            Entry::Link(Link::Exception("ไฟล์-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/support/ticket%3a1".to_owned())),
            Entry::Link(Link::Support("ticket:1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/field-service/count%3A1".to_owned())),
            Entry::Link(Link::Job("count:1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/service/acme/job/%252F".to_owned())),
            Entry::Link(Link::Job("%2F".to_owned(), "overview"))
        );
        let next = entry_for(
            "acme",
            Some("/service/acme/initial-count/count%3A2".to_owned()),
        );
        assert_eq!(
            follow(&job, &next),
            Some((
                Screen::InitialCount,
                Some(Link::InitialCount("count:2".to_owned()))
            ))
        );
        for route in [
            "/service/acme/job/%",
            "/service/acme/job/%2",
            "/service/acme/job/%zz",
            "/service/acme/job/job%2",
            "/service/acme/job/%C3",
            "/service/acme/job/%C0%AF",
            "/service/acme/job/%ED%A0%80",
            "/service/acme/job/%2E",
            "/service/acme/job/%2E%2E",
            "/service/acme/job/%2e%2e",
            "/service/acme/job/job%2F1",
            "/service/acme/job/job%5C1",
            "/service/acme/job/%20job-1",
            "/service/acme/job/job%20",
            "/service/acme/job/job%0A1",
            "/service/other/job/job%3A1",
            "/service/%61cme/job/job-1",
            "/service/acme/%6Aob/job-1",
            "/field-service/%zz",
            "/field-service/%2E%2E",
            "/field-service/job%2F1",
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
                Some(format!("/service/acme/job/{}", "%78".repeat(257)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn services_index_opens_owned_field_service_links_and_fails_closed() {
        let index = Entry::List(Screen::Index);
        for route in [
            "/holdings/acme/services",
            "/holdings/acme/services?tab=visits",
            "/holdings/acme/services?recordSection=overview",
            "/holdings/acme/services#details",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), index, "{route}");
            assert_eq!(screen_for(&index), Screen::Index, "{route}");
        }
        assert_eq!(
            follow(&Entry::Nav, &index),
            Some((Screen::Index, None))
        );
        assert_eq!(
            follow(&Entry::List(Screen::Jobs), &index),
            Some((Screen::Index, None))
        );
        for route in [
            "/holdings/other/services",
            "/holdings/acme/services?recordSection=bogus",
            "/holdings/acme/services?recordSection=overview&section=overview",
            "/holdings/acme/services/",
            "/holdings/acme/services/assets",
            "/holdings/acme/services/assets/register",
            "/holdings/acme/services/legal",
            "/holdings/acme/services/legal/mine",
            "/holdings/acme/services/desk",
            "/holdings/acme/services/bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        let links = services_index_links("acme");
        assert_eq!(links.len(), 6);
        for (label, href) in &links {
            assert!(!label.is_empty(), "{href}");
            assert!(href.starts_with("/holdings/acme/services/field-service"), "{href}");
        }
        for (href, expected) in [
            (
                "/holdings/acme/services/field-service",
                Entry::List(Screen::Jobs),
            ),
            (
                "/holdings/acme/services/field-service/collaboration",
                Entry::List(Screen::Collaboration),
            ),
            (
                "/holdings/acme/services/field-service/operations",
                Entry::List(Screen::Exceptions),
            ),
            (
                "/holdings/acme/services/field-service/settings",
                Entry::List(Screen::Settings),
            ),
            (
                "/holdings/acme/services/field-service/settings/parts",
                Entry::List(Screen::PartsSetup),
            ),
            (
                "/holdings/acme/services/field-service/settings/initial-stock",
                Entry::List(Screen::InitialCounts),
            ),
        ] {
            assert!(links.iter().any(|(_, link)| link == href), "{href}");
            assert_eq!(entry_for("acme", Some(href.to_owned())), expected, "{href}");
        }
        for (_, href) in &links {
            assert_eq!(
                entry_for("other", Some(href.clone())),
                Entry::Unavailable,
                "{href}"
            );
        }
        let source = include_str!("service.rs");
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let index_at = mount.find("ServicesIndexView").expect("index view");
        assert!(gate_at < index_at);
        assert!(mount.contains("key: \"{Screen::Index.key()}-{stamp}\""));
    }

    #[test]
    fn holding_field_service_landing_opens_scoped_jobs_and_denies_other_holding() {
        let landing = Entry::List(Screen::Jobs);
        let job = Entry::Link(Link::Job("job-1".to_owned(), "overview"));
        for route in [
            "/holdings/acme/services/field-service",
            "/holdings/acme/services/field-service?tab=visits",
            "/service/acme/field-service",
            "/service/acme/field-service?tab=visits",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), landing, "{route}");
            assert_eq!(screen_for(&landing), Screen::Jobs, "{route}");
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/services".to_owned())),
            Entry::List(Screen::Index)
        );
        assert_eq!(
            screen_for(&entry_for(
                "acme",
                Some("/holdings/acme/services".to_owned())
            )),
            Screen::Index
        );
        assert_eq!(follow(&Entry::Nav, &landing), Some((Screen::Jobs, None)));
        assert_eq!(follow(&job, &landing), Some((Screen::Jobs, None)));
        assert_eq!(follow(&landing, &landing), None);
        assert_eq!(follow(&landing, &job), Some((Screen::Job, Some(Link::Job("job-1".to_owned(), "overview")))));
        for route in [
            "/field-service/job-1",
            "/service/acme/field-service/job-1",
            "/service/acme/job/job-1",
            "/holdings/acme/services/field-service/job-1",
            "/holdings/acme/services/field-service/job-1/overview",
            "/holdings/acme/services/field-service/job-1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), job, "{route}");
        }
        for route in [
            "/holdings/other/services/field-service",
            "/holdings/other/services",
            "/holdings/other/services/field-service/job-1",
            "/holdings/other/services/field-service/job-1/overview",
            "/service/other/field-service",
            "/service/other/field-service/job-1",
            "/holdings/ACME/services/field-service",
            "/holdings/%61cme/services/field-service",
            "/holdings//services/field-service",
            "/holdings/acme/services/field-service/",
            "/holdings/acme/services/field-service/job-1/bogus",
            "/holdings/acme/services/field-service/job-1/",
            "/holdings/acme/services/field-service/job-1/overview/extra",
            "/holdings/acme/services/field-service/has space",
            "/holdings/acme/services/field-service/%2E%2E",
            "/holdings/acme/services/field-service/job%2F1",
            "/holdings/acme/services/field-service?recordSection=bogus",
            "/holdings/acme/services/field-service?recordSection=overview&section=overview",
            "/service/acme/field-service?recordSection=bogus",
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
                Some(format!("/holdings/acme/services/field-service/{}", "x".repeat(257)))
            ),
            Entry::Unavailable
        );
        let denied = entry_for(
            "acme",
            Some("/holdings/other/services/field-service".to_owned()),
        );
        assert_eq!(denied, Entry::Unavailable);
        assert_eq!(screen_for(&denied), Screen::Home);
        for prev in [Entry::Nav, landing.clone(), job.clone(), Entry::Unavailable] {
            assert_eq!(follow(&prev, &Entry::Unavailable), None);
        }
        assert_eq!(
            follow(&Entry::Unavailable, &landing),
            Some((Screen::Jobs, None))
        );
    }

    #[test]
    fn field_service_settings_route_opens_owner_view_and_fails_closed() {
        let settings = Entry::List(Screen::Settings);
        let job = Entry::Link(Link::Job("job-1".to_owned(), "overview"));
        for route in [
            "/field-service/settings",
            "/field-service/settings?tab=visits",
            "/field-service/settings?recordSection=overview",
            "/service/acme/field-service/settings",
            "/service/acme/field-service/settings?tab=visits",
            "/service/acme/field-service/settings?recordSection=overview",
            "/holdings/acme/services/field-service/settings",
            "/holdings/acme/services/field-service/settings?recordSection=overview",
            "/holdings/acme/@record/services/field-service/settings",
            "/holdings/acme/@record/services/field-service/settings?tab=visits",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), settings, "{route}");
            assert_eq!(screen_for(&settings), Screen::Settings, "{route}");
        }
        assert_eq!(
            follow(&Entry::Nav, &settings),
            Some((Screen::Settings, None))
        );
        assert_eq!(
            follow(&job, &settings),
            Some((Screen::Settings, None))
        );
        assert_eq!(follow(&settings, &settings), None);
        assert_eq!(
            follow(&settings, &job),
            Some((Screen::Job, Some(Link::Job("job-1".to_owned(), "overview"))))
        );
        assert_eq!(follow(&job, &Entry::Unavailable), None);
        for route in [
            "/field-service/settings/",
            "/field-service/settings/overview",
            "/field-service/settings?recordSection=bogus",
            "/field-service/settings?recordSection=overview&section=overview",
            "/service/other/field-service/settings",
            "/service/acme/field-service/settings/",
            "/service/acme/field-service/settings/overview",
            "/service/acme/field-service/settings?recordSection=bogus",
            "/service/acme/field-service/settings/extra/segment",
            "/holdings/other/services/field-service/settings",
            "/holdings/ACME/services/field-service/settings",
            "/holdings/acme/services/field-service/settings/",
            "/holdings/acme/services/field-service/settings/overview",
            "/holdings/acme/services/field-service/settings?recordSection=bogus",
            "/holdings/other/@record/services/field-service/settings",
            "/holdings/acme/@record/services/field-service/settings/",
            "/holdings/acme/@record/services/field-service/settings?recordSection=bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        for route in [
            "/field-service/job-1",
            "/service/acme/field-service/job-1",
            "/service/acme/job/job-1",
            "/service/acme/job/settings",
            "/holdings/acme/services/field-service/job-1",
            "/holdings/acme/services/field-service/job-1/overview",
        ] {
            let expected = if route == "/service/acme/job/settings" {
                Entry::Link(Link::Job("settings".to_owned(), "overview"))
            } else {
                job.clone()
            };
            assert_eq!(entry_for("acme", Some(route.to_owned())), expected, "{route}");
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/services".to_owned())),
            Entry::List(Screen::Index)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/services".to_owned())),
            Entry::Nav
        );
        let source = include_str!("service.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("use erpx_service_product_ui::screens::ServiceSettingsScreen;"));
        assert!(production.contains("ServiceSettingsScreen(port.0, slug)"));
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("SettingsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("key: \"{Screen::Settings.key()}-{stamp}\""));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let view_at = mount.find("SettingsView").expect("settings view");
        assert!(gate_at < view_at);
    }

    #[test]
    fn field_service_settings_parts_route_opens_parts_setup_and_fails_closed() {
        let parts = Entry::List(Screen::PartsSetup);
        let settings = Entry::List(Screen::Settings);
        let job = Entry::Link(Link::Job("job-1".to_owned(), "overview"));
        for route in [
            "/field-service/settings/parts",
            "/field-service/settings/parts?tab=visits",
            "/field-service/settings/parts?recordSection=overview",
            "/service/acme/field-service/settings/parts",
            "/service/acme/field-service/settings/parts?tab=visits",
            "/service/acme/field-service/settings/parts?recordSection=overview",
            "/holdings/acme/services/field-service/settings/parts",
            "/holdings/acme/services/field-service/settings/parts?recordSection=overview",
            "/holdings/acme/@record/services/field-service/settings/parts",
            "/holdings/acme/@record/services/field-service/settings/parts?tab=visits",
            "/holdings/acme/services/field-service/settings/parts?section=overview",
            "/holdings/acme/services/field-service/settings/parts#details",
            "/service/acme/field-service/settings/parts?section=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), parts, "{route}");
            assert_eq!(screen_for(&parts), Screen::PartsSetup, "{route}");
        }
        assert_eq!(
            follow(&Entry::Nav, &parts),
            Some((Screen::PartsSetup, None))
        );
        assert_eq!(follow(&job, &parts), Some((Screen::PartsSetup, None)));
        assert_eq!(follow(&parts, &parts), None);
        assert_eq!(
            follow(&parts, &settings),
            Some((Screen::Settings, None))
        );
        assert_eq!(
            follow(&parts, &job),
            Some((Screen::Job, Some(Link::Job("job-1".to_owned(), "overview"))))
        );
        assert_eq!(follow(&parts, &Entry::Unavailable), None);
        for route in [
            "/field-service/settings/parts/",
            "/field-service/settings/parts/extra",
            "/field-service/settings/Parts",
            "/field-service/settings/%70arts",
            "/field-service/settings/parts?recordSection=bogus",
            "/field-service/settings/parts?recordSection=overview&section=overview",
            "/service/other/field-service/settings/parts",
            "/service/acme/field-service/settings/parts/extra",
            "/service/acme/field-service/settings/parts/",
            "/service/acme/field-service/settings/Parts",
            "/holdings/other/services/field-service/settings/parts",
            "/holdings/ACME/services/field-service/settings/parts",
            "/holdings/%61cme/services/field-service/settings/parts",
            "/holdings/acme/services/field-service/settings/parts/",
            "/holdings/acme/services/field-service/settings/parts/extra",
            "/holdings/acme/services/field-service/settings/%70arts",
            "/holdings/acme/services/field-service/settings/Parts",
            "/holdings/acme/services/field-service/settings/..",
            "/holdings/acme/services/field-service/settings/parts?recordSection=bogus",
            "/holdings/other/@record/services/field-service/settings/parts",
            "/holdings/acme/@record/services/field-service/settings/parts/extra",
            "/holdings/acme/@record/services/field-service/settings/%70arts",
            "/holdings/acme/@record/services/field-service/settings/parts?recordSection=bogus",
            "/holdings/acme/@record/services/field-service/settings/parts/",
            "/holdings/acme/@record/services/field-service/settings/Parts",
            "/holdings/acme/@record/services/field-service/settings/parts?recordSection=overview&section=overview",
            "/holdings//services/field-service/settings/parts",
            "/holdings/acme/services/field-service/settings//parts",
            "/holdings/acme/services/field-service/settings/%2E%2E",
            "/holdings/acme/services/field-service/settings/parts?recordSection=overview&recordSection=overview",
            "/holdings/acme/services/field-service/settings/parts?record%53ection=bogus",
            "/holdings/acme/services/field-service/settings/parts?recordSection=%zz",
            "/service/acme/field-service/settings/parts?recordSection=bogus",
            "/service/acme/field-service/settings/parts?recordSection=overview&section=overview",
            "/service/acme/field-service/settings/%70arts",
            "/service/acme/field-service/settings/Parts",
            "/field-service/settings/parts?record%53ection=bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        let source = include_str!("service.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("PartsSetupScreen(port.0, slug)"));
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("PartsSetupView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("key: \"{Screen::PartsSetup.key()}-{stamp}\""));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let view_at = mount.find("PartsSetupView").expect("parts view");
        assert!(gate_at < view_at);
    }

    #[test]
    fn holding_record_field_service_job_link_opens_and_fails_closed() {
        let job = Entry::Link(Link::Job("job-1".to_owned(), "overview"));
        for route in [
            "/holdings/acme/@record/services/field-service/job-1",
            "/holdings/acme/@record/services/field-service/job-1/overview",
            "/holdings/acme/@record/services/field-service/job-1?recordSection=overview",
            "/holdings/acme/@record/services/field-service/job-1/overview?recordSection=overview",
            "/holdings/acme/@record/services/field-service/job-1?tab=visits",
            "/holdings/acme/@record/services/field-service/job%2D1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), job, "{route}");
            assert_eq!(screen_for(&job), Screen::Job, "{route}");
        }
        assert_eq!(
            follow(&Entry::Nav, &job),
            Some((Screen::Job, Some(Link::Job("job-1".to_owned(), "overview"))))
        );
        assert_eq!(
            follow(
                &job,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/@record/services/field-service/job-2/overview".to_owned())
                )
            ),
            Some((Screen::Job, Some(Link::Job("job-2".to_owned(), "overview"))))
        );
        assert_eq!(follow(&job, &Entry::Unavailable), None);
        for route in [
            "/holdings/other/@record/services/field-service/job-1",
            "/holdings/other/@record/services/field-service/job-1/overview",
            "/holdings/ACME/@record/services/field-service/job-1/overview",
            "/holdings/%61cme/@record/services/field-service/job-1/overview",
            "/holdings//services/field-service/job-1/overview",
            "/holdings/acme/@record/services/field-service/",
            "/holdings/acme/@record/services/field-service//overview",
            "/holdings/acme/@record/services/field-service/job-1/",
            "/holdings/acme/@record/services/field-service/job-1/bogus",
            "/holdings/acme/@record/services/field-service/job-1/history",
            "/holdings/acme/@record/services/field-service/job-1/Overview",
            "/holdings/acme/@record/services/field-service/job-1/over%76iew",
            "/holdings/acme/@record/services/field-service/job-1/overview/extra",
            "/holdings/acme/@record/services/field-service/has space",
            "/holdings/acme/@record/services/field-service/.",
            "/holdings/acme/@record/services/field-service/..",
            "/holdings/acme/@record/services/field-service/%2E%2E/overview",
            "/holdings/acme/@record/services/field-service/job%2F1/overview",
            "/holdings/acme/@record/services/field-service/job-1?recordSection=bogus",
            "/holdings/acme/@record/services/field-service/job-1/overview?recordSection=bogus",
            "/holdings/acme/@record/services/field-service/job-1?recordSection=overview&section=overview",
            "/holdings/acme/@record/services/field-service/job-1/overview?section=history",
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
                    "/holdings/acme/@record/services/field-service/{}/overview",
                    "x".repeat(257)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/services".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/services/field-service/settings".to_owned())
            ),
            Entry::List(Screen::Settings)
        );
        let source = include_str!("service.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("JobRecordSection(port.0, slug, id, section.to_owned())"));
        assert!(production.contains("job_record_section_supported(section)"));
    }

    #[test]
    fn shell_collaboration_support_and_initial_stock_routes_open_owner_views_and_operations_list() {
        let operations = Entry::List(Screen::Exceptions);
        let collaboration = Entry::List(Screen::Collaboration);
        let support = Entry::Link(Link::Support("ticket-1".to_owned()));
        let exception = Entry::Link(Link::Exception("op-1".to_owned()));
        let counts = Entry::List(Screen::InitialCounts);
        let count = Entry::Link(Link::InitialCount("count-1".to_owned()));
        let job = Entry::Link(Link::Job("job-1".to_owned(), "overview"));
        for route in [
            "/field-service/collaboration",
            "/field-service/collaboration?tab=visits",
            "/service/acme/field-service/collaboration",
            "/service/acme/field-service/collaboration?recordSection=overview",
            "/holdings/acme/services/field-service/collaboration",
            "/holdings/acme/services/field-service/collaboration?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), collaboration, "{route}");
            assert_eq!(screen_for(&collaboration), Screen::Collaboration, "{route}");
        }
        for route in [
            "/field-service/support/ticket-1",
            "/service/acme/field-service/support/ticket-1",
            "/holdings/acme/services/field-service/support/ticket-1",
            "/holdings/acme/services/field-service/support/ticket-1?recordSection=overview",
            "/holdings/acme/@record/services/field-service/support/ticket-1",
            "/holdings/acme/@record/services/field-service/support/ticket-1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), support, "{route}");
            assert_eq!(screen_for(&support), Screen::Support, "{route}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/field-service/support/ticket%3A1".to_owned())
            ),
            Entry::Link(Link::Support("ticket:1".to_owned()))
        );
        for route in [
            "/field-service/operations/op-1",
            "/service/acme/field-service/operations/op-1",
            "/holdings/acme/services/field-service/operations/op-1",
            "/holdings/acme/services/field-service/operations/op-1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), exception, "{route}");
            assert_eq!(screen_for(&exception), Screen::Exception, "{route}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/field-service/operations/op%3A1".to_owned())
            ),
            Entry::Link(Link::Exception("op:1".to_owned()))
        );
        for route in [
            "/field-service/operations",
            "/field-service/operations?tab=visits",
            "/service/acme/field-service/operations",
            "/service/acme/field-service/operations?recordSection=overview",
            "/holdings/acme/services/field-service/operations",
            "/holdings/acme/services/field-service/operations?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), operations, "{route}");
            assert_eq!(screen_for(&operations), Screen::Exceptions, "{route}");
        }
        assert_eq!(
            follow(&Entry::Nav, &operations),
            Some((Screen::Exceptions, None))
        );
        assert_eq!(
            follow(&job, &exception),
            Some((Screen::Exception, Some(Link::Exception("op-1".to_owned()))))
        );
        for route in [
            "/field-service/settings/initial-stock",
            "/field-service/settings/initial-stock?tab=visits",
            "/service/acme/field-service/settings/initial-stock",
            "/service/acme/field-service/settings/initial-stock?recordSection=overview",
            "/holdings/acme/services/field-service/settings/initial-stock",
            "/holdings/acme/services/field-service/settings/initial-stock?section=overview",
            "/holdings/acme/services/field-service/settings/initial-stock#details",
            "/holdings/acme/@record/services/field-service/settings/initial-stock",
            "/holdings/acme/@record/services/field-service/settings/initial-stock?tab=visits",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), counts, "{route}");
            assert_eq!(screen_for(&counts), Screen::InitialCounts, "{route}");
        }
        for route in [
            "/field-service/settings/initial-stock/count-1",
            "/service/acme/field-service/settings/initial-stock/count-1",
            "/holdings/acme/services/field-service/settings/initial-stock/count-1",
            "/holdings/acme/@record/services/field-service/settings/initial-stock/count-1",
        ] {
            assert_eq!(entry_for("acme", Some(route.to_owned())), count, "{route}");
            assert_eq!(screen_for(&count), Screen::InitialCount, "{route}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/field-service/settings/initial-stock/count%3A1".to_owned())
            ),
            Entry::Link(Link::InitialCount("count:1".to_owned()))
        );
        assert_eq!(
            follow(&Entry::Nav, &collaboration),
            Some((Screen::Collaboration, None))
        );
        assert_eq!(
            follow(&job, &support),
            Some((Screen::Support, Some(Link::Support("ticket-1".to_owned()))))
        );
        assert_eq!(
            follow(&collaboration, &counts),
            Some((Screen::InitialCounts, None))
        );
        assert_eq!(
            follow(&counts, &count),
            Some((
                Screen::InitialCount,
                Some(Link::InitialCount("count-1".to_owned()))
            ))
        );
        assert_eq!(follow(&collaboration, &collaboration), None);
        assert_eq!(
            entry_for("acme", Some("/service/acme/job/collaboration".to_owned())),
            Entry::Link(Link::Job("collaboration".to_owned(), "overview"))
        );
        for route in [
            "/field-service/operations/",
            "/field-service/operations?recordSection=bogus",
            "/field-service/operations/has space",
            "/field-service/operations/%2E%2E",
            "/field-service/operations/op-1/extra",
            "/service/acme/field-service/operations?recordSection=bogus",
            "/service/acme/field-service/operations/op-1/extra",
            "/service/other/field-service/operations",
            "/service/other/field-service/operations/op-1",
            "/holdings/acme/services/field-service/operations?recordSection=bogus",
            "/holdings/acme/services/field-service/operations/",
            "/holdings/acme/services/field-service/operations/has space",
            "/holdings/acme/services/field-service/operations/op-1/extra",
            "/holdings/acme/services/field-service/operations/op-1?recordSection=bogus",
            "/holdings/other/services/field-service/operations/op-1",
            "/holdings/acme/@record/services/field-service/operations",
            "/holdings/acme/@record/services/field-service/operations/op-1",
            "/holdings/acme/@record/services/field-service/collaboration",
            "/holdings/other/@record/services/field-service/support/ticket-1",
            "/holdings/acme/@record/services/field-service/support",
            "/holdings/acme/@record/services/field-service/support/",
            "/holdings/acme/@record/services/field-service/support/ticket-1/overview",
            "/holdings/acme/@record/services/field-service/support/ticket-1/extra",
            "/holdings/acme/@record/services/field-service/support/ticket-1?recordSection=bogus",
            "/holdings/acme/@record/services/field-service/support/%2E%2E",
            "/holdings/acme/@record/services/field-service/support/has space",
            "/field-service/collaboration/extra",
            "/field-service/collaboration/",
            "/field-service/collaboration?recordSection=overview&section=overview",
            "/service/acme/field-service/collaboration/extra",
            "/service/other/field-service/collaboration",
            "/holdings/acme/services/field-service/collaboration/extra",
            "/holdings/acme/services/field-service/collaboration?recordSection=bogus",
            "/holdings/other/services/field-service/collaboration",
            "/field-service/support",
            "/field-service/support/",
            "/field-service/support/has space",
            "/field-service/support/..",
            "/field-service/support/ticket-1/extra",
            "/service/acme/field-service/support",
            "/service/other/field-service/support/ticket-1",
            "/holdings/acme/services/field-service/support",
            "/holdings/acme/services/field-service/support/ticket-1/extra",
            "/holdings/acme/services/field-service/support/ticket-1?recordSection=bogus",
            "/holdings/other/services/field-service/support/ticket-1",
            "/field-service/settings/initial-stock/",
            "/field-service/settings/initial-stock/count-1/extra",
            "/field-service/settings/%69nitial-stock",
            "/field-service/settings/Initial-Stock",
            "/field-service/settings/initial-stock?recordSection=bogus",
            "/service/acme/field-service/settings/initial-stock/",
            "/service/acme/field-service/settings/initial-stock/count-1/extra",
            "/service/other/field-service/settings/initial-stock",
            "/service/other/field-service/settings/initial-stock/count-1",
            "/holdings/acme/services/field-service/settings/initial-stock/",
            "/holdings/acme/services/field-service/settings/initial-stock/count-1/extra",
            "/holdings/acme/services/field-service/settings/initial-stock/has space",
            "/holdings/acme/services/field-service/settings/initial-stock/%2E%2E",
            "/holdings/acme/services/field-service/settings/initial-stock?recordSection=overview&recordSection=overview",
            "/holdings/other/services/field-service/settings/initial-stock",
            "/holdings/%61cme/services/field-service/settings/initial-stock",
            "/holdings/acme/@record/services/field-service/settings/initial-stock/",
            "/holdings/acme/@record/services/field-service/settings/initial-stock/count-1/extra",
            "/holdings/other/@record/services/field-service/settings/initial-stock/count-1",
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
                    "/holdings/acme/services/field-service/settings/initial-stock/{}",
                    "x".repeat(257)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(screen_for(&Entry::Unavailable), Screen::Home);
        for prev in [
            Entry::Nav,
            collaboration.clone(),
            support.clone(),
            exception.clone(),
            counts.clone(),
            count.clone(),
            job.clone(),
        ] {
            assert_eq!(follow(&prev, &Entry::Unavailable), None);
        }
        assert_eq!(
            follow(&Entry::Unavailable, &collaboration),
            Some((Screen::Collaboration, None))
        );
        assert_eq!(
            follow(&Entry::Unavailable, &support),
            Some((Screen::Support, Some(Link::Support("ticket-1".to_owned()))))
        );
        let source = include_str!("service.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("CollaborationList(port.0, slug)"));
        assert!(production.contains("SupportRecord(port.0, slug, id)"));
        assert!(production.contains("ExceptionRecord(port.0, slug, id)"));
        assert!(production.contains("ExceptionList(port.0, slug)"));
        assert!(production.contains("InitialCountScreen(port.0, slug)"));
        assert!(production.contains("InitialCountRecordScreen(port.0, slug, id)"));
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("CollaborationView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("SupportView { port: view.clone(), slug: slug.clone(), id: id.clone() }"));
        assert!(mount.contains("InitialCountsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("key: \"{Screen::Collaboration.key()}-{stamp}\""));
        assert!(mount.contains("key: \"{Screen::InitialCounts.key()}-{stamp}\""));
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in ["CollaborationView", "SupportView", "InitialCountsView", "InitialCountView"] {
            let view_at = mount.find(view).expect("view");
            assert!(gate_at < view_at, "{view}");
        }
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fservices%2Ffield-service%2Fjobs";
        let role = Entry::Link(Link::RoleChoice(RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/services/field-service/jobs".to_owned(),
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
            Entry::Link(Link::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/services/field-service/jobs".to_owned(),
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
            Entry::Link(Link::RoleChoice(RoleEntry {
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
            format!("/holdings/%61cme/choose-work-role?companyId=co-acme&next={next}"),
            format!("/service/acme/choose-work-role?companyId=co-acme&next={next}"),
            format!(
                "/holdings/acme/services/field-service/choose-work-role?companyId=co-acme&next={next}"
            ),
            format!(
                "/holdings/acme/@record/services/field-service/choose-work-role?companyId=co-acme&next={next}"
            ),
            format!("/field-service/choose-work-role?companyId=co-acme&next={next}"),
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
        assert_eq!(screen_for(&role), Screen::RoleChoice);
        assert_eq!(
            follow(&Entry::Nav, &role),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/services/field-service/jobs".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &role), None);
        let foreign = entry_for(
            "acme",
            Some("/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned()),
        );
        assert_eq!(follow(&role, &foreign), None);
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "svc-role-choice");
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
        let source = include_str!("service.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("role.next.split('/').nth(2) != Some(slug)"));
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("role.company == role_company"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_at = mount.find("role.company == role_company").expect("role gate");
        assert!(gate_at < role_at);
    }

    #[test]
    fn role_choice_context_switch_remounts_instead_of_reusing_pending_state() {
        let first = Entry::Link(Link::RoleChoice(RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/services/field-service/jobs".to_owned(),
            changed: false,
        }));
        let second_role = RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/home".to_owned(),
            changed: false,
        };
        let second = Entry::Link(Link::RoleChoice(second_role.clone()));
        assert_eq!(
            follow(&first, &second),
            Some((Screen::RoleChoice, Some(Link::RoleChoice(second_role))))
        );
        let source = include_str!("service.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains(
            "key: \"{Screen::RoleChoice.key()}-{key}-{role.company}-{role.next}-{role.changed}\""
        ));
        assert!(!mount.contains(
            "key: \"{Screen::RoleChoice.key()}-{stamp}-{role.company}-{role.next}-{role.changed}\""
        ));
        assert!(mount.contains("let stamp = detail_stamp(&context, held_user.as_deref());"));
    }

    #[test]
    fn role_choice_port_key_is_collision_free_across_stamp_boundaries() {
        let collide_a = erpx_client::Context::new(
            "co-x",
            "a-1",
            2,
            5,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let collide_b = erpx_client::Context::new(
            "co-x",
            "a",
            1,
            2,
            Some("5-main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_eq!(
            detail_stamp(&collide_a, Some("u1")),
            detail_stamp(&collide_b, Some("u1"))
        );
        assert_ne!(
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &[],
                &collide_a,
                Some("u1"),
            ),
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &[],
                &collide_b,
                Some("u1"),
            )
        );
    }

    #[test]
    fn launch_deep_link_validates_company_slug_and_safe_next() {
        let next = "%2Fholdings%2Facme%2Fservices%2Ffield-service%2Fjobs";
        let launch = Entry::Link(Link::Launch(RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/services/field-service/jobs".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for("acme", Some(format!("/launch?companyId=co-acme&next={next}"))),
            launch.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/holdings/acme/launch?companyId=co-acme&next={next}"))
            ),
            launch.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/launch?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::Launch(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/services/field-service/jobs".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch".to_owned())
            ),
            Entry::Link(Link::Launch(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/home".to_owned(),
                changed: false,
            }))
        );
        for raw in [
            "/launch".to_owned(),
            "/launch?companyId=co-acme".to_owned(),
            "/launch?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/launch/extra?companyId=co-acme&next={next}"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/launch?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome".to_owned(),
            "/holdings/other/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/launch/extra?companyId=co-acme&next={next}"),
            format!("/holdings/%61cme/launch?companyId=co-acme&next={next}"),
            format!("/service/acme/launch?companyId=co-acme&next={next}"),
            format!("/field-service/launch?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed launch link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for("", Some(format!("/launch?companyId=co-acme&next={next}"))),
            Entry::Unavailable
        );
        assert_eq!(
            follow(&Entry::Nav, &launch),
            Some((
                Screen::Launch,
                Some(Link::Launch(RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/services/field-service/jobs".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&launch, &launch), None);
        assert_eq!(
            follow(&launch, &entry_for("acme", Some("/service/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert!(!Screen::all().contains(&Screen::Launch));
        assert_eq!(Screen::Launch.key(), "svc-launch");
        assert_eq!(Screen::Launch.label(), "Launch");
        let role = RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/home".to_owned(),
            changed: false,
        };
        assert_ne!(launch_key("port", &role), launch_key("other-port", &role));
        let changed_role = RoleEntry {
            changed: true,
            ..role.clone()
        };
        assert_ne!(launch_key("port", &role), launch_key("port", &changed_role));
        let source = include_str!("service.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn launch_entry_for(slug: &str, query: Option<&str>) -> Entry"));
        assert!(production.contains("fn LaunchView"));
        assert!(production.contains("selected_still_valid(list, &company)"));
        assert!(production.contains("go(&next_effect)"));
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("launch.company == role_company"));
        assert!(mount.contains("LaunchView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let launch_at = mount
            .find("launch.company == role_company")
            .expect("launch gate");
        assert!(gate_at < launch_at);
    }
}
