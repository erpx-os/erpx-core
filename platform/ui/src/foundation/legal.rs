use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::query::encode_part;
use super::{
    Row, blocked_transport, client_transport, held_context, pct_decode, with_selector_header,
};

#[derive(Clone)]
pub(super) struct LegalPort(pub(super) Arc<dyn erpx_legal_product_ui::LegalPort>);

impl PartialEq for LegalPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_legal_port(
    held: Option<erpx_client::Context>,
    user_id: Option<String>,
) -> LegalPort {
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
    let mut http = erpx_legal_product_ui::HttpLegalPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    if let Some(user_id) = user_id {
        http = http.with_context_user(user_id);
    }
    LegalPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LegalScreen {
    Home,
    Deadlines,
    Mine,
    Citations,
    Citation,
    Knowledge,
    Laws,
    Thailand,
    Reports,
    Releases,
    Requests,
    Matters,
    Contracts,
    Kinds,
    Create,
    Record,
}

pub(super) fn legal_id(text: &str) -> Option<String> {
    erpx_legal_product_ui::checked_target(text)
}

#[cfg(test)]
#[test]
fn legal_id_trims_and_rejects_blank_control_or_overlong_text() {
    assert_eq!(legal_id("  r1  "), Some("r1".to_owned()));
    assert_eq!(legal_id(""), None);
    assert_eq!(legal_id("   "), None);
    assert_eq!(legal_id("r\n1"), None);
    assert_eq!(legal_id(&"x".repeat(200)), Some("x".repeat(200)));
    assert_eq!(legal_id(&"x".repeat(201)), None);
}

#[component]
pub(super) fn LegalKindSectionView(port: LegalPort, slug: String, kind: &'static str, id: String, section: String) -> Element {
    erpx_legal_product_ui::KindSectionRecord(port.0, slug, kind, id, section)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LegalLink {
    Citation(String, String),
    Record(&'static str, String),
    Section(&'static str, String, &'static str),
    BadSection(&'static str, String, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LegalEntry {
    Nav,
    Tab(LegalScreen),
    KindList(&'static str),
    Link(LegalLink),
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LegalNav {
    pub(super) screen: LegalScreen,
    pub(super) kind: Option<&'static str>,
    pub(super) record: Option<String>,
    pub(super) citation: Option<(String, String)>,
    pub(super) section: Option<String>,
}

pub(super) fn legal_id_ok(id: &str) -> bool {
    erpx_legal_product_ui::checked_target(id).as_deref() == Some(id)
        && !id.chars().any(char::is_whitespace)
        && id != "."
        && id != ".."
        && !id.contains('/')
        && !id.contains('\\')
}

pub(super) fn legal_record_entry(kind: &'static str, id: String, section: Option<&'static str>) -> LegalEntry {
    match section {
        Some(section) => LegalEntry::Link(LegalLink::Section(kind, id, section)),
        None => LegalEntry::Link(LegalLink::Record(kind, id)),
    }
}

pub(super) fn legal_section_query_raw(raw: &str) -> Result<Option<String>, ()> {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return Ok(None);
    };
    let mut section = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = pct_decode(name).ok_or(())?;
        if name != "section" && name != "recordSection" {
            continue;
        }
        if section.is_some() {
            return Err(());
        }
        let value = pct_decode(value).ok_or(())?;
        if value.is_empty() {
            return Err(());
        }
        section = Some(value);
    }
    Ok(section)
}

pub(super) fn legal_record_query_entry(kind: &'static str, id: String, raw: &str) -> LegalEntry {
    let section = match legal_section_query_raw(raw) {
        Ok(section) => section,
        Err(()) => return LegalEntry::Unavailable,
    };
    match section {
        None => legal_record_entry(kind, id, None),
        Some(section) => match erpx_legal_product_ui::record_section(&section) {
            Some(valid) => legal_record_entry(kind, id, Some(valid)),
            None => LegalEntry::Link(LegalLink::BadSection(kind, id, section)),
        },
    }
}

pub(super) fn legal_section_path_entry(
    kind: &'static str,
    id: String,
    section: String,
    raw: &str,
) -> LegalEntry {
    if section.is_empty() {
        return LegalEntry::Unavailable;
    }
    match legal_section_query_raw(raw) {
        Ok(None) => {}
        Ok(Some(query)) if query == section => {}
        _ => return LegalEntry::Unavailable,
    }
    match erpx_legal_product_ui::record_section(&section) {
        Some(valid) => LegalEntry::Link(LegalLink::Section(kind, id, valid)),
        None => LegalEntry::Link(LegalLink::BadSection(kind, id, section)),
    }
}

pub(super) fn legal_citation_as_of(raw: &str) -> Result<String, ()> {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return Ok(String::new());
    };
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = pct_decode(name).ok_or(())?;
        if name != "asOf" {
            continue;
        }
        if found.is_some() {
            return Err(());
        }
        let value = pct_decode(value).ok_or(())?;
        if !value.is_empty() && !erpx_legal_product_ui::valid_citation_date(&value) {
            return Err(());
        }
        found = Some(value);
    }
    Ok(found.unwrap_or_default())
}

pub(super) fn legal_citation_entry(id: String, raw: &str) -> LegalEntry {
    match legal_citation_as_of(raw) {
        Ok(as_of) => LegalEntry::Link(LegalLink::Citation(id, as_of)),
        Err(()) => LegalEntry::Unavailable,
    }
}

pub(super) fn legal_tab(tail: &str) -> Option<LegalScreen> {
    match tail {
        "deadlines" => Some(LegalScreen::Deadlines),
        "mine" => Some(LegalScreen::Mine),
        "citations" => Some(LegalScreen::Citations),
        "knowledge" => Some(LegalScreen::Knowledge),
        "laws" => Some(LegalScreen::Laws),
        "thailand" => Some(LegalScreen::Thailand),
        "reports" => Some(LegalScreen::Reports),
        "release" => Some(LegalScreen::Releases),
        _ => None,
    }
}

pub(super) fn legal_query_entry(raw: &str) -> LegalEntry {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return LegalEntry::Nav;
    };
    let mut record: Option<Option<String>> = None;
    let mut kind: Option<Option<String>> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(name) = pct_decode(name) else {
            continue;
        };
        match name.as_str() {
            "record" => {
                if record.is_some() {
                    return LegalEntry::Unavailable;
                }
                record = Some(pct_decode(value));
            }
            "kind" => {
                if kind.is_some() {
                    return LegalEntry::Unavailable;
                }
                kind = Some(pct_decode(value));
            }
            _ => {}
        }
    }
    let known = |value: &str| {
        erpx_legal_product_ui::KINDS
            .iter()
            .copied()
            .find(|known| *known == value)
    };
    match (record, kind) {
        (None, None) => LegalEntry::Nav,
        (None, Some(None)) => LegalEntry::Unavailable,
        (None, Some(Some(value))) => known(&value).map_or(LegalEntry::Unavailable, LegalEntry::KindList),
        (Some(_), None) | (Some(None), Some(_)) | (Some(Some(_)), Some(None)) => LegalEntry::Unavailable,
        (Some(Some(id)), Some(Some(value))) => {
            let Some(kind) = known(&value) else {
                return LegalEntry::Unavailable;
            };
            if !legal_id_ok(&id) {
                return LegalEntry::Unavailable;
            }
            legal_record_query_entry(kind, id, raw)
        }
    }
}

