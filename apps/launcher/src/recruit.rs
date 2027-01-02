use std::sync::Arc;

use dioxus::prelude::*;
use erpx_recruit_product_ui::{
    ApplicationList, ApplicationRecord, ApplicationRecordPaneSection, ApplicationRecordSection,
    BytesTransport, CandidatePipeline, CandidatePrivacyRecord, CandidatePrivacyRecordSection,
    CandidateRecord, CandidateRecordPaneSection, CandidateRecordSection,
    HireHandoffQueue, HireHandoffRecord, HireHandoffRecordSection, HttpRecruitPort,
    RecruitHome, RecruitPort, RecruitRoot,
    RequisitionList, RequisitionRecord, RequisitionRecordPaneSection, RequisitionRecordSection,
};

use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap, go,
    launch_path, pick_still_valid, role_query, roles_revoked, visible_options,
};
use crate::select::{Gate, gate};

const CSS: &str = include_str!("../../../products/recruit/ui-dioxus/src/recruit.css");
const FRONT_CSS: &str = include_str!("../../../platform/ui/src/foundation.css");

#[derive(Clone)]
struct Port(Arc<dyn RecruitPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

struct RecruitBytes {
    base: String,
    slug: String,
}

fn recruit_upload_ok(base: &str, slug: &str, url: &str) -> bool {
    let base = base.trim_end_matches('/');
    if url.is_empty()
        || url
            .bytes()
            .any(|byte| byte <= b' ' || byte == b'\\' || byte == b'?' || byte == b'#')
    {
        return false;
    }
    let prefix = format!("{base}/api/v1/holdings/{slug}/uploads/");
    let Some(intent) = url
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix("/content"))
    else {
        return false;
    };
    let lower = intent.to_ascii_lowercase();
    !intent.is_empty()
        && !intent.contains('/')
        && !intent.contains('@')
        && intent != "."
        && intent != ".."
        && !intent.contains("..")
        && !lower.contains("%2f")
        && !lower.contains("%5c")
        && lower != "%2e"
        && lower != "%2e%2e"
        && lower != ".%2e"
        && lower != "%2e."
}

fn recruit_bytes(base: String, slug: String) -> Arc<dyn BytesTransport> {
    Arc::new(RecruitBytes { base, slug })
}