pub(super) fn legal_entry(slug: &str, raw: Option<String>) -> LegalEntry {
    let Some(raw) = raw else {
        return LegalEntry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/holdings/") {
        return legal_canonical_entry(path, slug, &raw);
    }
    if !path.starts_with("/legal/") {
        return LegalEntry::Nav;
    }
    if slug.is_empty() {
        return LegalEntry::Unavailable;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "legal" && parts[2] == slug {
        return legal_query_entry(&raw);
    }
    if parts.len() == 4 && parts[0] == "" && parts[1] == "legal" && parts[2] == slug {
        let Some(tail) = pct_decode(parts[3]) else {
            return LegalEntry::Unavailable;
        };
        if let Some(kind) = erpx_legal_product_ui::KINDS
            .iter()
            .copied()
            .find(|known| *known == tail)
        {
            return LegalEntry::KindList(kind);
        }
        return legal_tab(&tail).map_or(LegalEntry::Unavailable, LegalEntry::Tab);
    }
    if parts.len() == 6 && parts[0] == "" && parts[1] == "legal" && parts[2] == slug {
        let Some(kind_raw) = pct_decode(parts[3]) else {
            return LegalEntry::Unavailable;
        };
        let Some(id) = pct_decode(parts[4]) else {
            return LegalEntry::Unavailable;
        };
        let Some(section_raw) = pct_decode(parts[5]) else {
            return LegalEntry::Unavailable;
        };
        if !legal_id_ok(&id) {
            return LegalEntry::Unavailable;
        }
        let Some(kind) = erpx_legal_product_ui::KINDS
            .iter()
            .copied()
            .find(|known| *known == kind_raw)
        else {
            return LegalEntry::Unavailable;
        };
        return legal_section_path_entry(kind, id, section_raw, &raw);
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "legal" || parts[2] != slug {
        return LegalEntry::Unavailable;
    }
    let Some(kind_raw) = pct_decode(parts[3]) else {
        return LegalEntry::Unavailable;
    };
    let Some(id) = pct_decode(parts[4]) else {
        return LegalEntry::Unavailable;
    };
    if !legal_id_ok(&id) {
        return LegalEntry::Unavailable;
    }
    match kind_raw.as_str() {
        "citation" | "citations" => legal_citation_entry(id, &raw),
        kind if erpx_legal_product_ui::valid_kind(kind) => {
            let kind = erpx_legal_product_ui::KINDS
                .iter()
                .copied()
                .find(|known| *known == kind)
                .unwrap_or("request");
            legal_record_query_entry(kind, id, &raw)
        }
        _ => LegalEntry::Unavailable,
    }
}

pub(super) fn legal_scope_segment_ok(value: &str) -> bool {
    !value.is_empty()
        && !value.contains('%')
        && value != "."
        && value != ".."
        && erpx_legal_product_ui::checked_target(value).as_deref() == Some(value)
        && !value.chars().any(char::is_whitespace)
}

pub(super) fn legal_canonical_entry(path: &str, slug: &str, raw: &str) -> LegalEntry {
    let parts: Vec<&str> = path.split('/').collect();
    let Some(services_at) = (3..parts.len().saturating_sub(1))
        .find(|&index| parts[index] == "services" && parts[index + 1] == "legal")
    else {
        return LegalEntry::Nav;
    };
    if slug.is_empty() || parts[2] != slug {
        return LegalEntry::Unavailable;
    }
    let scope = &parts[3..services_at];
    let scope_core: &[&str] = match scope.last() {
        Some(&"@record") => &scope[..scope.len() - 1],
        _ => scope,
    };
    let scope_ok = match scope_core {
        [] => true,
        ["branches", branch] => legal_scope_segment_ok(branch),
        ["departments", department] => legal_scope_segment_ok(department),
        ["branches", branch, "departments", department] => {
            legal_scope_segment_ok(branch) && legal_scope_segment_ok(department)
        }
        _ => false,
    };
    if !scope_ok {
        return LegalEntry::Unavailable;
    }
    let kind_at = services_at + 2;
    if parts.len() == kind_at {
        return legal_query_entry(raw);
    }
    if parts.len() == kind_at + 1 {
        let Some(tail) = pct_decode(parts[kind_at]) else {
            return LegalEntry::Unavailable;
        };
        if let Some(kind) = erpx_legal_product_ui::KINDS
            .iter()
            .copied()
            .find(|known| *known == tail)
        {
            return LegalEntry::KindList(kind);
        }
        return legal_tab(&tail).map_or(LegalEntry::Unavailable, LegalEntry::Tab);
    }
    let id_at = kind_at + 1;
    if parts.len() > id_at + 2 {
        return LegalEntry::Unavailable;
    }
    let Some(kind_raw) = pct_decode(parts[kind_at]) else {
        return LegalEntry::Unavailable;
    };
    let Some(id) = pct_decode(parts[id_at]) else {
        return LegalEntry::Unavailable;
    };
    if !legal_id_ok(&id) {
        return LegalEntry::Unavailable;
    }
    let section = parts.get(id_at + 1).copied();
    match kind_raw.as_str() {
        "citation" | "citations" => {
            if section.is_some() {
                LegalEntry::Unavailable
            } else {
                legal_citation_entry(id, raw)
            }
        }
        _ => {
            let Some(kind) = erpx_legal_product_ui::KINDS
                .iter()
                .copied()
                .find(|known| *known == kind_raw)
            else {
                return LegalEntry::Unavailable;
            };
            match section {
                Some(section) => {
                    let Some(section) = pct_decode(section) else {
                        return LegalEntry::Unavailable;
                    };
                    legal_section_path_entry(kind, id, section, raw)
                }
                None => legal_record_query_entry(kind, id, raw),
            }
        }
    }
}

pub(super) fn legal_follow(prev: &LegalEntry, next: &LegalEntry) -> Option<LegalNav> {
    if prev == next {
        return None;
    }
    match next {
        LegalEntry::Unavailable => None,
        LegalEntry::Nav => Some(LegalNav {
            screen: LegalScreen::Home,
            kind: None,
            record: None,
            citation: None,
            section: None,
        }),
        LegalEntry::Tab(tab) => Some(LegalNav {
            screen: *tab,
            kind: None,
            record: None,
            citation: None,
            section: None,
        }),
        LegalEntry::KindList(kind) => Some(LegalNav {
            screen: LegalScreen::Kinds,
            kind: Some(*kind),
            record: None,
            citation: None,
            section: None,
        }),
        LegalEntry::Link(LegalLink::Citation(id, as_of)) => Some(LegalNav {
            screen: LegalScreen::Citation,
            kind: Some("request"),
            record: None,
            citation: Some((id.clone(), as_of.clone())),
            section: None,
        }),
        LegalEntry::Link(LegalLink::Record(kind, id)) => Some(LegalNav {
            screen: LegalScreen::Record,
            kind: Some(*kind),
            record: Some(id.clone()),
            citation: None,
            section: None,
        }),
        LegalEntry::Link(LegalLink::Section(kind, id, section)) => Some(LegalNav {
            screen: LegalScreen::Record,
            kind: Some(*kind),
            record: Some(id.clone()),
            citation: None,
            section: Some((*section).to_owned()),
        }),
        LegalEntry::Link(LegalLink::BadSection(kind, id, section)) => Some(LegalNav {
            screen: LegalScreen::Record,
            kind: Some(*kind),
            record: Some(id.clone()),
            citation: None,
            section: Some(section.clone()),
        }),
    }
}

pub(super) fn legal_list_nav(entry: &LegalEntry) -> Option<LegalNav> {
    match entry {
        LegalEntry::Tab(LegalScreen::Requests) => Some(LegalNav {
            screen: LegalScreen::Requests,
            kind: Some("request"),
            record: None,
            citation: None,
            section: None,
        }),
        LegalEntry::Tab(LegalScreen::Matters) => Some(LegalNav {
            screen: LegalScreen::Matters,
            kind: Some("matter"),
            record: None,
            citation: None,
            section: None,
        }),
        LegalEntry::Tab(LegalScreen::Contracts) => Some(LegalNav {
            screen: LegalScreen::Contracts,
            kind: Some("contract"),
            record: None,
            citation: None,
            section: None,
        }),
        LegalEntry::KindList(kind) => Some(LegalNav {
            screen: LegalScreen::Kinds,
            kind: Some(*kind),
            record: None,
            citation: None,
            section: None,
        }),
        _ => None,
    }
}

pub(super) fn legal_drawer_for(prev: &LegalEntry, next: &LegalEntry) -> Option<LegalNav> {
    if prev == next {
        return None;
    }
    let back = legal_list_nav(prev)?;
    let LegalEntry::Link(link) = next else {
        return None;
    };
    let kind = match link {
        LegalLink::Citation(..) => return None,
        LegalLink::Record(kind, _) => *kind,
        LegalLink::Section(kind, _, _) => *kind,
        LegalLink::BadSection(kind, _, _) => *kind,
    };
    (back.kind == Some(kind)).then_some(back)
}

pub(super) fn legal_link_kind(link: &LegalLink) -> Option<&'static str> {
    match link {
        LegalLink::Citation(..) => None,
        LegalLink::Record(kind, _) => Some(*kind),
        LegalLink::Section(kind, _, _) => Some(*kind),
        LegalLink::BadSection(kind, _, _) => Some(*kind),
    }
}

pub(super) fn legal_drawer_screen(screen: LegalScreen, kind: &'static str, next: &LegalEntry) -> Option<LegalNav> {
    let LegalEntry::Link(link) = next else {
        return None;
    };
    let (screen, kind) = match screen {
        LegalScreen::Requests => (LegalScreen::Requests, "request"),
        LegalScreen::Matters => (LegalScreen::Matters, "matter"),
        LegalScreen::Contracts => (LegalScreen::Contracts, "contract"),
        LegalScreen::Kinds => (LegalScreen::Kinds, kind),
        _ => return None,
    };
    (legal_link_kind(link) == Some(kind)).then_some(LegalNav {
        screen,
        kind: Some(kind),
        record: None,
        citation: None,
        section: None,
    })
}

pub(super) fn legal_drawer_next(
    current: &Option<LegalNav>,
    prev: &LegalEntry,
    next: &LegalEntry,
    screen: LegalScreen,
    kind: &'static str,
) -> Option<LegalNav> {
    if matches!(prev, LegalEntry::Link(_)) {
        if let (Some(back), LegalEntry::Link(link)) = (current, next) {
            if back.kind == legal_link_kind(link) {
                return Some(back.clone());
            }
        }
    }
    legal_drawer_for(prev, next).or_else(|| legal_drawer_screen(screen, kind, next))
}

pub(super) const LEGAL_DRAWER_ID: &str = "legal-drawer";

#[cfg(target_arch = "wasm32")]
pub(super) fn legal_trap_focus(reverse: bool) {
    document::eval(&format!(
        "(()=>{{const root=document.getElementById({LEGAL_DRAWER_ID:?});if(!root)return;const items=[...root.querySelectorAll('a[href],button:not([disabled]),input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex=\"-1\"])')].filter(el=>el.offsetParent!==null);if(!items.length)return;const at=items.indexOf(document.activeElement);const next={reverse}?(at<=0?items.length-1:at-1):(at<0||at>=items.length-1?0:at+1);items[next].focus();}})();"
    ));
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn legal_trap_focus(_reverse: bool) {}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn legal_synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = setting("ERPX_LEGAL_REQUEST_ID").and_then(|value| legal_id(&value)) {
        return Some(format!("/legal/{slug}/request/{id}"));
    }
    if let Some(id) = setting("ERPX_LEGAL_MATTER_ID").and_then(|value| legal_id(&value)) {
        return Some(format!("/legal/{slug}/matter/{id}"));
    }
    setting("ERPX_LEGAL_CONTRACT_ID")
        .and_then(|value| legal_id(&value))
        .map(|id| format!("/legal/{slug}/contract/{id}"))
}

pub(super) fn legal_raw_route(slug: &str) -> Option<String> {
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
        if let Some(route) = setting("ERPX_LEGAL_ROUTE") {
            return Some(route);
        }
        legal_synthesized_route(slug)
    }
}

#[cfg(test)]
#[test]
fn legal_entry_links_open_typed_records_and_sections_in_the_matching_workspace() {
    assert_eq!(legal_entry("acme", None), LegalEntry::Nav);
    assert_eq!(legal_entry("acme", Some("/".to_owned())), LegalEntry::Nav);
    assert_eq!(legal_entry("acme", Some("/nowhere".to_owned())), LegalEntry::Nav);
    assert_eq!(legal_entry("acme", Some("/legal/acme".to_owned())), LegalEntry::Nav);
    for (raw, kind, id) in [
        ("/legal/acme/request/r1", "request", "r1"),
        ("/legal/acme/matter/m1", "matter", "m1"),
        ("/legal/acme/contract/c1", "contract", "c1"),
        ("/legal/acme/obligation/o1", "obligation", "o1"),
        ("/legal/acme/rule/r1", "rule", "r1"),
        ("/legal/acme/template/t1", "template", "t1"),
        ("/legal/acme/request/r1?tab=docs", "request", "r1"),
    ] {
        assert_eq!(
            legal_entry("acme", Some(raw.to_owned())),
            LegalEntry::Link(LegalLink::Record(kind, id.to_owned())),
            "{raw}"
        );
    }
    assert_eq!(
        legal_entry("acme", Some("/legal/acme?record=r1&kind=request".to_owned())),
        LegalEntry::Link(LegalLink::Record("request", "r1".to_owned()))
    );
    assert_eq!(
        legal_entry("acme", Some("/legal/acme/citation/c9".to_owned())),
        LegalEntry::Link(LegalLink::Citation("c9".to_owned(), String::new()))
    );
    for raw in [
        "/legal/acme/citations/c9?asOf=2026-01-01",
        "/legal/acme/citation/c9?tab=source&asOf=2026-01-01",
        "/legal/acme/citations/c9?asOf=2026-01-01#top",
        "/holdings/acme/services/legal/citations/c9?asOf=2026-01-01",
        "/holdings/acme/branches/main/departments/ops/@record/services/legal/citation/c9?asOf=2026-01-01",
    ] {
        assert_eq!(
            legal_entry("acme", Some(raw.to_owned())),
            LegalEntry::Link(LegalLink::Citation(
                "c9".to_owned(),
                "2026-01-01".to_owned()
            )),
            "{raw}"
        );
    }
    assert_eq!(
        legal_entry("acme", Some("/legal/acme/citations/c9?asOf=".to_owned())),
        LegalEntry::Link(LegalLink::Citation("c9".to_owned(), String::new()))
    );
    for raw in [
        "/legal/acme/request/r1/bogus",
        "/legal/acme/request/r1/bogus?section=bogus",
        "/legal/acme/request/r1?section=bogus",
        "/legal/acme?record=r1&kind=request&section=bogus",
        "/holdings/acme/services/legal/request/r1/bogus",
        "/holdings/acme/services/legal/request/r1?recordSection=bogus",
    ] {
        assert_eq!(
            legal_entry("acme", Some(raw.to_owned())),
            LegalEntry::Link(LegalLink::BadSection(
                "request",
                "r1".to_owned(),
                "bogus".to_owned()
            )),
            "{raw}"
        );
    }
    let bad_section = legal_entry("acme", Some("/legal/acme/request/r1/bogus".to_owned()));
    assert_eq!(
        legal_follow(&LegalEntry::Nav, &bad_section),
        Some(LegalNav {
            screen: LegalScreen::Record,
            kind: Some("request"),
            record: Some("r1".to_owned()),
            citation: None,
            section: Some("bogus".to_owned()),
        })
    );
    assert_eq!(
        legal_entry("acme", Some("/legal/acme/rule".to_owned())),
        LegalEntry::KindList("rule")
    );
    assert_eq!(
        legal_entry(
            "acme",
            Some("/legal/acme/deadlines".to_owned())
        ),
        LegalEntry::Tab(LegalScreen::Deadlines)
    );
    assert_eq!(
        legal_entry("acme", Some("/legal/acme/release".to_owned())),
        LegalEntry::Tab(LegalScreen::Releases)
    );
    for (raw, kind, id, section) in [
        ("/legal/acme/request/r1/holds", "request", "r1", "holds"),
        ("/legal/acme/rule/r1/holds", "rule", "r1", "holds"),
        ("/legal/acme/template/t1/overview", "template", "t1", "overview"),
        ("/legal/acme/request/r1?section=holds", "request", "r1", "holds"),
        ("/legal/acme/request/r1?recordSection=holds", "request", "r1", "holds"),
        ("/legal/acme/request/r1/holds?section=holds", "request", "r1", "holds"),
        (
            "/legal/acme?record=m1&kind=matter&section=documents",
            "matter",
            "m1",
            "documents",
        ),
        ("/holdings/acme/services/legal/request/r1/holds", "request", "r1", "holds"),
        ("/holdings/acme/@record/services/legal/rule/r1/holds", "rule", "r1", "holds"),
        (
            "/holdings/acme/branches/main/departments/ops/@record/services/legal/request/r1?section=documents",
            "request",
            "r1",
            "documents",
        ),
    ] {
        assert_eq!(
            legal_entry("acme", Some(raw.to_owned())),
            LegalEntry::Link(LegalLink::Section(kind, id.to_owned(), section)),
            "{raw}"
        );
    }
    assert_eq!(
        legal_entry(
            "acme",
            Some("/holdings/acme/services/legal/request/r1".to_owned())
        ),
        LegalEntry::Link(LegalLink::Record("request", "r1".to_owned()))
    );
    assert_eq!(
        legal_entry(
            "acme",
            Some("/holdings/acme/services/legal/citations/c9".to_owned())
        ),
        LegalEntry::Link(LegalLink::Citation("c9".to_owned(), String::new()))
    );
    assert_eq!(
        legal_entry("acme", Some("/legal/acme/request/r%31".to_owned())),
        LegalEntry::Link(LegalLink::Record("request", "r1".to_owned()))
    );
    assert_eq!(
        legal_entry("acme", Some("/legal/acme/req%75est/r1".to_owned())),
        LegalEntry::Link(LegalLink::Record("request", "r1".to_owned()))
    );
    assert_eq!(
        legal_entry("acme", Some("/legal/acme/request/r1/h%6Flds".to_owned())),
        LegalEntry::Link(LegalLink::Section("request", "r1".to_owned(), "holds"))
    );
    assert_eq!(
        legal_entry("acme", Some("/legal/acme/dead%6Cines".to_owned())),
        LegalEntry::Tab(LegalScreen::Deadlines)
    );
    assert_eq!(
        legal_entry(
            "acme",
            Some("/holdings/acme/services/legal?record=r1&kind=request&section=holds".to_owned())
        ),
        LegalEntry::Link(LegalLink::Section("request", "r1".to_owned(), "holds"))
    );
    assert_eq!(
        legal_entry(
            "acme",
            Some("/holdings/acme/services/legal?record=m1&kind=matter".to_owned())
        ),
        LegalEntry::Link(LegalLink::Record("matter", "m1".to_owned()))
    );
    let sectioned = legal_entry("acme", Some("/legal/acme/request/r1/holds".to_owned()));
    assert_eq!(
        legal_follow(&LegalEntry::Nav, &sectioned),
        Some(LegalNav {
            screen: LegalScreen::Record,
            kind: Some("request"),
            record: Some("r1".to_owned()),
            citation: None,
            section: Some("holds".to_owned()),
        })
    );
    let plain = legal_entry("acme", Some("/legal/acme/request/r1".to_owned()));
    assert_eq!(
        legal_follow(&sectioned, &plain).map(|nav| nav.section),
        Some(None)
    );
    let citation = legal_entry("acme", Some("/legal/acme/citation/c9".to_owned()));
    assert_eq!(
        legal_follow(&LegalEntry::Nav, &citation),
        Some(LegalNav {
            screen: LegalScreen::Citation,
            kind: Some("request"),
            record: None,
            citation: Some(("c9".to_owned(), String::new())),
            section: None,
        })
    );
    let dated_citation = legal_entry(
        "acme",
        Some("/legal/acme/citations/c9?asOf=2026-01-01".to_owned()),
    );
    assert_eq!(
        legal_follow(&LegalEntry::Nav, &dated_citation).map(|nav| nav.citation),
        Some(Some(("c9".to_owned(), "2026-01-01".to_owned())))
    );
    assert_eq!(
        legal_follow(
            &LegalEntry::Link(LegalLink::Record("request", "r1".to_owned())),
            &citation
        ),
        Some(LegalNav {
            screen: LegalScreen::Citation,
            kind: Some("request"),
            record: None,
            citation: Some(("c9".to_owned(), String::new())),
            section: None,
        })
    );
    assert_eq!(
        legal_follow(&citation, &plain).map(|nav| nav.citation),
        Some(None)
    );
}