#[cfg(target_arch = "wasm32")]
impl BytesTransport for RecruitBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !recruit_upload_ok(&self.base, &self.slug, url) {
            return Err("document upload URL refused".to_owned());
        }
        let xhr = web_sys::XmlHttpRequest::new().map_err(xhr_text)?;
        xhr.open_with_async("PUT", url, false).map_err(xhr_text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value).map_err(xhr_text)?;
            }
        }
        let array = web_sys::js_sys::Uint8Array::new_with_length(body.len() as u32);
        array.copy_from(body);
        xhr.send_with_opt_js_u8_array(Some(&array))
            .map_err(xhr_text)?;
        Ok(erpx_client::TransportResponse {
            status: xhr.status().map_err(xhr_text)?,
            body: xhr.response_text().map_err(xhr_text)?.unwrap_or_default(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
fn xhr_text(error: web_sys::wasm_bindgen::JsValue) -> String {
    error
        .as_string()
        .unwrap_or_else(|| "browser request failed: network unavailable".to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
impl BytesTransport for RecruitBytes {
    fn put_bytes(
        &self,
        url: &str,
        _headers: &[(String, String)],
        _body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !recruit_upload_ok(&self.base, &self.slug, url) {
            return Err("document upload URL refused".to_owned());
        }
        Err("document upload unavailable on this client".to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Requisitions,
    Requisition,
    Pipeline,
    Applications,
    Application,
    Candidate,
    Privacy,
    Handoffs,
    Handoff,
    RoleChoice,
}

impl Screen {
    fn all() -> [Screen; 10] {
        [
            Screen::Home,
            Screen::Requisitions,
            Screen::Requisition,
            Screen::Pipeline,
            Screen::Applications,
            Screen::Application,
            Screen::Candidate,
            Screen::Privacy,
            Screen::Handoffs,
            Screen::Handoff,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "rec-home",
            Screen::Requisitions => "rec-requisitions",
            Screen::Requisition => "rec-requisition",
            Screen::Pipeline => "rec-pipeline",
            Screen::Applications => "rec-applications",
            Screen::Application => "rec-application",
            Screen::Candidate => "rec-candidate",
            Screen::Privacy => "rec-privacy",
            Screen::Handoffs => "rec-handoffs",
            Screen::Handoff => "rec-handoff",
            Screen::RoleChoice => "rec-role-choice",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Requisitions => "Requisitions",
            Screen::Requisition => "Requisition",
            Screen::Pipeline => "Candidate pipeline",
            Screen::Applications => "Applications",
            Screen::Application => "Application",
            Screen::Candidate => "Candidate",
            Screen::Privacy => "Candidate privacy",
            Screen::Handoffs => "Hire handoffs",
            Screen::Handoff => "Hire handoff",
            Screen::RoleChoice => "Work role",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text != "."
        && !text.contains("..")
        && text.len() <= 180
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

fn app_section(seg: &str) -> Option<&'static str> {
    (seg == "overview" && erpx_recruit_product_ui::screens::application_record_section_ok(seg))
        .then_some("overview")
}

fn talent_query_ok(raw: &str, path_section: Option<&str>) -> bool {
    match crate::select::record_section_from_raw(raw, &["overview"]) {
        Ok(None) => true,
        Ok(Some(queried)) => path_section.is_none() || path_section == Some(queried.as_str()),
        Err(()) => false,
    }
}

fn req_section(seg: &str) -> Option<&'static str> {
    (seg == "overview" && erpx_recruit_product_ui::screens::requisition_record_section_ok(seg))
        .then_some("overview")
}

fn req_query_ok(raw: &str, path_section: Option<&str>) -> bool {
    match crate::select::record_section_from_raw(raw, &["overview"]) {
        Ok(None) => true,
        Ok(Some(queried)) => path_section.is_none() || path_section == Some(queried.as_str()),
        Err(()) => false,
    }
}

fn cand_section(seg: &str) -> Option<&'static str> {
    (seg == "overview" && erpx_recruit_product_ui::screens::candidate_record_section_ok(seg))
        .then_some("overview")
}

fn priv_section(seg: &str) -> Option<&'static str> {
    (seg == "overview"
        && erpx_recruit_product_ui::screens::candidate_privacy_record_section_ok(seg))
        .then_some("overview")
}

fn hand_section(seg: &str) -> Option<&'static str> {
    (seg == "overview"
        && erpx_recruit_product_ui::screens::hire_handoff_record_section_ok(seg))
        .then_some("overview")
}

fn slug_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn path_slug(raw: &str) -> Option<String> {
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let mut parts = path.split('/');
    match (parts.next(), parts.next()) {
        (Some(""), Some("recruit")) | (Some(""), Some("holdings")) => {}
        _ => return None,
    }
    let slug = parts.next()?;
    slug_ok(slug).then(|| slug.to_owned())
}

fn holding_slug(mounted: &str, raw: Option<&str>) -> Option<String> {
    let from_path = raw.and_then(path_slug);
    if slug_ok(mounted) {
        return (from_path.is_none() || from_path.as_deref() == Some(mounted))
            .then(|| mounted.to_owned());
    }
    from_path
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Requisition(String),
    RequisitionSection(String, &'static str),
    RequisitionPaneSection(String, &'static str),
    Application(String),
    ApplicationSection(String, &'static str),
    PaneSection(String, &'static str),
    Candidate(String),
    CandidateSection(String, &'static str),
    CandidatePaneSection(String, &'static str),
    Privacy(String),
    PrivacySection(String, &'static str),
    Handoff(String),
    HandoffSection(String, &'static str),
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
    let path = role.next.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    if let Some(base) = parts
        .iter()
        .rposition(|part| *part == "people-organization")
        .filter(|org| *org >= 3)
    {
        if parts.get(base + 1) == Some(&"talent") && !talent_scope_ok(&parts[3..base]) {
            return Entry::Unavailable;
        }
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
    if parts.get(1) != Some(&"holdings") && parts.get(1) != Some(&"recruit") {
        return Entry::Unavailable;
    }
    if parts.get(2) != Some(&slug) {
        return Entry::Unavailable;
    }
    if let Some(base) = parts
        .iter()
        .rposition(|part| *part == "people-organization")
        .filter(|org| *org >= 3)
    {
        if parts.get(base + 1) == Some(&"talent") && !talent_scope_ok(&parts[3..base]) {
            return Entry::Unavailable;
        }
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
        if parts.iter().any(|part| *part == "choose-work-role") {
            return Entry::Unavailable;
        }
        return entry_for_holding(path, slug, &raw);
    }
    if !path.starts_with("/recruit/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "recruit" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.get(2) != Some(&slug) {
        return Entry::Nav;
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "recruit"
        && parts[2] == slug
        && parts[3] == "application"
    {
        let id = parts[4];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        return match app_section(parts[5]) {
            Some(section) if talent_query_ok(&raw, Some(section)) => {
                Entry::Link(Link::ApplicationSection(id.to_owned(), section))
            }
            Some(_) => Entry::Unavailable,
            None => Entry::Nav,
        };
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "recruit"
        && parts[2] == slug
        && parts[3] == "requisition"
    {
        let id = parts[4];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        return match req_section(parts[5]) {
            Some(section) if req_query_ok(&raw, Some(section)) => {
                Entry::Link(Link::RequisitionSection(id.to_owned(), section))
            }
            Some(_) => Entry::Unavailable,
            None => Entry::Nav,
        };
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "recruit"
        && parts[2] == slug
        && parts[3] == "privacy"
    {
        let id = parts[4];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        return match priv_section(parts[5]) {
            Some(section) if talent_query_ok(&raw, Some(section)) => {
                Entry::Link(Link::PrivacySection(id.to_owned(), section))
            }
            Some(_) => Entry::Unavailable,
            None => Entry::Nav,
        };
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "recruit"
        && parts[2] == slug
        && parts[3] == "candidate"
    {
        let id = parts[4];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        return match cand_section(parts[5]) {
            Some(section) if talent_query_ok(&raw, Some(section)) => {
                Entry::Link(Link::CandidateSection(id.to_owned(), section))
            }
            Some(_) => Entry::Unavailable,
            None => Entry::Nav,
        };
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "recruit"
        && parts[2] == slug
        && parts[3] == "handoff"
    {
        let id = parts[4];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        return match hand_section(parts[5]) {
            Some(section) if talent_query_ok(&raw, Some(section)) => {
                Entry::Link(Link::HandoffSection(id.to_owned(), section))
            }
            Some(_) => Entry::Unavailable,
            None => Entry::Nav,
        };
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "recruit" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    match parts[3] {
        "requisition" if req_query_ok(&raw, None) => Entry::Link(Link::Requisition(id.to_owned())),
        "application" if talent_query_ok(&raw, None) => Entry::Link(Link::Application(id.to_owned())),
        "candidate" if talent_query_ok(&raw, None) => Entry::Link(Link::Candidate(id.to_owned())),
        "privacy" if talent_query_ok(&raw, None) => Entry::Link(Link::Privacy(id.to_owned())),
        "handoff" if talent_query_ok(&raw, None) => Entry::Link(Link::Handoff(id.to_owned())),
        "requisition" | "application" | "candidate" | "privacy" | "handoff" => Entry::Unavailable,
        _ => Entry::Nav,
    }
}

fn talent_scope_ok(parts: &[&str]) -> bool {
    let parts = match parts.last() {
        Some(&"@record") => &parts[..parts.len() - 1],
        _ => parts,
    };
    let ok = |part: &str| part.trim() == part && part != "." && part != ".." && id_ok(part);
    match parts {
        [] => true,
        ["branches", id] => ok(id),
        ["departments", id] => ok(id),
        ["branches", branch, "departments", department] => ok(branch) && ok(department),
        _ => false,
    }
}

fn talent_scope_prefix(raw: Option<&str>, slug: &str) -> String {
    let Some(raw) = raw else {
        return String::new();
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || parts.get(2) != Some(&slug)
    {
        return String::new();
    }
    let Some(base) = parts
        .iter()
        .rposition(|part| *part == "people-organization")
        .filter(|org| *org >= 3)
    else {
        return String::new();
    };
    let scope = &parts[3..base];
    if !talent_scope_ok(scope) {
        return String::new();
    }
    let scope = match scope.last() {
        Some(&"@record") => &scope[..scope.len() - 1],
        _ => scope,
    };
    if scope.is_empty() {
        String::new()
    } else {
        format!("/{}", scope.join("/"))
    }
}

fn entry_for_holding(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let Some(base) = parts
        .iter()
        .rposition(|part| *part == "people-organization")
        .filter(|org| *org >= 3)
    else {
        return Entry::Nav;
    };
    if parts.get(base + 1) != Some(&"talent") {
        return Entry::Nav;
    }
    if !talent_scope_ok(&parts[3..base]) {
        return Entry::Unavailable;
    }
    let pane = base > 3 && parts[base - 1] == "@record";
    if parts.get(base + 2) == Some(&"records") {
        if parts[2] != slug {
            return Entry::Unavailable;
        }
        let is_req = parts.get(base + 3) == Some(&"talent_requisition");
        let is_cand = parts.get(base + 3) == Some(&"talent_candidate");
        if !is_req && !is_cand {
            return Entry::Nav;
        }
        if parts.len() <= base + 4 {
            return Entry::Nav;
        }
        let id = parts[base + 4];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        if is_cand {
            if parts.len() == base + 5 {
                return match crate::select::record_section_from_raw(raw, &["overview"]) {
                    Ok(Some(_)) => Entry::Link(if pane {
                        Link::CandidatePaneSection(id.to_owned(), "overview")
                    } else {
                        Link::CandidateSection(id.to_owned(), "overview")
                    }),
                    Ok(None) => Entry::Link(if pane {
                        Link::CandidatePaneSection(id.to_owned(), "overview")
                    } else {
                        Link::Candidate(id.to_owned())
                    }),
                    Err(()) => Entry::Unavailable,
                };
            }
            if parts.len() != base + 6 {
                return Entry::Unavailable;
            }
            let Some(section) = cand_section(parts[base + 5]) else {
                return Entry::Unavailable;
            };
            if !talent_query_ok(raw, Some(section)) {
                return Entry::Unavailable;
            }
            return Entry::Link(if pane {
                Link::CandidatePaneSection(id.to_owned(), section)
            } else {
                Link::CandidateSection(id.to_owned(), section)
            });
        }
        if parts.len() == base + 5 {
            return match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(Some(_)) => Entry::Link(if pane {
                    Link::RequisitionPaneSection(id.to_owned(), "overview")
                } else {
                    Link::RequisitionSection(id.to_owned(), "overview")
                }),
                Ok(None) => Entry::Link(if pane {
                    Link::RequisitionPaneSection(id.to_owned(), "overview")
                } else {
                    Link::Requisition(id.to_owned())
                }),
                Err(()) => Entry::Unavailable,
            };
        }
        if parts.len() != base + 6 {
            return Entry::Unavailable;
        }
        let Some(section) = req_section(parts[base + 5]) else {
            return Entry::Unavailable;
        };
        if !req_query_ok(raw, Some(section)) {
            return Entry::Unavailable;
        }
        return Entry::Link(if pane {
            Link::RequisitionPaneSection(id.to_owned(), section)
        } else {
            Link::RequisitionSection(id.to_owned(), section)
        });
    }
    if parts.get(base + 2) == Some(&"candidates") {
        if parts.len() == base + 3 {
            return if parts[2] != slug {
                Entry::Unavailable
            } else {
                Entry::Nav
            };
        }
        if pane || parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts.len() != base + 5 && parts.len() != base + 6 {
            return Entry::Unavailable;
        }
        let id = parts[base + 3];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        if parts[base + 4] != "privacy" {
            return Entry::Unavailable;
        }
        if parts.len() == base + 5 {
            return talent_query_ok(raw, None)
                .then_some(Entry::Link(Link::Privacy(id.to_owned())))
                .unwrap_or(Entry::Unavailable);
        }
        let Some(section) = priv_section(parts[base + 5]) else {
            return Entry::Unavailable;
        };
        return talent_query_ok(raw, Some(section))
            .then_some(Entry::Link(Link::PrivacySection(id.to_owned(), section)))
            .unwrap_or(Entry::Unavailable);
    }
    if parts.len() < base + 3 {
        return if parts[2] != slug {
            Entry::Unavailable
        } else {
            Entry::Nav
        };
    }
    if parts.len() == base + 3 {
        return match crate::select::record_section_from_raw(raw, &["overview"]) {
            Ok(Some(queried)) => {
                if parts[2] != slug {
                    return Entry::Unavailable;
                }
                let id = parts[base + 2];
                if id.trim() != id || !id_ok(id) || id.contains("..") {
                    return Entry::Unavailable;
                }
                match app_section(&queried) {
                    Some(section) if pane => {
                        Entry::Link(Link::PaneSection(id.to_owned(), section))
                    }
                    Some(section) => {
                        Entry::Link(Link::ApplicationSection(id.to_owned(), section))
                    }
                    None => Entry::Unavailable,
                }
            }
            Ok(None) => {
                if parts[2] != slug {
                    Entry::Unavailable
                } else if parts[base + 2] == "candidates" {
                    Entry::Nav
                } else {
                    let id = parts[base + 2];
                    if id.trim() != id || !id_ok(id) || id.contains("..") {
                        Entry::Unavailable
                    } else if pane {
                        Entry::Link(Link::PaneSection(id.to_owned(), "overview"))
                    } else {
                        Entry::Link(Link::Application(id.to_owned()))
                    }
                }
            }
            Err(()) => Entry::Unavailable,
        };
    }
    if parts.len() > base + 4 || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[base + 2];
    if id.trim() != id || !id_ok(id) || id.contains("..") {
        return Entry::Unavailable;
    }
    let Some(section) = app_section(parts[base + 3]) else {
        return Entry::Unavailable;
    };
    if !talent_query_ok(raw, Some(section)) {
        return Entry::Unavailable;
    }
    if pane {
        Entry::Link(Link::PaneSection(id.to_owned(), section))
    } else {
        Entry::Link(Link::ApplicationSection(id.to_owned(), section))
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
                Link::Requisition(_) | Link::RequisitionSection(..) | Link::RequisitionPaneSection(..) => {
                    Screen::Requisition
                }
                Link::Application(_) => Screen::Application,
                Link::ApplicationSection(_, _) => Screen::Application,
                Link::PaneSection(_, _) => Screen::Application,
                Link::Candidate(_) => Screen::Candidate,
                Link::CandidateSection(_, _) => Screen::Candidate,
                Link::CandidatePaneSection(_, _) => Screen::Candidate,
                Link::Privacy(_) | Link::PrivacySection(..) => Screen::Privacy,
                Link::Handoff(_) | Link::HandoffSection(..) => Screen::Handoff,
                Link::RoleChoice(_) => Screen::RoleChoice,
                Link::Launch(_) => Screen::Home,
            },
            Some(link.clone()),
        )),
    }
}

fn entry_id(entry: &Entry, want: impl Fn(&Link) -> bool) -> Option<String> {
    match entry {
        Entry::Link(link) if want(link) => Some(match link {
            Link::Requisition(id)
            | Link::RequisitionSection(id, _)
            | Link::RequisitionPaneSection(id, _)
            | Link::Application(id)
            | Link::ApplicationSection(id, _)
            | Link::PaneSection(id, _)
            | Link::Candidate(id)
            | Link::CandidateSection(id, _)
            | Link::CandidatePaneSection(id, _)
            | Link::Privacy(id)
            | Link::PrivacySection(id, _)
            | Link::Handoff(id)
            | Link::HandoffSection(id, _) => {
                id.clone()
            }
            Link::RoleChoice(_) | Link::Launch(_) => return None,
        }),
        _ => None,
    }
}

fn cand_open(entry: &Entry, synced: bool, picked: &Option<String>) -> Option<String> {
    let linked = entry_id(entry, |link| {
        matches!(
            link,
            Link::Candidate(_) | Link::CandidateSection(..) | Link::CandidatePaneSection(..)
        )
    });
    if synced {
        picked.clone().or(linked)
    } else {
        linked.or_else(|| picked.clone())
    }
}

fn cand_pane_is_open(
    entry: &Entry,
    synced: bool,
    open: &Option<String>,
    pane: &Option<String>,
) -> bool {
    let Some(id) = open else {
        return false;
    };
    pane.as_deref() == Some(id.as_str())
        || (!synced
            && entry_id(entry, |link| matches!(link, Link::CandidatePaneSection(..))).as_deref()
                == Some(id.as_str()))
}

fn req_open(entry: &Entry, synced: bool, picked: &Option<String>) -> Option<String> {
    let linked = entry_id(entry, |link| {
        matches!(
            link,
            Link::Requisition(_) | Link::RequisitionSection(..) | Link::RequisitionPaneSection(..)
        )
    });
    if synced {
        picked.clone().or(linked)
    } else {
        linked.or_else(|| picked.clone())
    }
}

fn req_pane_is_open(
    entry: &Entry,
    synced: bool,
    open: &Option<String>,
    pane: &Option<String>,
) -> bool {
    let Some(id) = open else {
        return false;
    };
    pane.as_deref() == Some(id.as_str())
        || (!synced
            && entry_id(entry, |link| matches!(link, Link::RequisitionPaneSection(..)))
                .as_deref()
                == Some(id.as_str()))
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
        if let Some(route) = crate::select::setting("ERPX_RECRUIT_ROUTE") {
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
            let hex = |byte: u8| -> Option<u8> {
                match byte {
                    b'0'..=b'9' => Some(byte - b'0'),
                    b'a'..=b'f' => Some(byte - b'a' + 10),
                    b'A'..=b'F' => Some(byte - b'A' + 10),
                    _ => None,
                }
            };
            match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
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
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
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

fn stamp(key: &mut String, value: &str) {
    key.push_str(&value.len().to_string());
    key.push(':');
    key.push_str(value);
    key.push('|');
}

fn view_key(
    screen: Screen,
    slug: &str,
    context: &erpx_client::Context,
    id: Option<&str>,
) -> String {
    let mut key = String::new();
    stamp(&mut key, screen.key());
    stamp(&mut key, slug);
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    stamp(&mut key, context.branch().unwrap_or_default());
    stamp(&mut key, context.department().unwrap_or_default());
    stamp(&mut key, id.unwrap_or_default());
    key
}

fn port_key(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> String {
    fn push_opt(out: &mut String, value: Option<&str>) {
        match value {
            Some(value) => stamp(out, value),
            None => out.push_str("-|"),
        }
    }
    let mut key = String::new();
    stamp(&mut key, base);
    stamp(&mut key, slug);
    stamp(&mut key, &headers.len().to_string());
    for (name, value) in headers {
        stamp(&mut key, name);
        stamp(&mut key, value);
    }
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    push_opt(&mut key, context.branch());
    push_opt(&mut key, context.department());
    push_opt(&mut key, context.module());
    push_opt(&mut key, context.destination());
    push_opt(&mut key, context.proof());
    push_opt(&mut key, user);
    key
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_RECRUIT_REQUISITION_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/recruit/{slug}/requisition/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_RECRUIT_APPLICATION_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/recruit/{slug}/application/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_RECRUIT_CANDIDATE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/recruit/{slug}/candidate/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_RECRUIT_HANDOFF_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/recruit/{slug}/handoff/{id}"));
    }
    crate::select::setting("ERPX_RECRUIT_PRIVACY_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/recruit/{slug}/privacy/{id}"))
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "rec-root",
            section { class: "rec-card", aria_label: "{title}",
                h2 { class: "rec-h2", "{title}" }
                input {
                    class: "rec-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} ID",
                    aria_label: "{title} ID",
                    oninput: move |evt| text.set(evt.value()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            if let Some(query) = clean_id(&text.read()) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "rec-btn rec-btn-ghost",
                    type: "button",
                    disabled: !id_ok(&value),
                    onclick: move |_| {
                        if let Some(query) = clean_id(&text.read()) {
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
    RecruitHome(port.0, slug)
}

#[component]
fn ReqsView(port: Port, slug: String) -> Element {
    RequisitionList(port.0, slug)
}

#[component]
fn ReqView(port: Port, slug: String, id: String) -> Element {
    RequisitionRecord(port.0, slug, id)
}

#[component]
fn ReqSectionView(port: Port, slug: String, id: String, section: String) -> Element {
    RequisitionRecordSection(port.0, slug, id, section)
}

#[component]
fn ReqPaneView(port: Port, slug: String, id: String, section: String) -> Element {
    RequisitionRecordPaneSection(port.0, slug, id, section)
}

#[component]
fn PipelineView(port: Port, slug: String) -> Element {
    CandidatePipeline(port.0, slug)
}

#[component]
fn AppsView(port: Port, slug: String) -> Element {
    ApplicationList(port.0, slug)
}

#[component]
fn AppView(port: Port, slug: String, id: String) -> Element {
    ApplicationRecord(port.0, slug, id)
}

#[component]
fn AppSectionView(port: Port, slug: String, id: String, section: String) -> Element {
    ApplicationRecordSection(port.0, slug, id, section)
}

#[component]
fn AppPaneView(port: Port, slug: String, id: String, section: String) -> Element {
    ApplicationRecordPaneSection(port.0, slug, id, section)
}

#[component]
fn CandidateView(port: Port, slug: String, id: String) -> Element {
    CandidateRecord(port.0, slug, id)
}

#[component]
fn CandidateSectionView(port: Port, slug: String, id: String, section: String) -> Element {
    CandidateRecordSection(port.0, slug, id, section)
}

#[component]
fn CandidatePaneView(port: Port, slug: String, id: String, section: String) -> Element {
    CandidateRecordPaneSection(port.0, slug, id, section)
}

#[component]
fn PrivacyView(port: Port, slug: String, candidate_id: String) -> Element {
    CandidatePrivacyRecord(port.0, slug, candidate_id)
}

#[component]
fn PrivacySectionView(port: Port, slug: String, candidate_id: String, section: String) -> Element {
    CandidatePrivacyRecordSection(port.0, slug, candidate_id, section)
}

#[component]
fn HandoffsView(port: Port, slug: String) -> Element {
    HireHandoffQueue(port.0, slug)
}

#[component]
fn HandoffView(port: Port, slug: String, id: String) -> Element {
    HireHandoffRecord(port.0, slug, id)
}

#[component]
fn HandoffSectionView(port: Port, slug: String, id: String, section: String) -> Element {
    HireHandoffRecordSection(port.0, slug, id, section)
}

fn role_row_key(company: &str, option: &RoleOption) -> String {
    format!(
        "{company}\u{1f}{}\u{1f}{}\u{1f}{}",
        option.id, option.version, option.href
    )
}

fn role_choice_key(slug: &str, context: &erpx_client::Context, role: &RoleEntry) -> String {
    let id = format!("{}\u{1f}{}\u{1f}{}", role.company, role.next, role.changed);
    view_key(Screen::RoleChoice, slug, context, Some(&id))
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
        div { class: "rec-root",
            section { class: "rec-card", aria_label: "Choose a work role",
                h2 { class: "rec-h2", "Choose a work role" }
                p { class: "rec-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "rec-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "rec-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "rec-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "rec-muted", role: "alert", "{error}" }
                        button {
                            class: "rec-btn rec-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "rec-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}",
                                strong { "{option.label}" }
                                button {
                                    class: "rec-btn rec-btn-ghost",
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
                        a { class: "rec-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "rec-btn",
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

fn sign_in_required() -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    let raw = return_to();
    let next = login_next(raw.as_deref());
    let expired = login_expired(raw.as_deref());
    match front {
        Some(port) => rsx! {
            div { class: "rec-root",
                style { "{FRONT_CSS}" }
                erpx_ui::Login {
                    port: port,
                    next: next,
                    forgot_href: None,
                    verify_href: None,
                    session_expired: expired,
                }
            }
        },
        None => rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                section { class: "rec-card", aria_label: "Recruit sign in required",
                    h2 { class: "rec-h2", "Sign in required" }
                    p { class: "rec-muted", "Sign in and choose a company workspace to open Recruit." }
                }
            }
        },
    }
}

#[component]
pub fn RecruitStandalone() -> Element {
    rsx! {
        RecruitRoot {
            RecruitBody {}
        }
    }
}

#[component]
fn RecruitBody() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("RECRUIT");
    let fallback = match crate::select::context_checked("RECRUIT") {
        Ok(context) => context,
        Err(problem) => {
            let problem = problem.to_string();
            return rsx! {
                div { class: "rec-root",
                    style { "{CSS}" }
                    section { class: "rec-card", aria_label: "Recruit configuration unavailable",
                        h2 { class: "rec-h2", "Configuration unavailable" }
                        p { class: "rec-muted", "Recruit configuration is incomplete or invalid ({problem}). Fix the configuration and reopen Recruit." }
                    }
                }
            };
        }
    };
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required();
    }
    let Some(slug) = holding_slug(&stand.slug, raw.as_deref()) else {
        return rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                section { class: "rec-card", aria_label: "Recruit workspace unavailable",
                    h2 { class: "rec-h2", "Workspace unavailable" }
                    p { class: "rec-muted", "No holding workspace could be identified for Recruit. Open Recruit from a holding workspace link and sign in there." }
                }
            }
        };
    };
    let mut stand = stand;
    stand.slug = slug.clone();
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let live_won = held_context.is_some();
    let context = match crate::select::resolve_context(held_context, fallback, denied) {
        Ok(context) => context,
        Err(()) => return sign_in_required(),
    };
    let Gate::Open(context) = gate(context) else {
        return sign_in_required();
    };
    let key_context = context.clone();
    let port_user = held_user.filter(|_| live_won);
    let key = port_key(&stand.base, &slug, &stand.headers, &context, port_user.as_deref());
    let role_company = context.company().to_owned();
    let mut port_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn RecruitPort>>, None::<Arc<dyn RolePort>>)
    });
    let current = port_memo.read().clone();
    if current.0 != key || current.1.is_none() || current.2.is_none() {
        let mut http = HttpRecruitPort::new(
            stand.base.clone(),
            slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context)
        .with_document_transport(recruit_bytes(stand.base.clone(), slug.clone()));
        if let Some(user_id) = port_user.clone() {
            http = http.with_context_user(user_id);
        }
        let built: Arc<dyn RecruitPort> = Arc::new(http);
        let role_http = HttpRolePort::new(
            stand.base.clone(),
            slug.clone(),
            stand.headers.clone(),
            role_company.clone(),
            erpx_ui::live_transport(),
        );
        port_memo.set((
            key.clone(),
            Some(built),
            Some(Arc::new(role_http) as Arc<dyn RolePort>),
        ));
    }
    let port: Arc<dyn RecruitPort> = port_memo
        .read()
        .clone()
        .1
        .expect("memoized recruit port");
    let role_port: Arc<dyn RolePort> = port_memo
        .read()
        .clone()
        .2
        .expect("memoized role port");
    let entry = continued_entry(&slug, entry_for(&slug, raw.clone()), &role_company);
    let linked_screen = match &entry {
        Entry::Link(Link::Requisition(_))
        | Entry::Link(Link::RequisitionSection(..))
        | Entry::Link(Link::RequisitionPaneSection(..)) => Screen::Requisition,
        Entry::Link(Link::Application(_)) => Screen::Application,
        Entry::Link(Link::ApplicationSection(_, _)) => Screen::Application,
        Entry::Link(Link::PaneSection(_, _)) => Screen::Application,
        Entry::Link(Link::Candidate(_)) => Screen::Candidate,
        Entry::Link(Link::CandidateSection(_, _)) => Screen::Candidate,
        Entry::Link(Link::CandidatePaneSection(_, _)) => Screen::Candidate,
        Entry::Link(Link::Privacy(_)) => Screen::Privacy,
        Entry::Link(Link::PrivacySection(..)) => Screen::Privacy,
        Entry::Link(Link::Handoff(_)) | Entry::Link(Link::HandoffSection(..)) => {
            Screen::Handoff
        }
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Link(Link::Launch(_)) => Screen::Home,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let linked_req = entry_id(&entry, |link| {
        matches!(
            link,
            Link::Requisition(_) | Link::RequisitionSection(..) | Link::RequisitionPaneSection(..)
        )
    });
    let linked_app = entry_id(&entry, |link| {
        matches!(
            link,
            Link::Application(_) | Link::ApplicationSection(..) | Link::PaneSection(..)
        )
    });
    let linked_cand = entry_id(&entry, |link| {
        matches!(
            link,
            Link::Candidate(_) | Link::CandidateSection(..) | Link::CandidatePaneSection(..)
        )
    });
    let linked_priv = entry_id(&entry, |link| {
        matches!(link, Link::Privacy(_) | Link::PrivacySection(..))
    });
    let linked_hand = entry_id(
        &entry,
        |link| matches!(link, Link::Handoff(_) | Link::HandoffSection(..)),
    );
    let linked_req_pane = entry_id(&entry, |link| {
        matches!(link, Link::RequisitionPaneSection(..))
    });
    let linked_app_pane = entry_id(&entry, |link| matches!(link, Link::PaneSection(..)));
    let linked_cand_pane = entry_id(&entry, |link| {
        matches!(link, Link::CandidatePaneSection(..))
    });
    let mut screen = use_signal(|| linked_screen);
    let mut req_text = use_signal(|| linked_req.clone().unwrap_or_default());
    let mut req_id = use_signal(|| linked_req.clone());
    let mut app_text = use_signal(|| linked_app.clone().unwrap_or_default());
    let mut app_id = use_signal(|| linked_app.clone());
    let mut cand_text = use_signal(|| linked_cand.clone().unwrap_or_default());
    let mut cand_id = use_signal(|| linked_cand.clone());
    let mut priv_text = use_signal(|| linked_priv.clone().unwrap_or_default());
    let mut priv_id = use_signal(|| linked_priv.clone());
    let mut hand_text = use_signal(|| linked_hand.clone().unwrap_or_default());
    let mut hand_id = use_signal(|| linked_hand.clone());
    let mut req_pane = use_signal(|| linked_req_pane.clone());
    let mut app_pane = use_signal(|| linked_app_pane.clone());
    let mut cand_pane = use_signal(|| linked_cand_pane.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if effect_entry == Entry::Unavailable {
                req_text.set(String::new());
                req_id.set(None);
                cand_text.set(String::new());
                cand_id.set(None);
                req_pane.set(None);
                cand_pane.set(None);
            }
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                req_pane.set(None);
                app_pane.set(None);
                cand_pane.set(None);
                match link {
                    Some(Link::Requisition(id)) | Some(Link::RequisitionSection(id, _)) => {
                        req_text.set(id.clone());
                        req_id.set(Some(id));
                        req_pane.set(None);
                    }
                    Some(Link::RequisitionPaneSection(id, _)) => {
                        req_text.set(id.clone());
                        req_id.set(Some(id.clone()));
                        req_pane.set(Some(id));
                    }
                    Some(Link::Application(id)) | Some(Link::ApplicationSection(id, _)) => {
                        app_text.set(id.clone());
                        app_id.set(Some(id));
                        app_pane.set(None);
                    }
                    Some(Link::PaneSection(id, _)) => {
                        app_text.set(id.clone());
                        app_id.set(Some(id.clone()));
                        app_pane.set(Some(id));
                    }
                    Some(Link::Candidate(id)) | Some(Link::CandidateSection(id, _)) => {
                        cand_text.set(id.clone());
                        cand_id.set(Some(id));
                        cand_pane.set(None);
                    }
                    Some(Link::CandidatePaneSection(id, _)) => {
                        cand_text.set(id.clone());
                        cand_id.set(Some(id.clone()));
                        cand_pane.set(Some(id));
                    }
                    Some(Link::Privacy(id)) | Some(Link::PrivacySection(id, _)) => {
                        priv_text.set(id.clone());
                        priv_id.set(Some(id));
                        req_pane.set(None);
                        app_pane.set(None);
                        cand_pane.set(None);
                    }
                    Some(Link::Handoff(id)) | Some(Link::HandoffSection(id, _)) => {
                        hand_text.set(id.clone());
                        hand_id.set(Some(id));
                        req_pane.set(None);
                        app_pane.set(None);
                        cand_pane.set(None);
                    }
                    Some(Link::RoleChoice(_)) | Some(Link::Launch(_)) => {}
                    None => {
                        req_pane.set(None);
                        app_pane.set(None);
                        cand_pane.set(None);
                    }
                }
            }
        }
    });
    let active = *screen.read();
    let open_app = app_id.read().clone();
    let synced = seen_entry.read().clone() == entry;
    let open_req = req_open(&entry, synced, &req_id.read().clone());
    let open_cand = cand_open(&entry, synced, &cand_id.read().clone());
    let open_priv = priv_id.read().clone();
    let open_hand = hand_id.read().clone();
    let open_req_pane = req_pane.read().clone();
    let req_pane_open = req_pane_is_open(&entry, synced, &open_req, &open_req_pane);
    let open_app_pane = app_pane.read().clone();
    let app_pane_open = open_app_pane.is_some() && open_app_pane == open_app;
    let open_cand_pane = cand_pane.read().clone();
    let cand_pane_open = cand_pane_is_open(&entry, synced, &open_cand, &open_cand_pane);
    let pane_scope = talent_scope_prefix(raw.as_deref(), &slug);
    let req_pane_return = match &entry {
        Entry::Link(Link::RequisitionPaneSection(_, _)) => {
            let list = format!(
                "/holdings/{slug}{pane_scope}/people-organization/talent/records/talent_requisition"
            );
            erpx_ui::safe_nav_href(&list).then_some(list)
        }
        _ => None,
    };
    let req_pane_full = match &entry {
        Entry::Link(Link::RequisitionPaneSection(id, section)) => {
            let full = format!(
                "/holdings/{slug}{pane_scope}/people-organization/talent/records/talent_requisition/{id}/{section}"
            );
            erpx_ui::safe_nav_href(&full).then_some(full)
        }
        _ => None,
    };
    let app_pane_return = match &entry {
        Entry::Link(Link::PaneSection(_, _)) => {
            let list = format!("/holdings/{slug}{pane_scope}/people-organization/talent");
            erpx_ui::safe_nav_href(&list).then_some(list)
        }
        _ => None,
    };
    let app_pane_full = match &entry {
        Entry::Link(Link::PaneSection(id, section)) => {
            let full =
                format!("/holdings/{slug}{pane_scope}/people-organization/talent/{id}/{section}");
            erpx_ui::safe_nav_href(&full).then_some(full)
        }
        _ => None,
    };
    let cand_pane_return = match &entry {
        Entry::Link(Link::CandidatePaneSection(_, _)) => {
            let list = format!(
                "/holdings/{slug}{pane_scope}/people-organization/talent/records/talent_candidate"
            );
            erpx_ui::safe_nav_href(&list).then_some(list)
        }
        _ => None,
    };
    let cand_pane_full = match &entry {
        Entry::Link(Link::CandidatePaneSection(id, section)) => {
            let full = format!(
                "/holdings/{slug}{pane_scope}/people-organization/talent/records/talent_candidate/{id}/{section}"
            );
            erpx_ui::safe_nav_href(&full).then_some(full)
        }
        _ => None,
    };
    let view = Port(port.clone());
    let candidate_record_key =
        view_key(Screen::Candidate, &slug, &key_context, open_cand.as_deref());
    let privacy_record_key =
        view_key(Screen::Privacy, &slug, &key_context, open_priv.as_deref());
    let handoff_record_key =
        view_key(Screen::Handoff, &slug, &key_context, open_hand.as_deref());
    let application_record_key =
        view_key(Screen::Application, &slug, &key_context, open_app.as_deref());
    let requisition_record_key =
        view_key(Screen::Requisition, &slug, &key_context, open_req.as_deref());
    let home_key = view_key(Screen::Home, &slug, &key_context, None);
    let requisitions_key = view_key(Screen::Requisitions, &slug, &key_context, None);
    let pipeline_key = view_key(Screen::Pipeline, &slug, &key_context, None);
    let applications_key = view_key(Screen::Applications, &slug, &key_context, None);
    let handoffs_key = view_key(Screen::Handoffs, &slug, &key_context, None);
    let app_link = match &entry {
        Entry::Link(Link::ApplicationSection(id, section))
            if open_app.as_deref() == Some(id.as_str()) =>
        {
            Some((*section, false))
        }
        Entry::Link(Link::PaneSection(id, section))
            if open_app.as_deref() == Some(id.as_str()) =>
        {
            Some((*section, true))
        }
        _ => None,
    };
    let req_link = match &entry {
        Entry::Link(Link::RequisitionSection(id, section))
            if open_req.as_deref() == Some(id.as_str()) =>
        {
            Some((*section, false))
        }
        Entry::Link(Link::RequisitionPaneSection(id, section))
            if open_req.as_deref() == Some(id.as_str()) =>
        {
            Some((*section, true))
        }
        _ => None,
    };
    let cand_link = match &entry {
        Entry::Link(Link::CandidateSection(id, section))
            if open_cand.as_deref() == Some(id.as_str()) =>
        {
            Some((*section, false))
        }
        Entry::Link(Link::CandidatePaneSection(id, section))
            if open_cand.as_deref() == Some(id.as_str()) =>
        {
            Some((*section, true))
        }
        _ => None,
    };
    let priv_link = match &entry {
        Entry::Link(Link::PrivacySection(id, section))
            if open_priv.as_deref() == Some(id.as_str()) =>
        {
            Some(*section)
        }
        _ => None,
    };
    let hand_link = match &entry {
        Entry::Link(Link::HandoffSection(id, section))
            if open_hand.as_deref() == Some(id.as_str()) =>
        {
            Some(*section)
        }
        _ => None,
    };
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                section { class: "rec-card", aria_label: "Recruit record link unavailable",
                    h2 { class: "rec-h2", "Record link unavailable" }
                    p { class: "rec-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{home_key}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Requisitions => rsx! {
            div { key: "{requisitions_key}",
                ReqsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Requisition => rsx! {
            if !req_pane_open {
                { lookup("Requisition", "Open requisition", req_text, req_id) }
            }
            if let Some(id) = &open_req {
                match req_link {
                    Some((section, false)) => rsx! {
                        div { key: "{requisition_record_key}-{section}",
                            ReqSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                        }
                    },
                    Some((section, true)) => rsx! {
                        if req_pane_open {
                            div { key: "rec-req-pane-list-{requisition_record_key}",
                                ReqsView { port: view.clone(), slug: slug.clone() }
                            }
                            div {
                                class: "fx-backdrop",
                                aria_hidden: "true",
                                onclick: move |_| {
                                    req_pane.set(None);
                                    screen.set(Screen::Requisitions);
                                },
                            }
                            aside {
                                class: "fx-drawer",
                                role: "dialog",
                                aria_modal: "true",
                                aria_label: "Requisition",
                                onkeydown: move |evt| {
                                    if evt.key() == Key::Named(NamedKey::Escape) {
                                        req_pane.set(None);
                                        screen.set(Screen::Requisitions);
                                    }
                                },
                                div { class: "fx-drawer-head",
                                    h2 { class: "fx-h2", "Requisition" }
                                    button {
                                        class: "fx-close",
                                        r#type: "button",
                                        aria_label: "Close requisition",
                                        onclick: move |_| {
                                            req_pane.set(None);
                                            screen.set(Screen::Requisitions);
                                        },
                                        "×"
                                    }
                                }
                                div { class: "fx-drawer-body",
                                    div { key: "{requisition_record_key}-pane-{section}",
                                        ReqPaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                                    }
                                }
                                div { class: "fx-drawer-foot",
                                    if let Some(href) = &req_pane_return {
                                        a {
                                            class: "fx-btn fx-btn-ghost",
                                            href: "{href}",
                                            "Back to requisitions"
                                        }
                                    }
                                    if let Some(href) = &req_pane_full {
                                        a {
                                            class: "fx-btn fx-btn-ghost",
                                            href: "{href}",
                                            "Open full page"
                                        }
                                    }
                                    button {
                                        class: "fx-btn fx-btn-ghost",
                                        r#type: "button",
                                        onclick: move |_| {
                                            req_pane.set(None);
                                            screen.set(Screen::Requisitions);
                                        },
                                        "Close"
                                    }
                                }
                            }
                        }
                        if !req_pane_open {
                            div { key: "{requisition_record_key}-pane-{section}",
                                ReqPaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                            }
                        }
                    },
                    None => rsx! {
                        div { key: "{requisition_record_key}",
                            ReqView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                }
            }
        },
        Screen::Pipeline => rsx! {
            div { key: "{pipeline_key}",
                PipelineView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Applications => rsx! {
            div { key: "{applications_key}",
                AppsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Application => rsx! {
            if !app_pane_open {
                { lookup("Application", "Open application", app_text, app_id) }
            }
            if let Some(id) = &open_app {
                match app_link {
                    Some((section, false)) => rsx! {
                        div { key: "{application_record_key}-{section}",
                            AppSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                        }
                    },
                    Some((section, true)) => rsx! {
                        if app_pane_open {
                            div { key: "rec-app-pane-list-{application_record_key}",
                                AppsView { port: view.clone(), slug: slug.clone() }
                            }
                            div {
                                class: "fx-backdrop",
                                aria_hidden: "true",
                                onclick: move |_| {
                                    app_pane.set(None);
                                    screen.set(Screen::Applications);
                                },
                            }
                            aside {
                                class: "fx-drawer",
                                role: "dialog",
                                aria_modal: "true",
                                aria_label: "Application",
                                onkeydown: move |evt| {
                                    if evt.key() == Key::Named(NamedKey::Escape) {
                                        app_pane.set(None);
                                        screen.set(Screen::Applications);
                                    }
                                },
                                div { class: "fx-drawer-head",
                                    h2 { class: "fx-h2", "Application" }
                                    button {
                                        class: "fx-close",
                                        r#type: "button",
                                        aria_label: "Close application",
                                        onclick: move |_| {
                                            app_pane.set(None);
                                            screen.set(Screen::Applications);
                                        },
                                        "×"
                                    }
                                }
                                div { class: "fx-drawer-body",
                                    div { key: "{application_record_key}-pane-{section}",
                                        AppPaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                                    }
                                }
                                div { class: "fx-drawer-foot",
                                    if let Some(href) = &app_pane_return {
                                        a {
                                            class: "fx-btn fx-btn-ghost",
                                            href: "{href}",
                                            "Back to applications"
                                        }
                                    }
                                    if let Some(href) = &app_pane_full {
                                        a {
                                            class: "fx-btn fx-btn-ghost",
                                            href: "{href}",
                                            "Open full page"
                                        }
                                    }
                                    button {
                                        class: "fx-btn fx-btn-ghost",
                                        r#type: "button",
                                        onclick: move |_| {
                                            app_pane.set(None);
                                            screen.set(Screen::Applications);
                                        },
                                        "Close"
                                    }
                                }
                            }
                        }
                        if !app_pane_open {
                            div { key: "{application_record_key}-pane-{section}",
                                AppPaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                            }
                        }
                    },
                    None => rsx! {
                        div { key: "{application_record_key}",
                            AppView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                }
            }
        },
        Screen::Candidate => rsx! {
            if !cand_pane_open {
                { lookup("Candidate", "Open candidate", cand_text, cand_id) }
            }
            if let Some(id) = &open_cand {
                match cand_link {
                    Some((section, false)) => rsx! {
                        div { key: "{candidate_record_key}-{section}",
                            CandidateSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                        }
                    },
                    Some((section, true)) => rsx! {
                        if cand_pane_open {
                            div { key: "rec-cand-pane-list-{candidate_record_key}",
                                PipelineView { port: view.clone(), slug: slug.clone() }
                            }
                            div {
                                class: "fx-backdrop",
                                aria_hidden: "true",
                                onclick: move |_| {
                                    cand_pane.set(None);
                                    screen.set(Screen::Pipeline);
                                },
                            }
                            aside {
                                class: "fx-drawer",
                                role: "dialog",
                                aria_modal: "true",
                                aria_label: "Candidate",
                                onkeydown: move |evt| {
                                    if evt.key() == Key::Named(NamedKey::Escape) {
                                        cand_pane.set(None);
                                        screen.set(Screen::Pipeline);
                                    }
                                },
                                div { class: "fx-drawer-head",
                                    h2 { class: "fx-h2", "Candidate" }
                                    button {
                                        class: "fx-close",
                                        r#type: "button",
                                        aria_label: "Close candidate",
                                        onclick: move |_| {
                                            cand_pane.set(None);
                                            screen.set(Screen::Pipeline);
                                        },
                                        "×"
                                    }
                                }
                                div { class: "fx-drawer-body",
                                    div { key: "{candidate_record_key}-pane-{section}",
                                        CandidatePaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                                    }
                                }
                                div { class: "fx-drawer-foot",
                                    if let Some(href) = &cand_pane_return {
                                        a {
                                            class: "fx-btn fx-btn-ghost",
                                            href: "{href}",
                                            "Back to candidate pipeline"
                                        }
                                    }
                                    if let Some(href) = &cand_pane_full {
                                        a {
                                            class: "fx-btn fx-btn-ghost",
                                            href: "{href}",
                                            "Open full page"
                                        }
                                    }
                                    button {
                                        class: "fx-btn fx-btn-ghost",
                                        r#type: "button",
                                        onclick: move |_| {
                                            cand_pane.set(None);
                                            screen.set(Screen::Pipeline);
                                        },
                                        "Close"
                                    }
                                }
                            }
                        }
                        if !cand_pane_open {
                            div { key: "{candidate_record_key}-pane-{section}",
                                CandidatePaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                            }
                        }
                    },
                    None => rsx! {
                        div { key: "{candidate_record_key}",
                            CandidateView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                }
            }
        },
        Screen::Privacy => rsx! {
            { lookup("Candidate", "Open candidate privacy", priv_text, priv_id) }
            if let Some(id) = &open_priv {
                match priv_link {
                    Some(section) => rsx! {
                        div { key: "{privacy_record_key}-{section}",
                            PrivacySectionView { port: view.clone(), slug: slug.clone(), candidate_id: id.clone(), section: section.to_owned() }
                        }
                    },
                    None => rsx! {
                        div { key: "{privacy_record_key}",
                            PrivacyView { port: view.clone(), slug: slug.clone(), candidate_id: id.clone() }
                        }
                    },
                }
            }
        },
        Screen::Handoffs => rsx! {
            div { key: "{handoffs_key}",
                HandoffsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Handoff => rsx! {
            { lookup("Hire handoff", "Open hire handoff", hand_text, hand_id) }
            if let Some(id) = &open_hand {
                match hand_link {
                    Some(section) => rsx! {
                        div { key: "{handoff_record_key}-{section}",
                            HandoffSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                        }
                    },
                    None => rsx! {
                        div { key: "{handoff_record_key}",
                            HandoffView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                }
            }
        },
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == role_company => rsx! {
                    div { key: "{role_choice_key(&slug, &key_context, role)}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        section { class: "rec-card", aria_label: "Recruit work role link unavailable",
                            h2 { class: "rec-h2", "Work role link unavailable" }
                            p { class: "rec-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
    };
    rsx! {
        style { "{FRONT_CSS}" }
        style { "{CSS}" }
        nav { aria_label: "Recruit screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "rec-btn" } else { "rec-btn rec-btn-ghost" },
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
        Entry, Gate, Link, Screen, app_section, cand_open, cand_pane_is_open, cand_section, clean_id,
        continued_entry, entry_for, follow, gate, hand_section,
        holding_slug, id_ok, login_expired, login_next, login_path, path_slug, port_key, priv_section,
        query_param, recruit_bytes, recruit_upload_ok, req_open, req_pane_is_open, req_section,
        role_choice_key,
        role_row_key,
        slug_ok, talent_scope_prefix, view_key,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 10);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("req-1"));
        assert!(id_ok("  req-1  "));
        assert!(id_ok("cand:2026.01_1"));
        assert!(id_ok(&"x".repeat(180)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("req\n1"));
        assert!(!id_ok("req 1"));
        assert!(!id_ok("req/1"));
        assert!(!id_ok("."));
        assert!(!id_ok(".."));
        assert!(!id_ok("a..b"));
        assert!(!id_ok(&"x".repeat(181)));
        assert_eq!(clean_id("  req-1  ").as_deref(), Some("req-1"));
        assert_eq!(clean_id("."), None);
        assert_eq!(clean_id(".."), None);
        assert_eq!(clean_id("a..b"), None);
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("req 1"), None);
        assert_eq!(clean_id(&"x".repeat(181)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/requisition/req-1".to_owned())),
            Entry::Link(Link::Requisition("req-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/application/app-1".to_owned())),
            Entry::Link(Link::Application("app-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/candidate/cand-1".to_owned())),
            Entry::Link(Link::Candidate("cand-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/privacy/cand-1".to_owned())),
            Entry::Link(Link::Privacy("cand-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/handoff/hand-1".to_owned())),
            Entry::Link(Link::Handoff("hand-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/recruit/acme/application/app-1?tab=offer".to_owned())
            ),
            Entry::Link(Link::Application("app-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/recruit/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_falls_to_nav_on_foreign_or_unknown_links_and_fails_closed_on_bad_ids() {
        assert_eq!(
            entry_for("acme", Some("/recruit/other/requisition/req-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/requisition/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/requisition".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/bogus/req-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/recruit//acme/requisition/req-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/candidate/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/recruit/acme/application/{}", "x".repeat(181)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/application/a..b".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn same_window_navigation_follows_the_new_entry() {
        let first = entry_for("acme", Some("/recruit/acme/requisition/req-1".to_owned()));
        let second = entry_for(
            "acme",
            Some("/recruit/acme/application/app-1?tab=offer".to_owned()),
        );
        assert_eq!(
            follow(&first, &second),
            Some((Screen::Application, Some(Link::Application("app-1".to_owned()))))
        );
        let next_req = entry_for("acme", Some("/recruit/acme/requisition/req-2".to_owned()));
        assert_eq!(
            follow(&first, &next_req),
            Some((Screen::Requisition, Some(Link::Requisition("req-2".to_owned()))))
        );
        let privacy = entry_for("acme", Some("/recruit/acme/privacy/cand-1".to_owned()));
        assert_eq!(
            follow(&second, &privacy),
            Some((Screen::Privacy, Some(Link::Privacy("cand-1".to_owned()))))
        );
        let handoff = entry_for("acme", Some("/recruit/acme/handoff/hand-1".to_owned()));
        assert_eq!(
            follow(&second, &handoff),
            Some((Screen::Handoff, Some(Link::Handoff("hand-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/recruit/acme".to_owned()));
        assert_eq!(follow(&handoff, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&second, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/recruit/other/requisition/req-1".to_owned()));
        assert_eq!(foreign, Entry::Nav);
        assert_eq!(follow(&first, &foreign), Some((Screen::Home, None)));
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Requisition, Some(Link::Requisition("req-1".to_owned()))))
        );
    }

    #[test]
    fn gate_requires_a_live_context_and_open_carries_every_stamp() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
        assert_eq!(open.branch(), Some("main"));
        assert_eq!(open.department(), Some("ops"));
    }

    #[test]
    fn login_alias_is_exact_and_reaches_the_form_without_a_scope() {
        assert!(login_path(Some("/login")));
        assert!(login_path(Some("/login?reason=sign_in")));
        assert!(login_path(Some("/login?next=%2Frecruit%2Fother%2Frequisition%2Freq-1#top")));
        assert!(!login_path(Some("/login/")));
        assert!(!login_path(Some("/loginx")));
        assert!(!login_path(Some("/LOGIN")));
        assert!(!login_path(Some("/recruit/acme")));
        assert!(!login_path(None));
        assert_eq!(holding_slug("", Some("/login")), None);
        assert_eq!(holding_slug("ACME", Some("/login")), None);
    }

    #[test]
    fn login_alias_unwraps_next_and_marks_session_expired() {
        let signed_in =
            "/login?reason=sign_in&next=%2Frecruit%2Facme%2Frequisition%2Freq-1";
        assert_eq!(
            login_next(Some(signed_in)).as_deref(),
            Some("/recruit/acme/requisition/req-1")
        );
        assert_eq!(login_expired(Some(signed_in)), Some(true));
        assert_eq!(
            login_next(Some("/login?next=%2Frecruit%2Facme&reason=sign_in")).as_deref(),
            Some("/recruit/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Frecruit%2Facme#top")).as_deref(),
            Some("/recruit/acme")
        );
        assert_eq!(
            login_next(Some("/login?n%65xt=%2Frecruit%2Facme")).as_deref(),
            Some("/recruit/acme")
        );
        assert_eq!(
            query_param("/login?next=%2Frecruit%2Facme%23top", "next").as_deref(),
            Some("/recruit/acme#top")
        );
        assert_eq!(
            login_next(Some("/recruit/acme/requisition/req-1")).as_deref(),
            Some("/recruit/acme/requisition/req-1")
        );
        assert_eq!(login_expired(Some("/recruit/acme?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login")), None);
        assert_eq!(login_next(Some("/login?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login?next=")), None);
        assert_eq!(login_next(Some("/login#next=%2Frecruit%2Facme")), None);
        assert_eq!(
            login_next(Some("/login?next=%2Frecruit%2Facme&next=%2Flogin")),
            None
        );
        assert_eq!(
            login_expired(Some("/login?reason=sign_in&reason=other&next=%2Frecruit%2Facme")),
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
    }

    #[test]
    fn return_path_accepts_recruit_paths_and_rejects_open_redirects() {
        assert!(erpx_ui::valid_return_path("/"));
        assert!(erpx_ui::valid_return_path("/recruit/acme"));
        assert!(erpx_ui::valid_return_path("/recruit/acme/requisition/req-1?tab=overview"));
        assert!(!erpx_ui::valid_return_path("https://evil.example/login"));
        assert!(!erpx_ui::valid_return_path("//evil.example/login"));
        assert!(!erpx_ui::valid_return_path("/\\evil.example"));
        assert!(!erpx_ui::valid_return_path("/%2f%2fevil.example"));
        assert!(!erpx_ui::valid_return_path("/%5cevil.example"));
        assert!(!erpx_ui::valid_return_path("relative/path"));
        assert!(!erpx_ui::valid_return_path("/has space"));
    }

    #[test]
    fn holding_slug_derives_from_the_link_when_the_host_carries_none() {
        assert!(slug_ok("acme"));
        assert!(slug_ok("a1-b_c"));
        assert!(slug_ok(&"x".repeat(128)));
        assert!(!slug_ok(""));
        assert!(!slug_ok("ACME"));
        assert!(!slug_ok("ac.me"));
        assert!(!slug_ok("ac me"));
        assert!(!slug_ok(&"x".repeat(129)));
        assert_eq!(
            path_slug("/recruit/acme/requisition/req-1").as_deref(),
            Some("acme")
        );
        assert_eq!(path_slug("/recruit/acme?x=1").as_deref(), Some("acme"));
        assert_eq!(path_slug("/recruit/"), None);
        assert_eq!(path_slug("/recruit//requisition/req-1"), None);
        assert_eq!(path_slug("/nowhere/acme"), None);
        assert_eq!(holding_slug("acme", None), Some("acme".to_owned()));
        assert_eq!(
            holding_slug("acme", Some("/recruit/acme/requisition/req-1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some("/recruit/acme")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("", Some("/recruit/acme/requisition/req-1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("ACME", Some("/recruit/acme/requisition/req-1")),
            Some("acme".to_owned())
        );
    }

    #[test]
    fn holding_slug_fails_closed_on_conflicting_or_absent_slugs() {
        assert_eq!(
            holding_slug("acme", Some("/recruit/other/requisition/req-1")),
            None
        );
        assert_eq!(holding_slug("", None), None);
        assert_eq!(holding_slug("", Some("/")), None);
        assert_eq!(holding_slug("", Some("/?product=recruit")), None);
        assert_eq!(holding_slug("", Some("/recruit//requisition/req-1")), None);
        assert_eq!(
            holding_slug("", Some("/recruit/ACME/requisition/req-1")),
            None
        );
        assert_eq!(
            holding_slug("", Some("/recruit/ac.me/requisition/req-1")),
            None
        );
        assert_eq!(
            entry_for(
                &holding_slug("", Some("/recruit/acme/requisition/req-1")).expect("derived slug"),
                Some("/recruit/acme/requisition/req-1".to_owned())
            ),
            Entry::Link(Link::Requisition("req-1".to_owned()))
        );
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_recruit_fetch() {
        let source = include_str!("recruit.rs");
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let prod = &source[..source.find("#[cfg(test)]").expect("tests")];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert!(!mount.contains("crate::select::live_context("));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpRecruitPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains(
            ".with_document_transport(recruit_bytes(stand.base.clone(), slug.clone()))"
        ));
        assert!(mount.contains("sign_in_required()"));
        assert!(source.contains("Sign in required"));
        assert!(source.contains("erpx_ui::Login"));
        assert!(source.contains("live_front_access"));
        assert!(source.contains("account_origin()"));
        assert!(source.contains("next: next"));
        assert!(source.contains("session_expired: expired"));
        assert!(!source.contains(concat!("session_expired: ", "None")));
        assert!(source.contains("style { \"{FRONT_CSS}\" }"));
        assert!(source.contains(
            "include_str!(\"../../../platform/ui/src/foundation.css\")"
        ));
        assert!(mount.contains("login_path(raw.as_deref())"));
        assert!(source.contains("products/recruit/ui-dioxus/src/recruit.css"));
        assert_eq!(mount.matches("style { \"{CSS}\" }").count(), 4);
        assert!(mount.contains("style { \"{FRONT_CSS}\" }\n        style { \"{CSS}\" }"));
        let checked = mount.find("context_checked").expect("checked context");
        let derived = mount.find("holding_slug").expect("derived slug");
        let bound = mount.find("stand.slug = slug.clone()").expect("bound slug");
        let resolved = mount.find("resolve_context").expect("resolved context");
        let config_down = mount
            .find("Configuration unavailable")
            .expect("config down");
        let workspace_down = mount
            .find("Workspace unavailable")
            .expect("workspace down");
        assert!(checked < config_down && config_down < boot);
        assert!(derived < workspace_down && workspace_down < bound && bound < boot);
        assert!(checked < boot && boot < resolved && resolved < gate_at && gate_at < port);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains("held_user.filter(|_| live_won)"));
    }

    #[test]
    fn candidate_view_key_changes_on_context_or_candidate_switch() {
        let held = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let base = view_key(Screen::Candidate, "acme", &held, Some("cand-1"));
        assert_eq!(
            base,
            view_key(Screen::Candidate, "acme", &held, Some("cand-1"))
        );
        let role = erpx_client::Context::new(
            "co-acme",
            "as-9",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(base, view_key(Screen::Candidate, "acme", &role, Some("cand-1")));
        let company = erpx_client::Context::new(
            "co-other",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            base,
            view_key(Screen::Candidate, "acme", &company, Some("cand-1"))
        );
        let revised = erpx_client::Context::new(
            "co-acme",
            "as-7",
            5,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            base,
            view_key(Screen::Candidate, "acme", &revised, Some("cand-1"))
        );
        let branched = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("east".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            base,
            view_key(Screen::Candidate, "acme", &branched, Some("cand-1"))
        );
        assert_ne!(
            base,
            view_key(Screen::Candidate, "acme", &held, Some("cand-2"))
        );
        assert_ne!(base, view_key(Screen::Candidate, "other", &held, Some("cand-1")));
        assert_ne!(base, view_key(Screen::Privacy, "acme", &held, Some("cand-1")));
        assert_ne!(base, view_key(Screen::Candidate, "acme", &held, None));
        let left = erpx_client::Context::new("a-b", "c", 1, 1, None, None).expect("context");
        let right = erpx_client::Context::new("a", "b-c", 1, 1, None, None).expect("context");
        assert_ne!(
            view_key(Screen::Candidate, "acme", &left, Some("cand-1")),
            view_key(Screen::Candidate, "acme", &right, Some("cand-1"))
        );
        let source = include_str!("recruit.rs");
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..];
        assert!(mount.contains("view_key(Screen::Candidate, &slug, &key_context"));
        assert!(mount.contains("view_key(Screen::Privacy, &slug, &key_context"));
        assert!(mount.contains("key: \"{candidate_record_key}\""));
        assert!(mount.contains("key: \"{privacy_record_key}\""));
    }

    #[test]
    fn list_view_keys_change_on_context_switch() {
        let held = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let screens = [
            Screen::Home,
            Screen::Requisitions,
            Screen::Pipeline,
            Screen::Applications,
            Screen::Handoffs,
        ];
        let branched = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("east".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let company = erpx_client::Context::new(
            "co-other",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        for screen in screens {
            let base = view_key(screen, "acme", &held, None);
            assert_eq!(base, view_key(screen, "acme", &held, None));
            assert_ne!(base, view_key(screen, "acme", &branched, None));
            assert_ne!(base, view_key(screen, "acme", &company, None));
            assert_ne!(base, view_key(screen, "other", &held, None));
        }
        assert_ne!(
            view_key(Screen::Home, "acme", &held, None),
            view_key(Screen::Pipeline, "acme", &held, None)
        );
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        for key in ["home_key", "requisitions_key", "pipeline_key", "applications_key", "handoffs_key"] {
            assert!(mount.contains(&format!("key: \"{{{key}}}\"")));
        }
    }

    #[test]
    fn role_choice_key_changes_on_context_or_entry_switch() {
        let held = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let entry = crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/people-organization/talent".to_owned(),
            changed: false,
        };
        let base = role_choice_key("acme", &held, &entry);
        assert_eq!(base, role_choice_key("acme", &held, &entry));
        let company = erpx_client::Context::new(
            "co-other",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(base, role_choice_key("acme", &company, &entry));
        let branched = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("east".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(base, role_choice_key("acme", &branched, &entry));
        let reassigned = erpx_client::Context::new(
            "co-acme",
            "as-9",
            5,
            3,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(base, role_choice_key("acme", &reassigned, &entry));
        let other_company = crate::role_choice::RoleEntry {
            company: "co-other".to_owned(),
            next: entry.next.clone(),
            changed: false,
        };
        assert_ne!(base, role_choice_key("acme", &held, &other_company));
        let other_next = crate::role_choice::RoleEntry {
            company: entry.company.clone(),
            next: "/holdings/acme/people-organization/talent/records/talent_candidate".to_owned(),
            changed: false,
        };
        assert_ne!(base, role_choice_key("acme", &held, &other_next));
        let changed_entry = crate::role_choice::RoleEntry {
            company: entry.company.clone(),
            next: entry.next.clone(),
            changed: true,
        };
        assert_ne!(base, role_choice_key("acme", &held, &changed_entry));
        assert_ne!(base, role_choice_key("other", &held, &entry));
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("key: \"{role_choice_key(&slug, &key_context, role)}\""));
    }

    #[test]
    fn second_window_resolves_only_its_own_context_through_shared_route() {
        let window_b = erpx_client::Context::new(
            "co-beacon",
            "as-9",
            5,
            3,
            Some("east".to_owned()),
            Some("people".to_owned()),
        )
        .expect("context");
        let window_a = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_eq!(
            crate::select::resolve_context(Some(window_b.clone()), Some(window_a), false),
            Err(())
        );
        assert_eq!(
            crate::select::resolve_context(Some(window_b.clone()), Some(window_b.clone()), true),
            Err(())
        );
        assert_eq!(
            crate::select::resolve_context(Some(window_b.clone()), Some(window_b.clone()), false),
            Ok(Some(window_b.clone()))
        );
        assert_eq!(
            crate::select::resolve_context(None, Some(window_b.clone()), false),
            Ok(Some(window_b.clone()))
        );
        assert_eq!(holding_slug("acme", Some("/recruit/beacon/candidate/cand-9")), None);
        assert_eq!(
            super::entry_for("beacon", Some("/recruit/beacon/candidate/cand-9".to_owned())),
            Entry::Link(Link::Candidate("cand-9".to_owned()))
        );
        let other = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            view_key(Screen::Candidate, "beacon", &window_b, Some("cand-9")),
            view_key(Screen::Candidate, "beacon", &other, Some("cand-9"))
        );
    }

    #[test]
    fn changed_live_context_opens_gate_and_remounts_without_fallback_leak() {
        let fallback = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let live = erpx_client::Context::new(
            "co-acme",
            "as-9",
            5,
            3,
            Some("east".to_owned()),
            Some("people".to_owned()),
        )
        .expect("context");
        assert_eq!(
            crate::select::resolve_context(None, Some(fallback.clone()), true),
            Err(())
        );
        let resolved = crate::select::resolve_context(Some(live.clone()), None, false)
            .expect("changed live context resolves");
        let Gate::Open(open) = gate(resolved) else {
            panic!("changed live context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-9");
        assert_eq!(open.revision(), 5);
        assert_eq!(open.assignment_version(), 3);
        assert_eq!(open.branch(), Some("east"));
        assert_eq!(open.department(), Some("people"));
        assert_ne!(
            view_key(Screen::Candidate, "acme", &open, Some("cand-1")),
            view_key(Screen::Candidate, "acme", &fallback, Some("cand-1"))
        );
        assert_ne!(
            view_key(Screen::Privacy, "acme", &open, Some("cand-1")),
            view_key(Screen::Privacy, "acme", &fallback, Some("cand-1"))
        );
        assert_ne!(
            view_key(Screen::Handoff, "acme", &open, Some("hand-1")),
            view_key(Screen::Handoff, "acme", &fallback, Some("hand-1"))
        );
    }

    #[test]
    fn back_forward_uses_the_shared_route_tick_unconditionally_before_the_gate() {
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert_eq!(mount.matches("crate::select::use_route_tick()").count(), 1);
        let tick = mount
            .find("crate::select::use_route_tick()")
            .expect("shared tick");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount.find("entry_for(&slug, raw.clone())").expect("entry");
        assert!(tick < gate_at && gate_at < entry_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        assert!(!mount.contains("use_signal(|| 0u64)"));
        assert!(mount.contains("if prev != effect_entry"));
        let first = entry_for("acme", Some("/recruit/acme/requisition/req-1".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let moved = entry_for(
            "acme",
            Some("/recruit/acme/application/app-1?tab=offer".to_owned()),
        );
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Application, Some(Link::Application("app-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/recruit/acme".to_owned()));
        assert_eq!(follow(&moved, &root), Some((Screen::Home, None)));
        let foreign = entry_for("acme", Some("/recruit/other/requisition/req-1".to_owned()));
        assert_eq!(foreign, Entry::Nav);
        assert_eq!(follow(&first, &foreign), Some((Screen::Home, None)));
    }

    #[test]
    fn handoff_link_opens_typed_record_and_context_switch_remounts() {
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/handoff/hand-1".to_owned())),
            Entry::Link(Link::Handoff("hand-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/other/handoff/hand-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/handoff/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/handoff/a..b".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/recruit/acme/handoff/hand-1?recordSection=history".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/recruit/acme/handoff/hand-1?tab=offer".to_owned())
            ),
            Entry::Link(Link::Handoff("hand-1".to_owned()))
        );
        assert_eq!(hand_section("overview"), Some("overview"));
        assert_eq!(hand_section("history"), None);
        assert_eq!(hand_section(""), None);
        assert!(
            erpx_recruit_product_ui::screens::hire_handoff_record_section_ok("overview")
        );
        assert!(
            !erpx_recruit_product_ui::screens::hire_handoff_record_section_ok("history")
        );
        for raw in [
            "/recruit/acme/handoff/hand-1/overview",
            "/recruit/acme/handoff/hand-1/overview?recordSection=overview",
            "/recruit/acme/handoff/hand-1/overview?tab=offer",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::HandoffSection("hand-1".to_owned(), "overview")),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/recruit/acme/handoff/hand-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Handoff("hand-1".to_owned()))
        );
        for raw in [
            "/recruit/acme/handoff/a..b/overview",
            "/recruit/acme/handoff/hand-1/overview?recordSection=history",
            "/recruit/acme/handoff/hand-1/overview/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/recruit/other/handoff/hand-1/overview",
            "/recruit/acme/handoff/hand-1/history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        let sectioned = entry_for(
            "acme",
            Some("/recruit/acme/handoff/hand-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some((
                Screen::Handoff,
                Some(Link::HandoffSection("hand-1".to_owned(), "overview"))
            ))
        );
        let held = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let base = view_key(Screen::Handoff, "acme", &held, Some("hand-1"));
        let role = erpx_client::Context::new(
            "co-acme",
            "as-9",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(base, view_key(Screen::Handoff, "acme", &role, Some("hand-1")));
        let company = erpx_client::Context::new(
            "co-other",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            base,
            view_key(Screen::Handoff, "acme", &company, Some("hand-1"))
        );
        assert_ne!(base, view_key(Screen::Handoff, "acme", &held, Some("hand-2")));
        assert_ne!(base, view_key(Screen::Handoffs, "acme", &held, Some("hand-1")));
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("HireHandoffQueue(port.0, slug)"));
        assert!(production.contains("HireHandoffRecord(port.0, slug, id)"));
        assert!(production.contains("HireHandoffRecordSection(port.0, slug, id, section)"));
        assert!(production.contains("hire_handoff_record_section_ok"));
        assert!(production.contains("ERPX_RECRUIT_HANDOFF_ID"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("view_key(Screen::Handoff, &slug, &key_context"));
        assert!(mount.contains("key: \"{handoff_record_key}\""));
        assert!(mount.contains("HandoffsView"));
        assert!(mount.contains("HandoffView"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let section_at = mount.find("HandoffSectionView").expect("section view");
        assert!(gate_at < section_at);
        assert!(mount.contains("Link::HandoffSection(id, section)"));
    }

    #[test]
    fn candidate_privacy_links_open_typed_record_and_fail_closed() {
        assert_eq!(priv_section("overview"), Some("overview"));
        assert_eq!(priv_section("history"), None);
        assert_eq!(priv_section(""), None);
        assert!(
            erpx_recruit_product_ui::screens::candidate_privacy_record_section_ok("overview")
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/talent/candidates/cand-1/privacy"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Privacy("cand-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/talent/candidates/cand-1/privacy/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::PrivacySection("cand-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/talent/candidates/cand-1/privacy/overview?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::PrivacySection("cand-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/privacy/cand-1/overview".to_owned())),
            Entry::Link(Link::PrivacySection("cand-1".to_owned(), "overview"))
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/acme/people-organization/talent/candidates/cand-1/privacy")
            ),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/people-organization/talent/candidates/cand-1/privacy")
            ),
            None
        );
        let sectioned = entry_for(
            "acme",
            Some(
                "/holdings/acme/people-organization/talent/candidates/cand-1/privacy/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some((
                Screen::Privacy,
                Some(Link::PrivacySection("cand-1".to_owned(), "overview"))
            ))
        );
        for raw in [
            "/holdings/other/people-organization/talent/candidates/cand-1/privacy",
            "/holdings/other/people-organization/talent/candidates/cand-1/privacy/overview",
            "/holdings/acme/@record/people-organization/talent/candidates/cand-1/privacy",
            "/holdings/acme/@record/people-organization/talent/candidates/cand-1/privacy/overview",
            "/holdings/acme/people-organization/talent/candidates/cand-1/privacy/history",
            "/holdings/acme/people-organization/talent/candidates/cand-1/privacy/documents",
            "/holdings/acme/people-organization/talent/candidates/cand-1/privacy/overview/extra",
            "/holdings/acme/people-organization/talent/candidates/has space/privacy",
            "/holdings/acme/people-organization/talent/candidates/a..b/privacy",
            "/holdings/acme/people-organization/talent/candidates//privacy",
            "/holdings/acme/people-organization/talent/candidates/cand-1",
            "/holdings/acme/people-organization/talent/candidates/cand-1/privacy/overview?recordSection=history",
            "/holdings/acme/people-organization/talent/candidates/cand-1/privacy?recordSection=history",
            "/holdings/acme/people-organization/talent/candidates/cand-1/privacy/overview?recordSection=overview&recordSection=history",
            "/holdings/acme/people-organization/talent/candidates/cand-1/privacy/overview?section=overview&recordSection=overview",
            "/recruit/acme/privacy/a..b",
            "/recruit/acme/privacy/cand-1?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/recruit/other/privacy/cand-1",
            "/recruit/acme/privacy/cand-1/history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/talent/candidates/{}/privacy",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/talent/candidates".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/holdings/acme/people-organization/talent/candidates?recordSection=overview",
            "/holdings/acme/people-organization/talent/candidates?recordSection=history",
            "/holdings/acme/@record/people-organization/talent/candidates?recordSection=overview",
            "/holdings/acme/branches/main/people-organization/talent/candidates?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/other/people-organization/talent/candidates?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("CandidatePrivacyRecordSection(port.0, slug, candidate_id, section)"));
        assert!(production.contains("candidate_privacy_record_section_ok"));
        assert!(production.contains("ERPX_RECRUIT_PRIVACY_ID"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let section_at = mount.find("PrivacySectionView").expect("section view");
        assert!(gate_at < section_at);
        assert!(mount.contains("Link::PrivacySection(id, section)"));
        assert!(mount.contains("view_key(Screen::Privacy, &slug, &key_context"));
    }

    #[test]
    fn talent_section_links_open_typed_application_records() {
        assert_eq!(app_section("overview"), Some("overview"));
        assert_eq!(app_section("history"), None);
        assert_eq!(app_section(""), None);
        assert!(
            erpx_recruit_product_ui::screens::application_record_section_ok("overview")
        );
        assert!(
            !erpx_recruit_product_ui::screens::application_record_section_ok("history")
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/talent/app-1/overview".to_owned())
            ),
            Entry::Link(Link::ApplicationSection("app-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/people-organization/talent/app-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::PaneSection("app-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/recruit/acme/application/app-1/overview?tab=offer".to_owned())
            ),
            Entry::Link(Link::ApplicationSection("app-1".to_owned(), "overview"))
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/acme/people-organization/talent/app-1/overview")
            ),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/people-organization/talent/app-1/overview")
            ),
            None
        );
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/talent/app-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some((
                Screen::Application,
                Some(Link::ApplicationSection("app-1".to_owned(), "overview"))
            ))
        );
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/talent/app-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&sectioned, &pane),
            Some((
                Screen::Application,
                Some(Link::PaneSection("app-1".to_owned(), "overview"))
            ))
        );
        let plain = entry_for("acme", Some("/recruit/acme/application/app-2".to_owned()));
        assert_eq!(
            follow(&pane, &plain),
            Some((
                Screen::Application,
                Some(Link::Application("app-2".to_owned()))
            ))
        );
    }

    #[test]
    fn talent_section_links_fail_closed_on_bad_section_or_cross_holding() {
        for raw in [
            "/holdings/other/people-organization/talent/app-1/overview",
            "/holdings/other/@record/people-organization/talent/app-1/overview",
            "/holdings/acme/people-organization/talent/app-1/history",
            "/holdings/acme/@record/people-organization/talent/app-1/documents",
            "/holdings/acme/people-organization/talent/has space/overview",
            "/holdings/acme/people-organization/talent//overview",
            "/holdings/acme/people-organization/talent/a..b/overview",
            "/holdings/acme/@record/people-organization/talent/../overview",
            "/holdings/acme/people-organization/talent/app-1/overview/extra",
            "/recruit/acme/application/a..b/overview",
            "/holdings/other/people-organization/talent/app-1",
            "/holdings/acme/people-organization/talent/has space",
            "/holdings/acme/people-organization/talent/a..b",
            "/holdings/acme/people-organization/talent/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/recruit/acme/application/app-1/history",
            "/recruit/acme/application/app-1/",
            "/recruit/other/application/app-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/talent/{}/overview",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/talent/{}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/people-organization/talent/app-1".to_owned())
            ),
            Entry::Link(Link::Application("app-1".to_owned()))
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/@record/people-organization/talent/app-1/overview".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &foreign), None);
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("ApplicationRecordSection(port.0, slug, id, section)"));
        assert!(production.contains("ApplicationRecordPaneSection(port.0, slug, id, section)"));
        assert!(production.contains("application_record_section_ok"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let section_at = mount.find("AppSectionView").expect("section view");
        let pane_at = mount.find("AppPaneView").expect("pane view");
        assert!(gate_at < section_at && gate_at < pane_at);
        assert!(mount.contains("view_key(Screen::Application, &slug, &key_context"));
        assert!(mount.contains("key: \"{application_record_key}\""));
        assert!(mount.contains("AppsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("Link::PaneSection(id, section)"));
        let held = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let switched = erpx_client::Context::new(
            "co-acme",
            "as-9",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            view_key(Screen::Application, "acme", &held, Some("app-1")),
            view_key(Screen::Application, "acme", &switched, Some("app-1"))
        );
    }

    #[test]
    fn talent_detail_query_rejects_encoded_and_duplicate_record_section() {
        for raw in [
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=history",
            "/holdings/acme/people-organization/talent/app-1/overview?%72ecordSection=history",
            "/holdings/acme/people-organization/talent/app-1/overview?record%53ection=history",
            "/holdings/acme/people-organization/talent/app-1/overview?section=%68istory",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=overview&recordSection=history",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=overview&%72ecordSection=history",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=overview&record%53ection=overview",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=overview&%72ecordSection=overview",
            "/holdings/acme/people-organization/talent/app-1/overview?section=overview&section=history",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=overview&section=history",
            "/holdings/acme/people-organization/talent/app-1/overview?section=overview&recordSection=overview",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=overview&section=overview",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=%zz",
            "/holdings/acme/people-organization/talent/app-1/overview?%zzecordSection=history",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=over+view",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=overview%26recordSection%3dhistory",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=",
            "/holdings/acme/@record/people-organization/talent/app-1/overview?recordSection=overview&%72ecordSection=history",
            "/recruit/acme/application/app-1?recordSection=history",
            "/recruit/acme/application/app-1?recordSection=overview&recordSection=overview",
            "/recruit/acme/application/app-1/overview?%72ecordSection=history",
            "/recruit/acme/application/app-1/overview?recordSection=overview&%72ecordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let accepted = Entry::Link(Link::ApplicationSection("app-1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=overview",
            "/holdings/acme/people-organization/talent/app-1/overview?%72ecordSection=overview",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=%6fverview",
            "/holdings/acme/people-organization/talent/app-1/overview?tab=offer",
            "/holdings/acme/@record/people-organization/talent/app-1/overview?recordSection=overview#recordSection=history",
            "/recruit/acme/application/app-1/overview?%72ecordSection=%6fverview",
        ] {
            let want = if raw.contains("@record") {
                Entry::Link(Link::PaneSection("app-1".to_owned(), "overview"))
            } else {
                accepted.clone()
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/recruit/acme/application/app-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Application("app-1".to_owned()))
        );
    }

    #[test]
    fn talent_query_rejects_cross_key_section_conflict() {
        for raw in [
            "/recruit/acme/application/app-1?section=overview&recordSection=overview",
            "/recruit/acme/application/app-1?recordSection=overview&section=overview",
            "/recruit/acme/application/app-1?section=over%76iew&record%53ection=overview",
            "/recruit/acme/application/app-1/overview?%73ection=overview&recordSection=%6fverview",
            "/holdings/acme/@record/people-organization/talent/app-1/overview?section=overview&recordSection=overview",
            "/holdings/acme/people-organization/talent/app-1/overview?recordSection=overview&section=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn port_key_stable_until_identity_changes() {
        let headers = vec![("host".to_owned(), "acme.example".to_owned())];
        let session = vec![("cookie".to_owned(), "session=a".to_owned())];
        let other_session = vec![("cookie".to_owned(), "session=b".to_owned())];
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let first = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &session,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &session,
                &context,
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3101",
                "acme",
                &session,
                &context,
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "north",
                &session,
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
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &other_session,
                &context,
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &session,
                &context,
                Some("u-2"),
            )
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &session, &context, None)
        );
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
        assert_ne!(
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &session,
                &collide_a,
                Some("u-1"),
            ),
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &session,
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
            context.clone().with_module("recruit"),
            context.clone().with_destination("recruit"),
            context.clone().with_proof("proof-1"),
        ] {
            assert_ne!(
                first,
                port_key(
                    "http://127.0.0.1:3100",
                    "acme",
                    &session,
                    &changed,
                    Some("u-1"),
                )
            );
        }
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains(
            "port_key(&stand.base, &slug, &stand.headers, &context, port_user.as_deref())"
        ));
        assert_eq!(mount.matches("HttpRecruitPort::new").count(), 1);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        let gate_at = mount.find("Gate::Open").expect("gate");
        let key_at = mount.find("let key = port_key").expect("port key");
        let memo_at = mount.find("let mut port_memo = use_signal").expect("memo");
        let port_at = mount.find("HttpRecruitPort::new").expect("port");
        let screen_at = mount
            .find("let mut screen = use_signal")
            .expect("screen hook");
        let view = mount.find("HomeView").expect("view");
        assert!(gate_at < key_at && key_at < memo_at && memo_at < port_at && port_at < view);
        assert!(memo_at < screen_at);
        assert!(mount.contains("current.0 != key || current.1.is_none()"));
        assert!(mount.contains("held_user.filter(|_| live_won)"));
        assert!(mount.contains("memoized recruit port"));
    }

    #[test]
    fn talent_requisition_detail_opens_typed_requisition_records() {
        assert_eq!(req_section("overview"), Some("overview"));
        assert_eq!(req_section("history"), None);
        assert_eq!(req_section(""), None);
        assert!(
            erpx_recruit_product_ui::screens::requisition_record_section_ok("overview")
        );
        assert!(
            !erpx_recruit_product_ui::screens::requisition_record_section_ok("history")
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/talent/records/talent_requisition/req-1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Requisition("req-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RequisitionSection("req-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RequisitionPaneSection(
                "req-1".to_owned(),
                "overview"
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RequisitionPaneSection(
                "req-1".to_owned(),
                "overview"
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-1?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RequisitionPaneSection(
                "req-1".to_owned(),
                "overview"
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/talent/records/talent_requisition/req-1?recordSection=%6fverview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RequisitionSection("req-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?tab=offer"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RequisitionSection("req-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/recruit/acme/requisition/req-1/overview".to_owned())
            ),
            Entry::Link(Link::RequisitionSection("req-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/recruit/acme/requisition/req-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Requisition("req-1".to_owned()))
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview")
            ),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/people-organization/talent/records/talent_requisition/req-1/overview")
            ),
            None
        );
        let sectioned = entry_for(
            "acme",
            Some(
                "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some((
                Screen::Requisition,
                Some(Link::RequisitionSection("req-1".to_owned(), "overview"))
            ))
        );
        let pane = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&sectioned, &pane),
            Some((
                Screen::Requisition,
                Some(Link::RequisitionPaneSection(
                    "req-1".to_owned(),
                    "overview"
                ))
            ))
        );
        let plain = entry_for("acme", Some("/recruit/acme/requisition/req-2".to_owned()));
        assert_eq!(
            follow(&pane, &plain),
            Some((
                Screen::Requisition,
                Some(Link::Requisition("req-2".to_owned()))
            ))
        );
    }

    #[test]
    fn talent_requisition_detail_fails_closed_on_bad_section_query_or_id() {
        for raw in [
            "/holdings/other/people-organization/talent/records/talent_requisition/req-1/overview",
            "/holdings/other/@record/people-organization/talent/records/talent_requisition/req-1/overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/history",
            "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-1/documents",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/Overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/has space/overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition//overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview/extra",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/",
            "/holdings/acme/people-organization/talent/records/talent_requisition/a..b/overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req%2D1/overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/café/overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=history",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?%72ecordSection=history",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?record%53ection=history",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?section=%68istory",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=overview&recordSection=history",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=overview&recordSection=overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=overview&%72ecordSection=overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?section=overview&recordSection=overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=%zz",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=over+view",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=",
            "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=history",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1?recordSection=history",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1?recordSection=overview&section=overview",
            "/recruit/acme/requisition/a..b",
            "/recruit/acme/requisition/a..b/overview",
            "/recruit/acme/requisition/req-1?recordSection=history",
            "/recruit/acme/requisition/req-1/overview?%72ecordSection=history",
            "/recruit/acme/requisition/req-1/overview?recordSection=overview&%72ecordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/recruit/acme/requisition/req-1/history",
            "/recruit/acme/requisition/req-1/",
            "/recruit/other/requisition/req-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/talent/records/talent_requisition/{}/overview",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?%72ecordSection=overview",
            "/holdings/acme/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=%6fverview",
            "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=overview#recordSection=history",
        ] {
            let want = if raw.contains("@record") {
                Entry::Link(Link::RequisitionPaneSection(
                    "req-1".to_owned(),
                    "overview",
                ))
            } else {
                Entry::Link(Link::RequisitionSection("req-1".to_owned(), "overview"))
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        let foreign = entry_for(
            "acme",
            Some(
                "/holdings/other/@record/people-organization/talent/records/talent_requisition/req-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&Entry::Nav, &foreign), None);
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("RequisitionRecordSection(port.0, slug, id, section)"));
        assert!(production.contains("RequisitionRecordPaneSection(port.0, slug, id, section)"));
        assert!(production.contains("requisition_record_section_ok"));
        assert!(production.contains("record_section_from_raw(raw, &[\"overview\"])"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let section_at = mount.find("ReqSectionView").expect("section view");
        let pane_at = mount.find("ReqPaneView").expect("pane view");
        assert!(gate_at < section_at && gate_at < pane_at);
        assert!(mount.contains("view_key(Screen::Requisition, &slug, &key_context"));
        assert!(mount.contains("ReqsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("Link::RequisitionPaneSection(id, section)"));
    }

    #[test]
    fn talent_requisition_without_detail_preserves_destination() {
        for raw in [
            "/holdings/acme/people-organization/talent",
            "/holdings/acme/people-organization/talent/records",
            "/holdings/acme/people-organization/talent/records/talent_requisition",
            "/holdings/acme/@record/people-organization/talent",
            "/holdings/acme/@record/people-organization/talent/records",
            "/holdings/acme/@record/people-organization/talent/records/talent_requisition",
            "/holdings/acme/people-organization/talent/records/talent_candidate",
            "/holdings/acme/finance",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/people-organization/talent/records/talent_requisition".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn talent_index_opens_home_and_fails_closed_on_cross_holding() {
        for raw in [
            "/holdings/acme/people-organization/talent",
            "/holdings/acme/@record/people-organization/talent",
            "/holdings/acme/people-organization/talent?recordSection=history",
            "/holdings/acme/people-organization/talent?tab=open#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/people-organization/talent",
            "/holdings/other/@record/people-organization/talent",
            "/holdings/other/people-organization/talent?recordSection=overview",
            "/holdings//people-organization/talent",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug("", Some("/holdings/acme/people-organization/talent")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some("/holdings/acme/people-organization/talent")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some("/holdings/other/people-organization/talent")),
            None
        );
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/talent/app-1/overview".to_owned()),
        );
        let index = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/talent".to_owned()),
        );
        assert_eq!(follow(&sectioned, &index), Some((Screen::Home, None)));
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/people-organization/talent".to_owned()),
        );
        assert_eq!(follow(&sectioned, &foreign), None);
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("RecruitHome(port.0, slug)"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("Entry::Nav | Entry::Unavailable => Screen::Home"));
        assert!(mount.contains("HomeView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn talent_detail_query_section_opens_application_records() {
        for raw in [
            "/holdings/acme/people-organization/talent/app-1?recordSection=overview",
            "/holdings/acme/people-organization/talent/app-1?section=overview",
            "/holdings/acme/people-organization/talent/app-1?%72ecordSection=overview",
            "/holdings/acme/people-organization/talent/app-1?recordSection=%6fverview",
            "/holdings/acme/people-organization/talent/app-1?tab=offer&recordSection=overview",
            "/holdings/acme/people-organization/talent/app-1?recordSection=overview#recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::ApplicationSection("app-1".to_owned(), "overview")),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/@record/people-organization/talent/app-1?recordSection=overview",
            "/holdings/acme/@record/people-organization/talent/app-1?section=overview",
            "/holdings/acme/@record/people-organization/talent/app-1?%72ecordSection=%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::PaneSection("app-1".to_owned(), "overview")),
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/acme/people-organization/talent/app-1?recordSection=overview")
            ),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/people-organization/talent/app-1?recordSection=overview")
            ),
            None
        );
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/talent/app-1?recordSection=overview".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some((
                Screen::Application,
                Some(Link::ApplicationSection("app-1".to_owned(), "overview"))
            ))
        );
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/talent/app-1?recordSection=overview".to_owned()),
        );
        assert_eq!(
            follow(&sectioned, &pane),
            Some((
                Screen::Application,
                Some(Link::PaneSection("app-1".to_owned(), "overview"))
            ))
        );
    }

    #[test]
    fn talent_bare_pane_link_opens_application_drawer_record() {
        for raw in [
            "/holdings/acme/@record/people-organization/talent/app-1",
            "/holdings/acme/@record/people-organization/talent/app-1?tab=offer",
            "/holdings/acme/branches/main/@record/people-organization/talent/app-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::PaneSection("app-1".to_owned(), "overview")),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/@record/people-organization/talent/app-1",
            "/holdings/acme/@record/people-organization/talent/a..b",
            "/holdings/acme/@record/people-organization/talent/has space",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/people-organization/talent/app-1".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &pane),
            Some((
                Screen::Application,
                Some(Link::PaneSection("app-1".to_owned(), "overview"))
            ))
        );
    }

    #[test]
    fn talent_detail_query_section_fails_closed_before_fetch() {
        for raw in [
            "/holdings/acme/people-organization/talent/app-1?recordSection=history",
            "/holdings/acme/@record/people-organization/talent/app-1?recordSection=history",
            "/holdings/acme/people-organization/talent/app-1?section=%68istory",
            "/holdings/acme/people-organization/talent/app-1?recordSection=overview&recordSection=overview",
            "/holdings/acme/people-organization/talent/app-1?recordSection=overview&%72ecordSection=overview",
            "/holdings/acme/people-organization/talent/app-1?section=overview&recordSection=overview",
            "/holdings/acme/@record/people-organization/talent/app-1?section=overview&recordSection=overview",
            "/holdings/acme/people-organization/talent/app-1?recordSection=%zz",
            "/holdings/acme/people-organization/talent/app-1?recordSection",
            "/holdings/acme/people-organization/talent/app-1?recordSection=",
            "/holdings/other/people-organization/talent/app-1?recordSection=overview",
            "/holdings/other/@record/people-organization/talent/app-1?recordSection=overview",
            "/holdings/acme/people-organization/talent/has space?recordSection=overview",
            "/holdings/acme/people-organization/talent/a..b?recordSection=overview",
            "/holdings/acme/@record/people-organization/talent/a..b?recordSection=overview",
            "/holdings/acme/people-organization/talent//?recordSection=overview",
            "/recruit/acme/application/app-1/overview?section=overview&recordSection=overview",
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
                    "/holdings/acme/people-organization/talent/{}?recordSection=overview",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/talent/app-1",
            "/holdings/acme/people-organization/talent/app-1?tab=offer",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Application("app-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/people-organization/talent/app-1".to_owned())
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/talent?recordSection=history",
            "/holdings/acme/@record/people-organization/talent",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/talent/app-1?recordSection=overview".to_owned()),
        );
        let bad = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/talent/app-1?recordSection=history".to_owned()),
        );
        assert_eq!(bad, Entry::Unavailable);
        assert_eq!(follow(&sectioned, &bad), None);
        let bare = entry_for(
            "acme",
            Some("/holdings/acme/people-organization/talent/app-1".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &bare),
            Some((
                Screen::Application,
                Some(Link::Application("app-1".to_owned()))
            ))
        );
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("app_section(&queried)"));
        assert!(production.contains("talent_query_ok(raw, Some(section))"));
        assert!(production.contains("talent_query_ok(&raw, Some(section))"));
        assert!(production.contains("record_section_from_raw(raw, &[\"overview\"])"));
        assert!(!production.contains("record_section_query_ok"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount.find("entry_for(&slug, raw.clone())").expect("entry");
        let section_at = mount.find("AppSectionView").expect("section view");
        assert!(gate_at < entry_at && entry_at < section_at);
    }

    #[test]
    fn talent_candidate_detail_opens_typed_candidate_record() {
        assert_eq!(cand_section("overview"), Some("overview"));
        assert_eq!(cand_section("history"), None);
        assert_eq!(cand_section(""), None);
        assert!(
            erpx_recruit_product_ui::screens::candidate_record_section_ok("overview")
        );
        assert!(
            !erpx_recruit_product_ui::screens::candidate_record_section_ok("history")
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Candidate("cand-1".to_owned()))
        );
        for raw in [
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1?recordSection=overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1?%72ecordSection=%6fverview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview?tab=offer",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview?recordSection=overview",
            "/recruit/acme/candidate/cand-1/overview",
            "/recruit/acme/candidate/cand-1/overview?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::CandidateSection("cand-1".to_owned(), "overview")),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1",
            "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1/overview",
            "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1?recordSection=overview",
            "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1/overview?tab=offer",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::CandidatePaneSection("cand-1".to_owned(), "overview")),
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "",
                Some(
                    "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview"
                )
            ),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some(
                    "/holdings/other/people-organization/talent/records/talent_candidate/cand-1/overview"
                )
            ),
            None
        );
        let linked = entry_for(
            "acme",
            Some(
                "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&Entry::Nav, &linked),
            Some((
                Screen::Candidate,
                Some(Link::CandidateSection("cand-1".to_owned(), "overview"))
            ))
        );
        let pane = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&linked, &pane),
            Some((
                Screen::Candidate,
                Some(Link::CandidatePaneSection("cand-1".to_owned(), "overview"))
            ))
        );
        let plain = entry_for("acme", Some("/recruit/acme/candidate/cand-2".to_owned()));
        assert_eq!(
            follow(&linked, &plain),
            Some((
                Screen::Candidate,
                Some(Link::Candidate("cand-2".to_owned()))
            ))
        );
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("CandidateRecord(port.0, slug, id)"));
        assert!(production.contains("CandidateRecordSection(port.0, slug, id, section)"));
        assert!(production.contains("CandidateRecordPaneSection(port.0, slug, id, section)"));
        assert!(production.contains("candidate_record_section_ok"));
        assert!(production.contains("cand_section(parts[base + 5])"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount.find("entry_for(&slug, raw.clone())").expect("entry");
        let view_at = mount.find("CandidateView").expect("candidate view");
        let section_at = mount.find("CandidateSectionView").expect("section view");
        let pane_at = mount.find("CandidatePaneView").expect("pane view");
        assert!(gate_at < entry_at && entry_at < view_at);
        assert!(gate_at < section_at && gate_at < pane_at);
        assert!(mount.contains("view_key(Screen::Candidate, &slug, &key_context"));
        assert!(mount.contains("Link::CandidateSection(id, section)"));
        assert!(mount.contains("Link::CandidatePaneSection(id, section)"));
        assert!(mount.contains("PipelineView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn candidate_id_switch_in_same_route_renders_linked_candidate_without_stale_detail() {
        let first = entry_for("acme", Some("/recruit/acme/candidate/cand-1".to_owned()));
        let second = entry_for("acme", Some("/recruit/acme/candidate/cand-2".to_owned()));
        assert_eq!(
            follow(&first, &second),
            Some((
                Screen::Candidate,
                Some(Link::Candidate("cand-2".to_owned()))
            ))
        );
        assert_eq!(
            follow(&second, &first),
            Some((
                Screen::Candidate,
                Some(Link::Candidate("cand-1".to_owned()))
            ))
        );
        let pane_second = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-2/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&first, &pane_second),
            Some((
                Screen::Candidate,
                Some(Link::CandidatePaneSection(
                    "cand-2".to_owned(),
                    "overview"
                ))
            ))
        );
        assert_eq!(follow(&first, &first), None);
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("cand_open(&entry, synced,"));
        assert!(mount.contains("cand_pane_is_open(&entry, synced,"));
        assert!(mount.contains("key: \"{candidate_record_key}\""));
        assert!(mount.contains("key: \"{candidate_record_key}-pane-{section}\""));
    }

    #[test]
    fn manual_candidate_pick_wins_once_synced_and_closed_pane_stays_closed() {
        let first = entry_for("acme", Some("/recruit/acme/candidate/cand-1".to_owned()));
        let second = entry_for("acme", Some("/recruit/acme/candidate/cand-2".to_owned()));
        let pane_first = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1/overview"
                    .to_owned(),
            ),
        );
        let pane_second = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-2/overview"
                    .to_owned(),
            ),
        );
        let cand1 = Some("cand-1".to_owned());
        let cand2 = Some("cand-2".to_owned());
        assert_eq!(cand_open(&first, true, &cand2), cand2);
        assert_eq!(cand_open(&first, true, &cand1), cand1);
        assert_eq!(cand_open(&first, true, &None), cand1);
        assert_eq!(cand_open(&second, false, &cand1), cand2);
        assert_eq!(cand_open(&second, false, &None), cand2);
        assert_eq!(cand_open(&pane_second, false, &cand1), cand2);
        assert_eq!(cand_open(&Entry::Nav, true, &cand2), cand2);
        assert_eq!(cand_open(&Entry::Nav, true, &None), None);
        assert!(!cand_pane_is_open(&pane_first, true, &cand1, &None));
        assert!(!cand_pane_is_open(&pane_first, true, &cand2, &None));
        assert!(cand_pane_is_open(&pane_first, true, &cand1, &cand1));
        assert!(cand_pane_is_open(&pane_second, false, &cand2, &None));
        assert!(cand_pane_is_open(&pane_second, false, &cand2, &cand1));
        assert!(cand_pane_is_open(&pane_second, false, &cand1, &cand1));
        assert!(!cand_pane_is_open(&pane_first, true, &None, &cand1));
    }

    #[test]
    fn requisition_id_switch_renders_linked_requisition_without_stale_detail() {
        let first = entry_for("acme", Some("/recruit/acme/requisition/req-1".to_owned()));
        let second = entry_for("acme", Some("/recruit/acme/requisition/req-2".to_owned()));
        let pane_first = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-1/overview"
                    .to_owned(),
            ),
        );
        let pane_second = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-2/overview"
                    .to_owned(),
            ),
        );
        let req1 = Some("req-1".to_owned());
        let req2 = Some("req-2".to_owned());
        assert_eq!(
            follow(&first, &second),
            Some((
                Screen::Requisition,
                Some(Link::Requisition("req-2".to_owned()))
            ))
        );
        assert_eq!(req_open(&first, true, &req2), req2);
        assert_eq!(req_open(&first, true, &req1), req1);
        assert_eq!(req_open(&first, true, &None), req1);
        assert_eq!(req_open(&second, false, &req1), req2);
        assert_eq!(req_open(&second, false, &None), req2);
        assert_eq!(req_open(&pane_second, false, &req1), req2);
        assert_eq!(req_open(&Entry::Nav, true, &req2), req2);
        assert_eq!(req_open(&Entry::Nav, true, &None), None);
        assert!(!req_pane_is_open(&pane_first, true, &req1, &None));
        assert!(!req_pane_is_open(&pane_first, true, &req2, &None));
        assert!(req_pane_is_open(&pane_first, true, &req1, &req1));
        assert!(req_pane_is_open(&pane_second, false, &req2, &None));
        assert!(req_pane_is_open(&pane_second, false, &req2, &req1));
        assert!(req_pane_is_open(&pane_second, false, &req1, &req1));
        assert!(!req_pane_is_open(&pane_first, true, &None, &req1));
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("req_open(&entry, synced,"));
        assert!(mount.contains("req_pane_is_open(&entry, synced,"));
        assert!(mount.contains("effect_entry == Entry::Unavailable"));
        assert!(mount.contains("req_id.set(None);"));
        assert!(mount.contains("cand_id.set(None);"));
    }

    #[test]
    fn talent_records_parent_and_scoped_details_fail_closed_on_foreign_holding() {
        for raw in [
            "/holdings/other/people-organization/talent/records",
            "/holdings/other/branches/main/people-organization/talent/records",
            "/holdings/other/departments/ops/@record/people-organization/talent/records",
            "/holdings/other/branches/main/departments/ops/people-organization/talent/records/talent_candidate",
            "/holdings/other/branches/main/people-organization/talent/records/talent_requisition/req-1/overview",
            "/holdings/other/departments/ops/people-organization/talent/records/talent_candidate/cand-1/overview",
            "/holdings/other/branches/main/departments/ops/people-organization/talent/records/talent_application/app-1/overview",
            "/holdings/other/branches/main/people-organization/talent/records/talent_requisition/req-1/history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/branches/main/people-organization/talent/records",
            "/holdings/acme/departments/ops/@record/people-organization/talent/records",
            "/holdings/acme/branches/main/people-organization/talent/records/talent_application/app-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        for (raw, want) in [
            (
                "/holdings/acme/departments/ops/people-organization/talent/records/talent_requisition/req-1/overview",
                Entry::Link(Link::RequisitionSection("req-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/people-organization/talent/records/talent_requisition/req-1",
                Entry::Link(Link::Requisition("req-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/people-organization/talent/records/talent_requisition/req-1?recordSection=overview",
                Entry::Link(Link::RequisitionPaneSection(
                    "req-1".to_owned(),
                    "overview",
                )),
            ),
            (
                "/holdings/acme/departments/ops/people-organization/talent/records/talent_candidate/cand-1",
                Entry::Link(Link::Candidate("cand-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/people-organization/talent/records/talent_candidate/cand-1?recordSection=overview",
                Entry::Link(Link::CandidateSection("cand-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/people-organization/talent/records/talent_candidate/cand-1",
                Entry::Link(Link::CandidatePaneSection(
                    "cand-1".to_owned(),
                    "overview",
                )),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        let linked = entry_for(
            "acme",
            Some(
                "/holdings/acme/branches/main/people-organization/talent/records/talent_candidate/cand-1/overview"
                    .to_owned(),
            ),
        );
        let foreign = entry_for(
            "acme",
            Some(
                "/holdings/other/branches/main/people-organization/talent/records/talent_candidate/cand-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&linked, &foreign), None);
        assert_eq!(follow(&linked, &linked), None);
    }

    #[test]
    fn talent_candidate_detail_fails_closed_on_bad_section_query_scope_or_id() {
        for raw in [
            "/holdings/other/people-organization/talent/records/talent_candidate/cand-1",
            "/holdings/other/people-organization/talent/records/talent_candidate/cand-1/overview",
            "/holdings/other/@record/people-organization/talent/records/talent_candidate/cand-1/overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/history",
            "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1/documents",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/Overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/has space/overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate//overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview/extra",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/",
            "/holdings/acme/people-organization/talent/records/talent_candidate/a..b/overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand%2D1/overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1?recordSection=history",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview?recordSection=history",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview?%72ecordSection=history",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview?recordSection=overview&recordSection=overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1?section=overview&recordSection=overview",
            "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1?recordSection=overview&%72ecordSection=overview",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview?recordSection=%zz",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview?recordSection",
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview?recordSection=",
            "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1/overview?section=%68istory",
            "/recruit/acme/candidate/a..b",
            "/recruit/acme/candidate/a..b/overview",
            "/recruit/acme/candidate/cand-1/overview?recordSection=history",
            "/recruit/acme/candidate/cand-1?recordSection=history",
            "/recruit/acme/candidate/cand-1?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/recruit/acme/candidate/cand-1/history",
            "/recruit/other/candidate/cand-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/people-organization/talent/records/talent_candidate/{}/overview",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/people-organization/talent/records/talent_candidate",
            "/holdings/acme/@record/people-organization/talent/records/talent_candidate",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/other/people-organization/talent/records/talent_candidate"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let linked = entry_for(
            "acme",
            Some(
                "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1/overview"
                    .to_owned(),
            ),
        );
        let foreign = entry_for(
            "acme",
            Some(
                "/holdings/other/people-organization/talent/records/talent_candidate/cand-1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&linked, &foreign), None);
        assert_eq!(follow(&Entry::Nav, &foreign), None);
    }

    #[test]
    fn talent_branch_department_scopes_open_like_direct_and_pane_forms() {
        for (raw, want) in [
            (
                "/holdings/acme/branches/main/people-organization/talent/app-1/overview",
                Entry::Link(Link::ApplicationSection("app-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/departments/ops/people-organization/talent/app-1/overview",
                Entry::Link(Link::ApplicationSection("app-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/people-organization/talent/app-1/overview",
                Entry::Link(Link::ApplicationSection("app-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/@record/people-organization/talent/app-1/overview",
                Entry::Link(Link::PaneSection("app-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/departments/ops/@record/people-organization/talent/app-1/overview",
                Entry::Link(Link::PaneSection("app-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/people-organization/talent/app-1?recordSection=overview",
                Entry::Link(Link::ApplicationSection("app-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/people-organization/talent/app-1?recordSection=overview",
                Entry::Link(Link::PaneSection("app-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/people-organization/talent/app-1",
                Entry::Link(Link::Application("app-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/people-organization/talent/records/talent_requisition/req-1/overview",
                Entry::Link(Link::RequisitionSection("req-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/@record/people-organization/talent/records/talent_requisition/req-1/overview",
                Entry::Link(Link::RequisitionPaneSection("req-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/people-organization/talent/records/talent_candidate/cand-1/overview",
                Entry::Link(Link::CandidateSection("cand-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/departments/ops/@record/people-organization/talent/records/talent_candidate/cand-1/overview",
                Entry::Link(Link::CandidatePaneSection("cand-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/branches/main/people-organization/talent/candidates/cand-1/privacy",
                Entry::Link(Link::Privacy("cand-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/people-organization/talent/candidates/cand-1/privacy/overview",
                Entry::Link(Link::PrivacySection("cand-1".to_owned(), "overview")),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        for raw in [
            "/holdings/acme/branches/main/people-organization/talent",
            "/holdings/acme/branches/main/@record/people-organization/talent",
            "/holdings/acme/branches/main/people-organization/talent/records/talent_requisition",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/branches/main/people-organization/talent/app-1/overview",
            "/holdings/acme/branches//people-organization/talent/app-1/overview",
            "/holdings/acme/branches/../people-organization/talent/app-1/overview",
            "/holdings/acme/departments/ops/branches/main/people-organization/talent/app-1/overview",
            "/holdings/acme/branches/main/branches/other/people-organization/talent/app-1/overview",
            "/holdings/acme/foo/people-organization/talent/app-1/overview",
            "/holdings/acme/branches/main/people-organization/talent/app-1/history",
            "/holdings/acme/branches/main/people-organization/talent/app-1/overview?recordSection=history",
            "/holdings/acme/branches/main/@record/people-organization/talent/candidates/cand-1/privacy",
            "/holdings/acme/branches/main/people-organization/talent/a..b/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn talent_scope_ok(parts: &[&str]) -> bool"));
        assert!(production.contains("rposition(|part| *part == \"people-organization\")"));
    }

    #[test]
    fn record_pane_opens_in_shared_drawer_over_preserved_list_and_closes_to_it() {
        for (raw, want) in [
            (
                "/holdings/acme/@record/people-organization/talent/records/talent_requisition/req-1/overview",
                Entry::Link(Link::RequisitionPaneSection("req-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/@record/people-organization/talent/app-1/overview",
                Entry::Link(Link::PaneSection("app-1".to_owned(), "overview")),
            ),
            (
                "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1/overview",
                Entry::Link(Link::CandidatePaneSection("cand-1".to_owned(), "overview")),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/other/@record/people-organization/talent/records/talent_requisition/req-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let source = include_str!("recruit.rs");
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("req_pane.set(Some(id))"));
        assert!(mount.contains("app_pane.set(Some(id))"));
        assert!(mount.contains("cand_pane.set(Some(id))"));
        assert!(mount.contains("req_pane.set(None);"));
        assert!(mount.contains("app_pane.set(None);"));
        assert!(mount.contains("cand_pane.set(None);"));
        let effect_at = mount.find("use_effect").expect("effect");
        let match_at = mount[effect_at..]
            .find("match link")
            .map(|at| at + effect_at)
            .expect("link match");
        let pre_match = &mount[effect_at..match_at];
        assert!(pre_match.contains("req_pane.set(None);"));
        assert!(pre_match.contains("app_pane.set(None);"));
        assert!(pre_match.contains("cand_pane.set(None);"));
        assert!(mount.contains("class: \"fx-backdrop\""));
        assert!(mount.contains("class: \"fx-drawer\""));
        assert!(mount.contains("role: \"dialog\""));
        assert!(mount.contains("aria_modal: \"true\""));
        assert!(mount.contains("NamedKey::Escape"));
        assert!(mount.contains("screen.set(Screen::Requisitions);"));
        assert!(mount.contains("screen.set(Screen::Applications);"));
        assert!(mount.contains("screen.set(Screen::Pipeline);"));
        assert!(mount.contains("rec-req-pane-list-{requisition_record_key}"));
        assert!(mount.contains("rec-app-pane-list-{application_record_key}"));
        assert!(mount.contains("rec-cand-pane-list-{candidate_record_key}"));
        assert!(mount.contains("ReqsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("AppsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("PipelineView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("erpx_ui::safe_nav_href(&list).then_some(list)"));
        assert!(mount.contains("erpx_ui::safe_nav_href(&full).then_some(full)"));
        assert!(mount.contains(
            "/holdings/{slug}{pane_scope}/people-organization/talent/records/talent_requisition/{id}/{section}"
        ));
        assert!(mount.contains(
            "/holdings/{slug}{pane_scope}/people-organization/talent/{id}/{section}"
        ));
        assert!(mount.contains(
            "/holdings/{slug}{pane_scope}/people-organization/talent/records/talent_candidate/{id}/{section}"
        ));
        assert!(mount.contains("let pane_scope = talent_scope_prefix(raw.as_deref(), &slug);"));
        assert_eq!(
            talent_scope_prefix(
                Some("/holdings/acme/people-organization/talent/app-1/overview"),
                "acme"
            ),
            ""
        );
        assert_eq!(
            talent_scope_prefix(
                Some("/holdings/acme/branches/main/people-organization/talent/app-1/overview"),
                "acme"
            ),
            "/branches/main"
        );
        assert_eq!(
            talent_scope_prefix(
                Some(
                    "/holdings/acme/departments/ops/@record/people-organization/talent/records/talent_candidate/cand-1/overview"
                ),
                "acme"
            ),
            "/departments/ops"
        );
        assert_eq!(
            talent_scope_prefix(
                Some(
                    "/holdings/acme/branches/main/departments/ops/@record/people-organization/talent/records/talent_requisition/req-1/overview?recordSection=overview#top"
                ),
                "acme"
            ),
            "/branches/main/departments/ops"
        );
        assert_eq!(
            talent_scope_prefix(
                Some("/holdings/other/branches/main/people-organization/talent/app-1/overview"),
                "acme"
            ),
            ""
        );
        assert_eq!(
            talent_scope_prefix(
                Some("/holdings/acme/branches/../people-organization/talent/app-1/overview"),
                "acme"
            ),
            ""
        );
        assert_eq!(
            talent_scope_prefix(Some("/recruit/acme/application/app-1/overview"), "acme"),
            ""
        );
        assert_eq!(talent_scope_prefix(None, "acme"), "");
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/departments/ops/people-organization/talent/app-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ApplicationSection("app-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/departments/ops/people-organization/talent/records/talent_requisition"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        assert!(mount.contains("\"Open full page\""));
        assert!(mount.contains("style { \"{FRONT_CSS}\" }"));
        let pane_at = mount.find("rec-req-pane-list-").expect("pane list");
        let port_at = mount.find("HttpRecruitPort::new").expect("scoped port");
        assert!(port_at < pane_at);
    }

    #[test]
    fn standalone_mounts_recruit_root_once_around_body_without_duplicate_main() {
        let source = include_str!("recruit.rs");
        assert!(source.contains("RecruitRoot,"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(mount.matches("RecruitRoot {").count(), 1);
        assert!(mount.contains("RecruitBody {}"));
        assert!(!mount.contains("main {"));
        let root_at = mount.find("RecruitRoot {").expect("root");
        let body_at = mount.find("fn RecruitBody").expect("body");
        let home_at = mount.find("HomeView").expect("home view");
        assert!(root_at < body_at && body_at < home_at);
        assert!(mount.contains("Screen::Home =>"));
        assert!(mount.contains("HomeView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("sign_in_required()"));
        assert!(mount.contains("Configuration unavailable"));
        assert!(mount.contains("Workspace unavailable"));
        assert!(mount.contains("Record link unavailable"));
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fpeople-organization%2Ftalent";
        let role = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/people-organization/talent".to_owned(),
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
                next: "/holdings/acme/people-organization/talent".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fpeople-organization%2Ftalent"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/branches/main/people-organization/talent".to_owned(),
                changed: false,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fdepartments%2Fops%2Fpeople-organization%2Ftalent"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/departments/ops/people-organization/talent".to_owned(),
                changed: false,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2F%40record%2Fpeople-organization%2Ftalent"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/@record/people-organization/talent".to_owned(),
                changed: false,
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
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fbranches%2Fmain%2Fpeople-organization%2Ftalent"
                .to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fdepartments%2Fops%2Fpeople-organization%2Ftalent"
                .to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Ffoo%2Fpeople-organization%2Ftalent"
                .to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fbranches%2Fother%2Fpeople-organization%2Ftalent"
                .to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fdepartments%2Fops%2Fbranches%2Fmain%2Fpeople-organization%2Ftalent"
                .to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
            format!("/holdings/acme/branches/main/choose-work-role?companyId=co-acme&next={next}"),
            format!("/holdings/acme/people-organization/talent/choose-work-role?companyId=co-acme&next={next}"),
            format!("/holdings/acme/@record/people-organization/talent/choose-work-role?companyId=co-acme&next={next}"),
            format!("/recruit/acme/choose-work-role?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign, scoped, or malformed work role link must fail closed: {raw}"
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
                    next: "/holdings/acme/people-organization/talent".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &role), None);
        assert_eq!(follow(&role, &Entry::Nav), Some((Screen::Home, None)));
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "rec-role-choice");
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
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("role.next.split('/').nth(2) != Some(slug)"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("role.company == role_company"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_at = mount.find("role.company == role_company").expect("role gate");
        assert!(gate_at < role_at);
    }

    #[test]
    fn shell_launch_continues_only_for_matching_company_and_own_holding() {
        let launch = Entry::Link(Link::Launch(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/people-organization/talent".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fpeople-organization%2Ftalent"
                        .to_owned()
                )
            ),
            launch.clone()
        );
        assert_eq!(continued_entry("acme", launch.clone(), "co-acme"), Entry::Nav);
        assert_eq!(
            continued_entry("acme", launch.clone(), "co-other"),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/people-organization/talent".to_owned(),
                changed: true,
            }))
        );
        let record_launch = entry_for(
            "acme",
            Some(
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fpeople-organization%2Ftalent%2Frecords%2Ftalent_requisition%2Freq-1"
                    .to_owned()
            ),
        );
        assert_eq!(
            continued_entry("acme", record_launch, "co-acme"),
            Entry::Link(Link::Requisition("req-1".to_owned()))
        );
        for raw in [
            "/launch".to_owned(),
            "/launch?companyId=co-acme".to_owned(),
            "/launch?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/launch?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fbranches%2Fother%2Fpeople-organization%2Ftalent"
                .to_owned(),
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fhome"
                .to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "malformed, foreign, or unsafe shell launch must fail closed: {raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &launch),
            Some((Screen::Home, Some(Link::Launch(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/people-organization/talent".to_owned(),
                changed: false,
            }))))
        );
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn launch_entry_for(slug: &str, query: Option<&str>)"));
        assert!(production.contains("fn continued_entry(slug: &str, entry: Entry, company: &str)"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("continued_entry(&slug, entry_for(&slug, raw.clone()), &role_company)"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let continued_at = mount.find("continued_entry(&slug").expect("launch continuation");
        assert!(gate_at < continued_at);
    }

    #[test]
    fn recruit_upload_url_guard_allows_only_the_scoped_upload_content_path() {
        let base = "https://acme.example.test";
        let good = "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/content";
        assert!(recruit_upload_ok(base, "acme", good));
        assert!(recruit_upload_ok(
            "https://acme.example.test/",
            "acme",
            good
        ));
        for denied in [
            "https://evil.example.test/api/v1/holdings/acme/uploads/intent-1/content",
            "https://acme.example.test/api/v1/holdings/other/uploads/intent-1/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/other",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/content?x=1",
            "https://acme.example.test/api/v1/holdings/acme/uploads//intent-1/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/extra/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/../content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/%2e%2e/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent%2f1/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent%5c1/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent 1/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent@evil/content",
            "https://acme.example.test\\api\\v1\\holdings\\acme\\uploads\\intent-1\\content",
            "https://acme.example.test/api/v1/holdings/acme/talent/intent-1/content",
            "",
        ] {
            assert!(!recruit_upload_ok(base, "acme", denied), "{denied}");
        }
        use erpx_recruit_product_ui::BytesTransport as _;
        let bytes = recruit_bytes(base.to_owned(), "acme".to_owned());
        assert_eq!(
            bytes
                .put_bytes(
                    "https://evil.example.test/api/v1/holdings/acme/uploads/intent-1/content",
                    &[],
                    b"%PDF-1.7",
                )
                .err(),
            Some("document upload URL refused".to_owned())
        );
    }

    #[test]
    fn standalone_requisition_deep_link_opens_detail_after_gate_and_gate_only_when_signed_out() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        let plain = entry_for(
            "acme",
            Some("/recruit/acme/requisition/req-1".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &plain),
            Some((
                Screen::Requisition,
                Some(Link::Requisition("req-1".to_owned()))
            ))
        );
        let sectioned = entry_for(
            "acme",
            Some("/recruit/acme/requisition/req-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some((
                Screen::Requisition,
                Some(Link::RequisitionSection("req-1".to_owned(), "overview"))
            ))
        );
        let bogus = entry_for(
            "acme",
            Some("/recruit/acme/requisition/req-1/history".to_owned()),
        );
        assert_eq!(bogus, Entry::Nav);
        assert_eq!(follow(&plain, &bogus), Some((Screen::Home, None)));
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("RequisitionRecord(port.0, slug, id)"));
        assert!(production.contains("RequisitionRecordSection(port.0, slug, id, section)"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let sign_in_at = mount.find("sign_in_required()").expect("sign-in gate");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpRecruitPort::new").expect("port");
        let detail_at = mount
            .find("ReqView { port: view.clone(), slug: slug.clone(), id: id.clone() }")
            .expect("requisition detail");
        assert!(sign_in_at < gate_at && gate_at < port_at && port_at < detail_at);
    }

    #[test]
    fn standalone_mount_gates_pipeline_application_candidate_and_privacy_before_any_fetch() {
        assert_eq!(gate(None), Gate::SignInRequired);
        for (raw, screen, link) in [
            (
                "/recruit/acme/application/app-1",
                Screen::Application,
                Link::Application("app-1".to_owned()),
            ),
            (
                "/recruit/acme/candidate/cand-1",
                Screen::Candidate,
                Link::Candidate("cand-1".to_owned()),
            ),
            (
                "/recruit/acme/privacy/cand-1",
                Screen::Privacy,
                Link::Privacy("cand-1".to_owned()),
            ),
        ] {
            let linked = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(follow(&Entry::Nav, &linked), Some((screen, Some(link))));
        }
        let source = include_str!("recruit.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("CandidatePipeline(port.0, slug)"));
        assert!(production.contains("ApplicationRecord(port.0, slug, id)"));
        assert!(production.contains("CandidateRecord(port.0, slug, id)"));
        assert!(production.contains("CandidatePrivacyRecord(port.0, slug, candidate_id)"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpRecruitPort::new").expect("port");
        assert!(gate_at < port_at);
        for view in [
            "PipelineView { port: view.clone(), slug: slug.clone() }",
            "AppView { port: view.clone(), slug: slug.clone(), id: id.clone() }",
            "CandidateView { port: view.clone(), slug: slug.clone(), id: id.clone() }",
            "PrivacyView { port: view.clone(), slug: slug.clone(), candidate_id: id.clone() }",
        ] {
            let view_at = mount.find(view).expect("tab view");
            assert!(port_at < view_at, "{view}");
        }
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn recruit_bytes_scoped_put_is_typed_unavailable_on_native() {
        use erpx_recruit_product_ui::BytesTransport as _;
        let base = "https://acme.example.test";
        let scoped = "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/content";
        assert!(recruit_upload_ok(base, "acme", scoped));
        let bytes = recruit_bytes(base.to_owned(), "acme".to_owned());
        assert_eq!(
            bytes.put_bytes(scoped, &[], b"%PDF-1.7").err(),
            Some("document upload unavailable on this client".to_owned())
        );
    }
}