#[cfg(test)]
#[test]
fn legal_entry_fails_closed_on_unscoped_or_malformed_record_links() {
    for raw in [
        "/legal/other/request/r1",
        "/legal/other/request/r1/holds",
        "/holdings/other/services/legal/request/r1",
        "/holdings//services/legal/request/r1",
        "/legal/acme/bogus/r1",
        "/legal/acme/request/r1/bogus?section=holds",
        "/legal/acme/request/r1/bogus?section=bogus&section=bogus",
        "/legal/acme/request/r1?section=",
        "/legal/acme/request/r1?section=bogus&section=bogus",
        "/legal/acme/citations/c9?asOf=2026-02-30",
        "/legal/acme/citations/c9?asOf=2026-13-01",
        "/legal/acme/citations/c9?asOf=2026-1-1",
        "/legal/acme/citations/c9?asOf=not-a-date",
        "/legal/acme/citations/c9?asOf=%zz",
        "/legal/acme/citations/c9?asOf=2026-01-01&asOf=2026-01-02",
        "/legal/acme/citations/c9?asOf=2026-01-01&%61sOf=2026-01-01",
        "/holdings/acme/services/legal/citations/c9?asOf=2026-02-29",
        "/legal/acme/citations/c9/holds",
        "/legal/acme/request/has space",
        "/legal/acme/request/",
        "/legal/acme/request/r1/holds/extra",
        "/legal/acme?record=r1",
        "/legal/acme?record=r1&kind=bogus",
        "/legal/acme/request/r1?section=holds&section=holds",
        "/legal/acme/request/r1?recordSection=holds&section=holds",
        "/legal/acme/request/r1?section=%zz",
        "/legal/acme/request/r1/holds?section=documents",
        "/holdings/acme/services/legal/request/%2e%2e",
        "/holdings/acme/services/legal/request/r%2f1",
        "/holdings/acme/services/legal/request/r1/holds/extra",
        "/holdings/acme/bogus/services/legal/request/r1",
        "/legal/acme/request/r%2f1",
        "/legal/acme/request/r%201",
        "/legal/acme/request/r%zz",
        "/holdings/acme/services/legal?record=r1",
        "/holdings/acme/services/legal?record=r1&kind=bogus",
    ] {
        assert_eq!(
            legal_entry("acme", Some(raw.to_owned())),
            LegalEntry::Unavailable,
            "{raw}"
        );
    }
    let list = legal_entry(
        "acme",
        Some("/holdings/acme/services/legal/compliance".to_owned()),
    );
    assert_eq!(list, LegalEntry::KindList("compliance"));
    let sectioned = legal_entry(
        "acme",
        Some("/holdings/acme/@record/services/legal/compliance/k1/overview".to_owned()),
    );
    assert_eq!(
        legal_drawer_for(&list, &sectioned),
        Some(LegalNav {
            screen: LegalScreen::Kinds,
            kind: Some("compliance"),
            record: None,
            citation: None,
            section: None,
        })
    );
    assert_eq!(
        legal_drawer_for(
            &LegalEntry::Tab(LegalScreen::Requests),
            &LegalEntry::Link(LegalLink::Record("request", "r1".to_owned()))
        ),
        Some(LegalNav {
            screen: LegalScreen::Requests,
            kind: Some("request"),
            record: None,
            citation: None,
            section: None,
        })
    );
    assert_eq!(
        legal_drawer_for(
            &LegalEntry::Tab(LegalScreen::Requests),
            &LegalEntry::Link(LegalLink::BadSection(
                "request",
                "r1".to_owned(),
                "bogus".to_owned()
            ))
        ),
        Some(LegalNav {
            screen: LegalScreen::Requests,
            kind: Some("request"),
            record: None,
            citation: None,
            section: None,
        })
    );
    for (prev, next) in [
        (LegalEntry::Nav, sectioned.clone()),
        (
            list.clone(),
            LegalEntry::Link(LegalLink::Record("matter", "m1".to_owned())),
        ),
        (
            LegalEntry::Tab(LegalScreen::Requests),
            LegalEntry::Link(LegalLink::Citation("c9".to_owned(), String::new())),
        ),
        (list.clone(), list.clone()),
        (list.clone(), LegalEntry::Unavailable),
    ] {
        assert_eq!(legal_drawer_for(&prev, &next), None, "{prev:?} -> {next:?}");
    }
    let open = legal_drawer_for(&list, &sectioned);
    let related = legal_entry(
        "acme",
        Some("/holdings/acme/@record/services/legal/compliance/k2/overview".to_owned()),
    );
    assert_eq!(
        legal_drawer_next(&open, &sectioned, &related, LegalScreen::Record, "compliance"),
        open.clone()
    );
    let plain_license = legal_entry(
        "acme",
        Some("/holdings/acme/@record/services/legal/license/l1".to_owned()),
    );
    assert_eq!(
        legal_drawer_next(
            &open,
            &sectioned,
            &plain_license,
            LegalScreen::Record,
            "compliance"
        ),
        None
    );
    assert_eq!(
        legal_drawer_next(&open, &sectioned, &list, LegalScreen::Record, "compliance"),
        None
    );
    assert_eq!(
        legal_drawer_next(
            &None,
            &LegalEntry::Nav,
            &related,
            LegalScreen::Kinds,
            "compliance"
        ),
        Some(LegalNav {
            screen: LegalScreen::Kinds,
            kind: Some("compliance"),
            record: None,
            citation: None,
            section: None,
        })
    );
    assert_eq!(
        legal_drawer_screen(
            LegalScreen::Requests,
            "request",
            &LegalEntry::Link(LegalLink::Record("matter", "m1".to_owned()))
        ),
        None
    );
    assert_eq!(
        legal_drawer_screen(
            LegalScreen::Contracts,
            "compliance",
            &legal_entry(
                "acme",
                Some("/holdings/acme/@record/services/legal/contract/c1/holds".to_owned())
            )
        ),
        Some(LegalNav {
            screen: LegalScreen::Contracts,
            kind: Some("contract"),
            record: None,
            citation: None,
            section: None,
        })
    );
}

#[cfg(test)]
#[test]
fn legal_panel_wires_canonical_record_section_and_drawer_back() {
    let file = include_str!("legal.rs");
    let source = format!("{}{}", &file[file.find("struct LegalPort(pub(super) Arc").unwrap()..file.find("fn legal_panel_wires_canonical_record_section_and_drawer_back()").unwrap()], &file[file.find("#[component]\npub(super) fn LegalHomeView").unwrap()..]);

    assert!(source.contains("KindSectionRecord(port.0, slug, kind, id, section)"));
    assert!(source.contains(
        "LegalEntry::Link(LegalLink::Citation(id, as_of)) => {\n            Some((id.clone(), as_of.clone()))"
    ));
    assert!(source.contains(
        "fn LegalCitationRecordView(port: LegalPort, slug: String, id: String, as_of: String)"
    ));
    assert!(source.contains("erpx_legal_product_ui::CitationRecordAt(port.0, slug, id, as_of)"));
    assert!(source.contains(
        "LegalCitationRecordView { port: port.clone(), slug: slug.clone(), id: id.clone(), as_of: citation_as_of_now.clone() }"
    ));
    assert!(!source.contains("erpx_legal_product_ui::CitationRecord(port.0, slug, id)"));
    assert!(source.contains("} else {\n                    record_pick.set(None);"));
    let resets = source.split("record_pick.set(None);").skip(1).collect::<Vec<_>>();
    assert_eq!(resets.len(), 8);
    assert!(resets[1..].iter().all(|tail| tail.trim_start().starts_with("section_pick.set(None);")));
    assert!(source.contains("} else {\n                    citation_pick.set(None);"));
    assert!(source.contains("legal_entry(&slug, legal_raw_route(&slug))"));
    assert!(source.contains("use_signal(|| linked_section.clone())"));
    assert!(source.contains("section_pick.set(nav.section);"));
    assert!(source.contains("fn legal_drawer_next("));
    assert!(source.contains("fn legal_drawer_screen("));
    assert!(source.contains("let open_drawer = drawer.read().clone();"));
    assert!(source.contains("let live_screen = *screen.read();"));
    assert!(source.contains("let live_kind = *kind_pick.read();"));
    assert!(source.contains(
        "drawer.set(legal_drawer_next(&open_drawer, &prev, &entry, live_screen, live_kind));"
    ));
    assert!(source.contains("fn legal_trap_focus(reverse: bool)"));
    assert!(source.contains("id: LEGAL_DRAWER_ID"));
    assert!(source.contains("NamedKey::Tab"));
    assert!(source.contains("legal_trap_focus(evt.modifiers().contains(Modifiers::SHIFT))"));
    assert!(source.contains(
        "autofocus: true,\n                                    r#type: \"button\",\n                                    aria_label: \"Close legal record\""
    ));
    assert!(source.contains("class: \"fx-backdrop\""));
    assert!(source.contains("class: \"fx-drawer\""));
    assert!(source.contains("role: \"dialog\""));
    assert!(source.contains("NamedKey::Escape"));
    assert!(source.contains("/holdings/{slug}/services/legal/{kind}"));
    assert!(source.contains("\"Back to list\""));
    let unavailable_at = source
        .find("entry == LegalEntry::Unavailable")
        .expect("unavailable gate");
    let drawer_at = source.find("class: \"fx-drawer\"").expect("drawer");
    assert!(unavailable_at < drawer_at);
}

#[component]
pub(super) fn LegalHomeView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::LegalHome(port.0, slug)
}

#[component]
pub(super) fn LegalDeadlineListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::DeadlineList(port.0, slug)
}

#[component]
pub(super) fn LegalMineListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::MineList(port.0, slug)
}

#[component]
pub(super) fn LegalCitationListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::CitationList(port.0, slug)
}

#[component]
pub(super) fn LegalCitationRecordView(port: LegalPort, slug: String, id: String, as_of: String) -> Element {
    erpx_legal_product_ui::CitationRecordAt(port.0, slug, id, as_of)
}

#[component]
pub(super) fn LegalKnowledgeListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::KnowledgeList(port.0, slug)
}

#[component]
pub(super) fn LegalLawsListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::LawsList(port.0, slug)
}

#[component]
pub(super) fn LegalThailandListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::ThailandList(port.0, slug)
}

#[component]
pub(super) fn LegalReportsListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::ReportsList(port.0, slug)
}

#[component]
pub(super) fn LegalReleasesListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::ReleasesList(port.0, slug)
}

#[component]
pub(super) fn LegalRequestListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::RequestList(port.0, slug)
}

#[component]
pub(super) fn LegalMatterListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::MatterList(port.0, slug)
}

#[component]
pub(super) fn LegalContractListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::ContractList(port.0, slug)
}

#[component]
pub(super) fn LegalKindListView(port: LegalPort, slug: String, kind: &'static str) -> Element {
    erpx_legal_product_ui::KindList(port.0, slug, kind)
}

#[component]
pub(super) fn LegalKindCreateView(port: LegalPort, slug: String, kind: &'static str) -> Element {
    erpx_legal_product_ui::KindCreate(port.0, slug, kind)
}

#[component]
pub(super) fn LegalRequestRecordView(port: LegalPort, slug: String, id: String) -> Element {
    erpx_legal_product_ui::RequestRecord(port.0, slug, id)
}

#[component]
pub(super) fn LegalMatterRecordView(port: LegalPort, slug: String, id: String) -> Element {
    erpx_legal_product_ui::MatterRecord(port.0, slug, id)
}

#[component]
pub(super) fn LegalContractRecordView(port: LegalPort, slug: String, id: String) -> Element {
    erpx_legal_product_ui::ContractRecord(port.0, slug, id)
}

#[component]
pub(super) fn LegalKindRecordView(port: LegalPort, slug: String, kind: &'static str, id: String) -> Element {
    erpx_legal_product_ui::KindRecord(port.0, slug, kind, id)
}

pub(super) fn legal_window_href(row: &Row, slug: &str, scope: &str) -> Option<String> {
    let raw = row.href.as_deref()?.strip_prefix("/legal?record=")?;
    let id = pct_decode(raw)?;
    if slug.is_empty() || scope.is_empty() || raw.contains(['&', '#']) || !legal_id_ok(&id)
        || row.source_id.as_deref() != Some(id.as_str())
    {
        return None;
    }
    Some(format!("?area=legal#legal-record={}/{}/{}", encode_part(slug), encode_part(scope), encode_part(&id)))
}

pub(super) fn legal_window_id(fragment: &str, slug: &str, scope: &str) -> Option<String> {
    let mut parts = fragment.strip_prefix("legal-record=")?.split('/');
    if slug.is_empty() || scope.is_empty() || pct_decode(parts.next()?)? != slug || pct_decode(parts.next()?)? != scope {
        return None;
    }
    let id = pct_decode(parts.next()?)?;
    (parts.next().is_none() && legal_id_ok(&id)).then_some(id)
}

pub(super) fn legal_href_path(href: &str) -> &str {
    let path = href.trim().split(['?', '#']).next().unwrap_or_default();
    if let Some((_, rest)) = path.split_once("://") {
        return match rest.find('/') {
            Some(index) => &rest[index..],
            None => "",
        };
    }
    path
}

pub(super) fn is_legal_href(href: &str) -> bool {
    legal_href_path(href).split('/').any(|segment| {
        segment.eq_ignore_ascii_case("legal") || segment.eq_ignore_ascii_case("legal-portal")
    })
}

pub(super) fn fallback_href(row: &Row) -> Option<String> {
    let href = row.href.as_ref()?;
    (!is_legal_href(href)).then(|| href.clone())
}

#[component]
pub(super) fn LegalInboxRecord(port: LegalPort, slug: String, id: String) -> Element {
    let reader = port.clone();
    let requested = id.clone();
    let detail = use_resource(move || {
        let reader = reader.clone();
        let requested = requested.clone();
        async move { reader.0.inbox_record(&requested).await }
    });
    let result = detail.read();
    match result.as_ref() {
        None => rsx! { p { role: "status", "Loading legal record…" } },
        Some(Ok(Some(data))) if data.record.id == id => {
            let Some(kind) = erpx_legal_product_ui::KINDS.iter().copied().find(|kind| *kind == data.record.kind) else {
                return rsx! { p { role: "alert", "Legal record unavailable" } };
            };
            let entry = LegalEntry::Link(LegalLink::Record(kind, id));
            rsx! { LegalView { port, slug, entry } }
        }
        _ => rsx! { p { role: "alert", "Legal record unavailable" } },
    }
}

#[component]
pub(super) fn LegalPanel(port: LegalPort, slug: String, scope: String) -> Element {
    if let Some(raw) = legal_raw_route(&slug)
        && let Some((_, fragment)) = raw.split_once('#')
        && fragment.starts_with("legal-record=")
    {
        let Some(id) = legal_window_id(fragment, &slug, &scope) else {
            return rsx! { p { role: "alert", "Legal record unavailable in this workspace" } };
        };
        return rsx! { LegalInboxRecord { key: "{scope}-{id}", port, slug, id } };
    }
    let entry = legal_entry(&slug, legal_raw_route(&slug));
    rsx! {
        LegalView { port, slug, entry }
    }
}

#[component]
pub(super) fn LegalView(port: LegalPort, slug: String, entry: LegalEntry) -> Element {
    let linked_kind = match &entry {
        LegalEntry::Link(LegalLink::Citation(..)) => "request",
        LegalEntry::Link(LegalLink::Record(kind, _)) => *kind,
        LegalEntry::Link(LegalLink::Section(kind, _, _)) => *kind,
        LegalEntry::Link(LegalLink::BadSection(kind, _, _)) => *kind,
        LegalEntry::KindList(kind) => *kind,
        LegalEntry::Nav | LegalEntry::Tab(_) | LegalEntry::Unavailable => "request",
    };
    let linked_record = match &entry {
        LegalEntry::Link(LegalLink::Record(_, id)) => Some(id.clone()),
        LegalEntry::Link(LegalLink::Section(_, id, _)) => Some(id.clone()),
        LegalEntry::Link(LegalLink::BadSection(_, id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_citation = match &entry {
        LegalEntry::Link(LegalLink::Citation(id, as_of)) => {
            Some((id.clone(), as_of.clone()))
        }
        _ => None,
    };
    let linked_as_of = linked_citation
        .as_ref()
        .map(|(_, as_of)| as_of.clone())
        .unwrap_or_default();
    let linked_section = match &entry {
        LegalEntry::Link(LegalLink::Section(_, _, section)) => Some((*section).to_owned()),
        LegalEntry::Link(LegalLink::BadSection(_, _, section)) => Some(section.clone()),
        _ => None,
    };
    let linked_screen = match &entry {
        LegalEntry::Link(LegalLink::Citation(..)) => LegalScreen::Citation,
        LegalEntry::Link(_) => LegalScreen::Record,
        LegalEntry::Tab(tab) => *tab,
        LegalEntry::KindList(_) => LegalScreen::Kinds,
        LegalEntry::Nav | LegalEntry::Unavailable => LegalScreen::Home,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut kind_pick = use_signal(|| linked_kind);
    let mut record_text = use_signal(|| linked_record.clone().unwrap_or_default());
    let mut record_pick = use_signal(|| linked_record.clone());
    let linked_citation_id = linked_citation
        .as_ref()
        .map(|(id, _)| id.clone());
    let mut citation_text = use_signal(|| linked_citation_id.clone().unwrap_or_default());
    let mut citation_pick = use_signal(|| linked_citation_id.clone());
    let mut citation_as_of = use_signal(|| linked_as_of.clone());
    let mut section_pick = use_signal(|| linked_section.clone());
    let mut seen_slug = use_signal(|| slug.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let mut drawer = use_signal(|| None::<LegalNav>);
    let slug_changed = *seen_slug.read() != slug;
    let entry_changed = *seen_entry.read() != entry;
    if slug_changed || entry_changed {
        let prev = seen_entry.read().clone();
        seen_slug.set(slug.clone());
        seen_entry.set(entry.clone());
        if slug_changed {
            drawer.set(None);
            screen.set(linked_screen);
            kind_pick.set(linked_kind);
            section_pick.set(linked_section);
            record_text.set(linked_record.clone().unwrap_or_default());
            record_pick.set(linked_record.clone());
            citation_text.set(linked_citation_id.clone().unwrap_or_default());
            citation_pick.set(linked_citation_id.clone());
            citation_as_of.set(linked_as_of.clone());
        } else {
            let open_drawer = drawer.read().clone();
            let live_screen = *screen.read();
            let live_kind = *kind_pick.read();
            drawer.set(legal_drawer_next(&open_drawer, &prev, &entry, live_screen, live_kind));
            if let Some(nav) = legal_follow(&prev, &entry) {
                screen.set(nav.screen);
                section_pick.set(nav.section);
                if let Some(kind) = nav.kind {
                    kind_pick.set(kind);
                }
                if let Some(id) = &nav.record {
                    record_text.set(id.clone());
                    record_pick.set(Some(id.clone()));
                } else {
                    record_pick.set(None);
                }
                if let Some((id, as_of)) = &nav.citation {
                    citation_text.set(id.clone());
                    citation_pick.set(Some(id.clone()));
                    citation_as_of.set(as_of.clone());
                } else {
                    citation_pick.set(None);
                    citation_as_of.set(String::new());
                }
            }
        }
    }
    if entry == LegalEntry::Unavailable {
        return rsx! {
            section { class: "fx-card", aria_label: "Legal record link unavailable",
                h2 { class: "fx-h2", "Record link unavailable" }
                p { class: "fx-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
            }
        };
    }
    let now = *screen.read();
    let kind_now = *kind_pick.read();
    let record_value = record_text.read().clone();
    let citation_value = citation_text.read().clone();
    let record = record_pick.read().clone();
    let citation = citation_pick.read().clone();
    let citation_as_of_now = citation_as_of.read().clone();
    let section_now = section_pick.read().clone();
    let drawer_back = drawer.read().clone();
    let record_drawer = drawer_back.is_some() && record.is_some();
    let back_screen = drawer_back.as_ref().map(|nav| nav.screen);
    let back_kind = drawer_back.as_ref().and_then(|nav| nav.kind);
    let drawer_return = match (back_screen, back_kind) {
        (Some(LegalScreen::Kinds), Some(kind)) => {
            let href = format!("/holdings/{slug}/services/legal/{kind}");
            crate::safe_nav_href(&href).then_some(href)
        }
        (Some(LegalScreen::Requests), _) => {
            let href = format!("/holdings/{slug}/services/legal/request");
            crate::safe_nav_href(&href).then_some(href)
        }
        (Some(LegalScreen::Matters), _) => {
            let href = format!("/holdings/{slug}/services/legal/matter");
            crate::safe_nav_href(&href).then_some(href)
        }
        (Some(LegalScreen::Contracts), _) => {
            let href = format!("/holdings/{slug}/services/legal/contract");
            crate::safe_nav_href(&href).then_some(href)
        }
        _ => None,
    };
    rsx! {
        section { class: "fx-card", aria_label: "Legal",
            nav { class: "fx-tiles", aria_label: "Legal screens",
                button {
                    class: if now == LegalScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Home { "true" } else { "false" },
                    aria_label: "Open legal home",
                    onclick: move |_| screen.set(LegalScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Deadlines { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Deadlines { "true" } else { "false" },
                    aria_label: "Open deadlines",
                    onclick: move |_| screen.set(LegalScreen::Deadlines),
                    span { class: "fx-tile-label", "Deadlines" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Mine { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Mine { "true" } else { "false" },
                    aria_label: "Open my legal work",
                    onclick: move |_| screen.set(LegalScreen::Mine),
                    span { class: "fx-tile-label", "Mine" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Citations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Citations { "true" } else { "false" },
                    aria_label: "Open citations",
                    onclick: move |_| screen.set(LegalScreen::Citations),
                    span { class: "fx-tile-label", "Citations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Citation { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Citation { "true" } else { "false" },
                    aria_label: "Open citation record",
                    onclick: move |_| screen.set(LegalScreen::Citation),
                    span { class: "fx-tile-label", "Citation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Knowledge { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Knowledge { "true" } else { "false" },
                    aria_label: "Open knowledge",
                    onclick: move |_| screen.set(LegalScreen::Knowledge),
                    span { class: "fx-tile-label", "Knowledge" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Laws { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Laws { "true" } else { "false" },
                    aria_label: "Open laws",
                    onclick: move |_| screen.set(LegalScreen::Laws),
                    span { class: "fx-tile-label", "Laws" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Thailand { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Thailand { "true" } else { "false" },
                    aria_label: "Open Thailand",
                    onclick: move |_| screen.set(LegalScreen::Thailand),
                    span { class: "fx-tile-label", "Thailand" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Reports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Reports { "true" } else { "false" },
                    aria_label: "Open reports",
                    onclick: move |_| screen.set(LegalScreen::Reports),
                    span { class: "fx-tile-label", "Reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Releases { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Releases { "true" } else { "false" },
                    aria_label: "Open releases",
                    onclick: move |_| screen.set(LegalScreen::Releases),
                    span { class: "fx-tile-label", "Releases" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Requests { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Requests { "true" } else { "false" },
                    aria_label: "Open requests",
                    onclick: move |_| screen.set(LegalScreen::Requests),
                    span { class: "fx-tile-label", "Requests" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Matters { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Matters { "true" } else { "false" },
                    aria_label: "Open matters",
                    onclick: move |_| screen.set(LegalScreen::Matters),
                    span { class: "fx-tile-label", "Matters" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Contracts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Contracts { "true" } else { "false" },
                    aria_label: "Open contracts",
                    onclick: move |_| screen.set(LegalScreen::Contracts),
                    span { class: "fx-tile-label", "Contracts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Kinds { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Kinds { "true" } else { "false" },
                    aria_label: "Open legal kinds",
                    onclick: move |_| screen.set(LegalScreen::Kinds),
                    span { class: "fx-tile-label", "Kinds" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Create { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Create { "true" } else { "false" },
                    aria_label: "Open create record",
                    onclick: move |_| screen.set(LegalScreen::Create),
                    span { class: "fx-tile-label", "Create" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == LegalScreen::Record { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Record { "true" } else { "false" },
                    aria_label: "Open legal record",
                    onclick: move |_| screen.set(LegalScreen::Record),
                    span { class: "fx-tile-label", "Record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                LegalScreen::Home => rsx! {
                    LegalHomeView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Deadlines => rsx! {
                    LegalDeadlineListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Mine => rsx! {
                    LegalMineListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Citations => rsx! {
                    LegalCitationListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Citation => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{citation_value}",
                            placeholder: "Citation source ID",
                            aria_label: "Citation source ID",
                            oninput: move |evt| citation_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: legal_id(&citation_value).is_none(),
                            onclick: move |_| {
                                citation_pick.set(legal_id(&citation_text.read()));
                                citation_as_of.set(String::new());
                            },
                            "Open citation"
                        }
                    }
                    if let Some(id) = &citation {
                        div { key: "legal-citation-{id}-{citation_as_of_now}",
                            LegalCitationRecordView { port: port.clone(), slug: slug.clone(), id: id.clone(), as_of: citation_as_of_now.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a citation source ID to open the citation." }
                    }
                },
                LegalScreen::Knowledge => rsx! {
                    LegalKnowledgeListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Laws => rsx! {
                    LegalLawsListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Thailand => rsx! {
                    LegalThailandListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Reports => rsx! {
                    LegalReportsListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Releases => rsx! {
                    LegalReleasesListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Requests => rsx! {
                    LegalRequestListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Matters => rsx! {
                    LegalMatterListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Contracts => rsx! {
                    LegalContractListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Kinds => rsx! {
                    div { class: "fx-tiles", role: "group", aria_label: "Legal kinds",
                        for kind in erpx_legal_product_ui::KINDS {
                            button {
                                key: "{kind}",
                                class: if kind_now == kind { "fx-tile fx-tile-active" } else { "fx-tile" },
                                aria_pressed: if kind_now == kind { "true" } else { "false" },
                                aria_label: "Open {erpx_legal_product_ui::kind_title(kind)}",
                                onclick: move |_| {
                                    kind_pick.set(kind);
                                    record_pick.set(None);
                                    section_pick.set(None);
                                },
                                span { class: "fx-tile-label", "{erpx_legal_product_ui::kind_title(kind)}" }
                                span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                            }
                        }
                    }
                    div { key: "legal-kind-{kind_now}",
                        LegalKindListView { port: port.clone(), slug: slug.clone(), kind: kind_now }
                    }
                },
                LegalScreen::Create => rsx! {
                    div { class: "fx-tiles", role: "group", aria_label: "Legal kinds",
                        for kind in erpx_legal_product_ui::KINDS {
                            button {
                                key: "{kind}",
                                class: if kind_now == kind { "fx-tile fx-tile-active" } else { "fx-tile" },
                                aria_pressed: if kind_now == kind { "true" } else { "false" },
                                aria_label: "Open {erpx_legal_product_ui::kind_title(kind)}",
                                onclick: move |_| {
                                    kind_pick.set(kind);
                                    record_pick.set(None);
                                    section_pick.set(None);
                                },
                                span { class: "fx-tile-label", "{erpx_legal_product_ui::kind_title(kind)}" }
                                span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                            }
                        }
                    }
                    div { key: "legal-create-{kind_now}",
                        LegalKindCreateView { port: port.clone(), slug: slug.clone(), kind: kind_now }
                    }
                },
                LegalScreen::Record => rsx! {
                    if record_drawer {
                        if back_screen == Some(LegalScreen::Kinds) {
                            div { key: "legal-kind-{back_kind.unwrap_or_default()}",
                                LegalKindListView { port: port.clone(), slug: slug.clone(), kind: back_kind.unwrap_or("request") }
                            }
                        }
                        if back_screen == Some(LegalScreen::Requests) {
                            div { key: "legal-requests-{slug}",
                                LegalRequestListView { port: port.clone(), slug: slug.clone() }
                            }
                        }
                        if back_screen == Some(LegalScreen::Matters) {
                            div { key: "legal-matters-{slug}",
                                LegalMatterListView { port: port.clone(), slug: slug.clone() }
                            }
                        }
                        if back_screen == Some(LegalScreen::Contracts) {
                            div { key: "legal-contracts-{slug}",
                                LegalContractListView { port: port.clone(), slug: slug.clone() }
                            }
                        }
                        div {
                            class: "fx-backdrop",
                            aria_hidden: "true",
                            onclick: move |_| {
                                drawer.set(None);
                                if let Some(s) = back_screen { screen.set(s); }
                                if let Some(k) = back_kind { kind_pick.set(k); }
                                record_pick.set(None);
                                section_pick.set(None);
                            },
                        }
                        aside {
                            class: "fx-drawer",
                            id: LEGAL_DRAWER_ID,
                            role: "dialog",
                            aria_modal: "true",
                            aria_label: "Legal record",
                            onkeydown: move |evt| {
                                if evt.key() == Key::Named(NamedKey::Escape) {
                                    drawer.set(None);
                                    if let Some(s) = back_screen { screen.set(s); }
                                    if let Some(k) = back_kind { kind_pick.set(k); }
                                    record_pick.set(None);
                                    section_pick.set(None);
                                }
                                if evt.key() == Key::Named(NamedKey::Tab) {
                                    evt.prevent_default();
                                    legal_trap_focus(evt.modifiers().contains(Modifiers::SHIFT));
                                }
                            },
                            div { class: "fx-drawer-head",
                                h2 { class: "fx-h2", "Legal record" }
                                button {
                                    class: "fx-close",
                                    autofocus: true,
                                    r#type: "button",
                                    aria_label: "Close legal record",
                                    onclick: move |_| {
                                        drawer.set(None);
                                        if let Some(s) = back_screen { screen.set(s); }
                                        if let Some(k) = back_kind { kind_pick.set(k); }
                                        record_pick.set(None);
                                        section_pick.set(None);
                                    },
                                    "×"
                                }
                            }
                            div { class: "fx-drawer-body",
                                if let Some(id) = &record {
                                    match section_now.as_deref() {
                                        Some(sec) => rsx! {
                                            div { key: "legal-section-{kind_now}-{sec}-{id}",
                                                LegalKindSectionView { port: port.clone(), slug: slug.clone(), kind: kind_now, id: id.clone(), section: sec.to_owned() }
                                            }
                                        },
                                        None => match kind_now {
                                            "request" => rsx! {
                                                div { key: "legal-record-request-{id}",
                                                    LegalRequestRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                                                }
                                            },
                                            "matter" => rsx! {
                                                div { key: "legal-record-matter-{id}",
                                                    LegalMatterRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                                                }
                                            },
                                            "contract" => rsx! {
                                                div { key: "legal-record-contract-{id}",
                                                    LegalContractRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                                                }
                                            },
                                            kind => rsx! {
                                                div { key: "legal-record-{kind}-{id}",
                                                    LegalKindRecordView { port: port.clone(), slug: slug.clone(), kind, id: id.clone() }
                                                }
                                            },
                                        },
                                    }
                                }
                            }
                            div { class: "fx-drawer-foot",
                                if let Some(href) = &drawer_return {
                                    a {
                                        class: "fx-btn fx-btn-ghost",
                                        href: "{href}",
                                        "Back to list"
                                    }
                                }
                                button {
                                    class: "fx-btn fx-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| {
                                        drawer.set(None);
                                        if let Some(s) = back_screen { screen.set(s); }
                                        if let Some(k) = back_kind { kind_pick.set(k); }
                                        record_pick.set(None);
                                        section_pick.set(None);
                                    },
                                    "Close"
                                }
                            }
                        }
                    }
                    if !record_drawer {
                    div { class: "fx-tiles", role: "group", aria_label: "Legal record kinds",
                        for kind in erpx_legal_product_ui::KINDS {
                            button {
                                key: "{kind}",
                                class: if kind_now == kind { "fx-tile fx-tile-active" } else { "fx-tile" },
                                aria_pressed: if kind_now == kind { "true" } else { "false" },
                                aria_label: "Open {erpx_legal_product_ui::kind_title(kind)} record",
                                onclick: move |_| {
                                    kind_pick.set(kind);
                                    record_pick.set(None);
                                    section_pick.set(None);
                                    section_pick.set(None);
                                },
                                span { class: "fx-tile-label", "{erpx_legal_product_ui::kind_title(kind)}" }
                                span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                            }
                        }
                    }
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{record_value}",
                            placeholder: "Record number",
                            aria_label: "Record number",
                            oninput: move |evt| record_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: legal_id(&record_value).is_none(),
                            onclick: move |_| {
                                record_pick.set(legal_id(&record_text.read()));
                                section_pick.set(None);
                            },
                            "Open record"
                        }
                    }
                    if let Some(id) = &record {
                        match section_now.as_deref() {
                            Some(sec) => rsx! {
                                div { key: "legal-section-{kind_now}-{sec}-{id}",
                                    LegalKindSectionView { port: port.clone(), slug: slug.clone(), kind: kind_now, id: id.clone(), section: sec.to_owned() }
                                }
                            },
                            None => match kind_now {
                                "request" => rsx! {
                                    div { key: "legal-record-request-{id}",
                                        LegalRequestRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                                    }
                                },
                                "matter" => rsx! {
                                    div { key: "legal-record-matter-{id}",
                                        LegalMatterRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                                    }
                                },
                                "contract" => rsx! {
                                    div { key: "legal-record-contract-{id}",
                                        LegalContractRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                                    }
                                },
                                kind => rsx! {
                                    div { key: "legal-record-{kind}-{id}",
                                        LegalKindRecordView { port: port.clone(), slug: slug.clone(), kind, id: id.clone() }
                                    }
                                },
                            },
                        }
                    } else {
                        p { class: "fx-muted", "Enter a record number to open the record." }
                    }
                    }
                },
            }
        }
    }
}

