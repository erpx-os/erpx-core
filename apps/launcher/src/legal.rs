use std::sync::Arc;

use dioxus::prelude::*;
use erpx_legal_product_ui::{
    CitationList, CitationRecord, ComplianceRecord, ComplianceSectionRecord, ContractList,
    ContractRecord, DeadlineList, HttpLegalPort, KINDS, KindCreate, KindList, KindRecord,
    KindSectionRecord, KnowledgeList, LawsList, LegalHome, LegalPort, MatterList, MatterRecord,
    MineList, RECORD_SECTIONS, ReleasesList, ReportsList, RequestList, RequestRecord,
    ThailandList, checked_target, kind_title, record_section, valid_kind,
};

use crate::select::{Gate, gate, record_section_from_raw};

#[derive(Clone)]
struct Port(Arc<dyn LegalPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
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

impl Screen {
    fn all() -> [Screen; 16] {
        [
            Screen::Home,
            Screen::Deadlines,
            Screen::Mine,
            Screen::Citations,
            Screen::Citation,
            Screen::Knowledge,
            Screen::Laws,
            Screen::Thailand,
            Screen::Reports,
            Screen::Releases,
            Screen::Requests,
            Screen::Matters,
            Screen::Contracts,
            Screen::Kinds,
            Screen::Create,
            Screen::Record,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "legal-home",
            Screen::Deadlines => "legal-deadlines",
            Screen::Mine => "legal-mine",
            Screen::Citations => "legal-citations",
            Screen::Citation => "legal-citation",
            Screen::Knowledge => "legal-knowledge",
            Screen::Laws => "legal-laws",
            Screen::Thailand => "legal-thailand",
            Screen::Reports => "legal-reports",
            Screen::Releases => "legal-releases",
            Screen::Requests => "legal-requests",
            Screen::Matters => "legal-matters",
            Screen::Contracts => "legal-contracts",
            Screen::Kinds => "legal-kinds",
            Screen::Create => "legal-create",
            Screen::Record => "legal-record",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Deadlines => "Deadlines",
            Screen::Mine => "Mine",
            Screen::Citations => "Citations",
            Screen::Citation => "Citation",
            Screen::Knowledge => "Knowledge",
            Screen::Laws => "Laws",
            Screen::Thailand => "Thailand",
            Screen::Reports => "Reports",
            Screen::Releases => "Releases",
            Screen::Requests => "Requests",
            Screen::Matters => "Matters",
            Screen::Contracts => "Contracts",
            Screen::Kinds => "Kinds",
            Screen::Create => "Create",
            Screen::Record => "Record",
        }
    }
}

fn lookup_ready(text: &str) -> bool {
    checked_target(text).is_some()
}

fn clean_id(text: &str) -> Option<String> {
    checked_target(text)
}

fn section_query(raw: &str) -> Result<Option<&'static str>, ()> {
    match record_section_from_raw(raw, &RECORD_SECTIONS) {
        Ok(Some(value)) => record_section(&value).map(Some).ok_or(()),
        Ok(None) => Ok(None),
        Err(()) => Err(()),
    }
}

fn section_link_ok(raw: &str, section: &str) -> bool {
    match record_section_from_raw(raw, &RECORD_SECTIONS) {
        Ok(Some(query)) => query.as_str() == section,
        Ok(None) => true,
        Err(()) => false,
    }
}

fn record_entry(kind: &'static str, id: String, section: Option<&'static str>) -> Entry {
    match section {
        Some(section) => Entry::Link(Link::Section(kind, id, section)),
        None => match kind {
            "request" => Entry::Link(Link::Request(id)),
            "matter" => Entry::Link(Link::Matter(id)),
            "contract" => Entry::Link(Link::Contract(id)),
            "compliance" => Entry::Link(Link::Compliance(id)),
            "license" => Entry::Link(Link::License(id)),
            "template" => Entry::Link(Link::Template(id)),
            _ => Entry::Link(Link::Kind(kind, id)),
        },
    }
}

fn stamp(key: &mut String, value: &str) {
    key.push_str(&value.len().to_string());
    key.push(':');
    key.push_str(value);
    key.push('|');
}

fn port_key(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: Option<&erpx_client::Context>,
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
    let mut out = String::new();
    push(&mut out, base);
    push(&mut out, slug);
    push_opt(&mut out, user);
    out.push_str(&headers.len().to_string());
    out.push(':');
    let mut stamped: Vec<String> = headers
        .iter()
        .map(|(name, value)| {
            let mut line = String::new();
            push(&mut line, name);
            line.push_str(&value.len().to_string());
            line.push(':');
            push_digest(&mut line, value);
            line
        })
        .collect();
    stamped.sort();
    for line in &stamped {
        push(&mut out, line);
    }
    out.push(';');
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
            match context.proof() {
                Some(proof) => push_digest(&mut out, proof),
                None => out.push_str("-;"),
            }
        }
        None => {
            for _ in 0..8 {
                out.push_str("-;");
            }
        }
    }
    out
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
enum Link {
    Citation(String),
    Request(String),
    Matter(String),
    Contract(String),
    Compliance(String),
    License(String),
    Template(String),
    Kind(&'static str, String),
    Section(&'static str, String, &'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Screen(Screen),
    KindList(&'static str),
    Unavailable,
}

fn id_ok(id: &str) -> bool {
    checked_target(id).as_deref() == Some(id)
        && !id.chars().any(char::is_whitespace)
        && id != "."
        && id != ".."
        && !id.contains('/')
        && !id.contains('\\')
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/holdings/") {
        return canonical_entry(path, slug, &raw);
    }
    if !path.starts_with("/legal/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "legal" && parts[2] == slug {
        return query_entry(&raw);
    }
    if parts.len() == 4 && parts[0] == "" && parts[1] == "legal" && parts[2] == slug {
        if let Some(kind) = KINDS.iter().copied().find(|known| *known == parts[3]) {
            return Entry::KindList(kind);
        }
        return match parts[3] {
            "deadlines" => Entry::Screen(Screen::Deadlines),
            "mine" => Entry::Screen(Screen::Mine),
            "citations" => Entry::Screen(Screen::Citations),
            "knowledge" => Entry::Screen(Screen::Knowledge),
            "laws" => Entry::Screen(Screen::Laws),
            "thailand" => Entry::Screen(Screen::Thailand),
            "reports" => Entry::Screen(Screen::Reports),
            "release" => Entry::Screen(Screen::Releases),
            _ => Entry::Unavailable,
        };
    }
    if parts.len() == 6 && parts[0] == "" && parts[1] == "legal" && parts[2] == slug {
        let id = parts[4];
        if !id_ok(id) {
            return Entry::Unavailable;
        }
        let Some(kind) = KINDS.iter().copied().find(|known| *known == parts[3]) else {
            return Entry::Unavailable;
        };
        return match record_section(parts[5]) {
            Some(section) if section_link_ok(&raw, section) => {
                Entry::Link(Link::Section(kind, id.to_owned(), section))
            }
            _ => Entry::Unavailable,
        };
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "legal" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if !id_ok(id) {
        return Entry::Unavailable;
    }
    let section = if parts[3] != "citation" && parts[3] != "citations" {
        match section_query(&raw) {
            Ok(section) => section,
            Err(()) => return Entry::Unavailable,
        }
    } else {
        None
    };
    match parts[3] {
        "citation" | "citations" => Entry::Link(Link::Citation(id.to_owned())),
        "request" => record_entry("request", id.to_owned(), section),
        "matter" => record_entry("matter", id.to_owned(), section),
        "contract" => record_entry("contract", id.to_owned(), section),
        "license" => record_entry("license", id.to_owned(), section),
        "template" => record_entry("template", id.to_owned(), section),
        kind if valid_kind(kind) => {
            let kind = KINDS
                .iter()
                .copied()
                .find(|known| *known == kind)
                .unwrap_or("request");
            record_entry(kind, id.to_owned(), section)
        }
        _ => Entry::Unavailable,
    }
}

fn scope_segment_ok(value: &str) -> bool {
    !value.is_empty()
        && !value.contains('%')
        && value != "."
        && value != ".."
        && checked_target(value).as_deref() == Some(value)
        && !value.chars().any(char::is_whitespace)
}

fn canonical_entry(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let Some(services_at) = (3..parts.len().saturating_sub(1))
        .find(|&index| parts[index] == "services" && parts[index + 1] == "legal")
    else {
        return Entry::Nav;
    };
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let scope = &parts[3..services_at];
    let scope_core: &[&str] = match scope.last() {
        Some(&"@record") => &scope[..scope.len() - 1],
        _ => scope,
    };
    let scope_ok = match scope_core {
        [] => true,
        ["branches", branch] => scope_segment_ok(branch),
        ["departments", department] => scope_segment_ok(department),
        ["branches", branch, "departments", department] => {
            scope_segment_ok(branch) && scope_segment_ok(department)
        }
        _ => false,
    };
    if !scope_ok {
        return Entry::Unavailable;
    }
    let kind_at = services_at + 2;
    if parts.len() == kind_at {
        return query_entry(raw);
    }
    if parts.len() == kind_at + 1 {
        let Some(tail) = pct_part(parts[kind_at]) else {
            return Entry::Unavailable;
        };
        if let Some(kind) = KINDS.iter().copied().find(|known| *known == tail) {
            return Entry::KindList(kind);
        }
        return match tail.as_str() {
            "deadlines" => Entry::Screen(Screen::Deadlines),
            "mine" => Entry::Screen(Screen::Mine),
            "citations" => Entry::Screen(Screen::Citations),
            "knowledge" => Entry::Screen(Screen::Knowledge),
            "laws" => Entry::Screen(Screen::Laws),
            "thailand" => Entry::Screen(Screen::Thailand),
            "reports" => Entry::Screen(Screen::Reports),
            "release" => Entry::Screen(Screen::Releases),
            _ => Entry::Unavailable,
        };
    }
    let id_at = kind_at + 1;
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let Some(kind_raw) = pct_part(parts[kind_at]) else {
        return Entry::Unavailable;
    };
    let Some(id) = pct_part(parts[id_at]) else {
        return Entry::Unavailable;
    };
    if !id_ok(&id) {
        return Entry::Unavailable;
    }
    let section = parts.get(id_at + 1).copied();
    match kind_raw.as_str() {
        "citation" | "citations" => {
            if section.is_some() {
                Entry::Unavailable
            } else {
                Entry::Link(Link::Citation(id))
            }
        }
        _ => {
            let Some(kind) = KINDS.iter().copied().find(|known| *known == kind_raw) else {
                return Entry::Unavailable;
            };
            match section {
                Some(section) => {
                    let Some(section) = pct_part(section) else {
                        return Entry::Unavailable;
                    };
                    match record_section(&section) {
                        Some(section) if section_link_ok(raw, section) => {
                            Entry::Link(Link::Section(kind, id, section))
                        }
                        _ => Entry::Unavailable,
                    }
                }
                None => match section_query(raw) {
                    Ok(section) => record_entry(kind, id, section),
                    Err(()) => Entry::Unavailable,
                },
            }
        }
    }
}

fn pct_part(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let pair = value.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(pair, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn query_entry(raw: &str) -> Entry {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return Entry::Nav;
    };
    let mut record: Option<Option<String>> = None;
    let mut kind: Option<Option<String>> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(name) = pct_part(name) else {
            continue;
        };
        match name.as_str() {
            "record" => {
                if record.is_some() {
                    return Entry::Unavailable;
                }
                record = Some(pct_part(value));
            }
            "kind" => {
                if kind.is_some() {
                    return Entry::Unavailable;
                }
                kind = Some(pct_part(value));
            }
            _ => {}
        }
    }
    let known = |value: &str| KINDS.iter().copied().find(|known| *known == value);
    match (record, kind) {
        (None, None) => Entry::Nav,
        (None, Some(None)) => Entry::Unavailable,
        (None, Some(Some(value))) => {
            known(&value).map_or(Entry::Unavailable, Entry::KindList)
        }
        (Some(_), None) | (Some(None), Some(_)) | (Some(Some(_)), Some(None)) => {
            Entry::Unavailable
        }
        (Some(Some(id)), Some(Some(value))) => {
            let Some(kind) = known(&value) else {
                return Entry::Unavailable;
            };
            if !id_ok(&id) {
                return Entry::Unavailable;
            }
            match section_query(raw) {
                Ok(section) => record_entry(kind, id, section),
                Err(()) => Entry::Unavailable,
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FollowNav {
    screen: Screen,
    kind: Option<&'static str>,
    record: Option<String>,
    citation: Option<String>,
    section: Option<&'static str>,
}

fn follow(prev: &Entry, next: &Entry) -> Option<FollowNav> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Unavailable => None,
        Entry::Nav => Some(FollowNav {
            screen: Screen::Home,
            kind: None,
            record: None,
            citation: None,
            section: None,
        }),
        Entry::Screen(tab) => Some(FollowNav {
            screen: *tab,
            kind: None,
            record: None,
            citation: None,
            section: None,
        }),
        Entry::KindList(kind) => Some(FollowNav {
            screen: Screen::Kinds,
            kind: Some(*kind),
            record: None,
            citation: None,
            section: None,
        }),
        Entry::Link(Link::Citation(id)) => Some(FollowNav {
            screen: Screen::Citation,
            kind: Some("request"),
            record: Some(id.clone()),
            citation: Some(id.clone()),
            section: None,
        }),
        Entry::Link(Link::Request(id)) => Some(FollowNav {
            screen: Screen::Record,
            kind: Some("request"),
            record: Some(id.clone()),
            citation: None,
            section: None,
        }),
        Entry::Link(Link::Matter(id)) => Some(FollowNav {
            screen: Screen::Record,
            kind: Some("matter"),
            record: Some(id.clone()),
            citation: None,
            section: None,
        }),
        Entry::Link(Link::Contract(id)) => Some(FollowNav {
            screen: Screen::Record,
            kind: Some("contract"),
            record: Some(id.clone()),
            citation: None,
            section: None,
        }),
        Entry::Link(Link::Compliance(id)) => Some(FollowNav {
            screen: Screen::Record,
            kind: Some("compliance"),
            record: Some(id.clone()),
            citation: None,
            section: None,
        }),
        Entry::Link(Link::License(id)) => Some(FollowNav {
            screen: Screen::Record,
            kind: Some("license"),
            record: Some(id.clone()),
            citation: None,
            section: None,
        }),
        Entry::Link(Link::Template(id)) => Some(FollowNav {
            screen: Screen::Record,
            kind: Some("template"),
            record: Some(id.clone()),
            citation: None,
            section: None,
        }),
        Entry::Link(Link::Kind(kind, id)) => Some(FollowNav {
            screen: Screen::Record,
            kind: Some(*kind),
            record: Some(id.clone()),
            citation: None,
            section: None,
        }),
        Entry::Link(Link::Section(kind, id, section)) => Some(FollowNav {
            screen: Screen::Record,
            kind: Some(*kind),
            record: Some(id.clone()),
            citation: None,
            section: Some(*section),
        }),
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
        if let Some(route) = crate::select::setting("ERPX_LEGAL_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_LEGAL_REQUEST_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/legal/{slug}/request/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_LEGAL_MATTER_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/legal/{slug}/matter/{id}"));
    }
    crate::select::setting("ERPX_LEGAL_CONTRACT_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/legal/{slug}/contract/{id}"))
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    LegalHome(port.0, slug)
}

#[component]
fn DeadlinesView(port: Port, slug: String) -> Element {
    DeadlineList(port.0, slug)
}

#[component]
fn MineView(port: Port, slug: String) -> Element {
    MineList(port.0, slug)
}

#[component]
fn CitationsView(port: Port, slug: String) -> Element {
    CitationList(port.0, slug)
}

#[component]
fn CitationView(port: Port, slug: String, id: String) -> Element {
    CitationRecord(port.0, slug, id)
}

#[component]
fn KnowledgeView(port: Port, slug: String) -> Element {
    KnowledgeList(port.0, slug)
}

#[component]
fn LawsView(port: Port, slug: String) -> Element {
    LawsList(port.0, slug)
}

#[component]
fn ThailandView(port: Port, slug: String) -> Element {
    ThailandList(port.0, slug)
}

#[component]
fn ReportsView(port: Port, slug: String) -> Element {
    ReportsList(port.0, slug)
}

#[component]
fn ReleasesView(port: Port, slug: String) -> Element {
    ReleasesList(port.0, slug)
}

#[component]
fn RequestsView(port: Port, slug: String) -> Element {
    RequestList(port.0, slug)
}

#[component]
fn MattersView(port: Port, slug: String) -> Element {
    MatterList(port.0, slug)
}

#[component]
fn ContractsView(port: Port, slug: String) -> Element {
    ContractList(port.0, slug)
}

#[component]
fn KindsView(port: Port, slug: String, kind: &'static str) -> Element {
    KindList(port.0, slug, kind)
}

#[component]
fn CreateView(port: Port, slug: String, kind: &'static str) -> Element {
    KindCreate(port.0, slug, kind)
}

#[component]
fn RequestView(port: Port, slug: String, id: String) -> Element {
    RequestRecord(port.0, slug, id)
}

#[component]
fn MatterView(port: Port, slug: String, id: String) -> Element {
    MatterRecord(port.0, slug, id)
}

#[component]
fn ContractView(port: Port, slug: String, id: String) -> Element {
    ContractRecord(port.0, slug, id)
}

#[component]
fn ComplianceView(port: Port, slug: String, id: String) -> Element {
    ComplianceRecord(port.0, slug, id)
}

#[component]
fn LicenseView(port: Port, slug: String, id: String) -> Element {
    KindRecord(port.0, slug, "license", id)
}

#[component]
fn TemplateView(port: Port, slug: String, id: String) -> Element {
    KindRecord(port.0, slug, "template", id)
}

#[component]
fn KindView(port: Port, slug: String, kind: &'static str, id: String) -> Element {
    KindRecord(port.0, slug, kind, id)
}

#[component]
fn SectionView(port: Port, slug: String, kind: &'static str, id: String, section: String) -> Element {
    KindSectionRecord(port.0, slug, kind, id, section)
}

#[component]
fn ComplianceSectionView(port: Port, slug: String, id: String, section: String) -> Element {
    ComplianceSectionRecord(port.0, slug, id, section)
}

#[component]
fn LicenseSectionView(port: Port, slug: String, id: String, section: String) -> Element {
    KindSectionRecord(port.0, slug, "license", id, section)
}

#[component]
fn TemplateSectionView(port: Port, slug: String, id: String, section: String) -> Element {
    KindSectionRecord(port.0, slug, "template", id, section)
}

#[component]
pub fn LegalStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("LEGAL");
    let fallback = crate::select::context("LEGAL");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let opened = gate(held_context);
    let key_context = match &opened {
        Gate::Open(context) => Some(context.clone()),
        Gate::SignInRequired => None,
    };
    let key = port_key(
        &stand.base,
        &stand.slug,
        &stand.headers,
        key_context.as_ref(),
        held_user.as_deref(),
    );
    let mut port_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn LegalPort>>)
    });
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "leg-root",
                section { class: "leg-card", aria_label: "Legal sign in required",
                    h2 { class: "leg-h2", "Sign in required" }
                    p { class: "leg-muted", "Sign in and choose a company workspace to open Legal." }
                }
            }
        };
    };
    let tenant = tenant_key(&context);
    let current = port_memo.read().clone();
    if current.0 != key || current.1.is_none() {
        let mut http = HttpLegalPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context);
        if let Some(user_id) = held_user.clone() {
            http = http.with_context_user(user_id);
        }
        let built: Arc<dyn LegalPort> = Arc::new(http);
        port_memo.set((key.clone(), Some(built)));
    }
    let port: Arc<dyn LegalPort> = port_memo
        .read()
        .clone()
        .1
        .expect("memoized legal port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_kind = match &entry {
        Entry::Link(Link::Citation(_)) => "request",
        Entry::Link(Link::Request(_)) => "request",
        Entry::Link(Link::Matter(_)) => "matter",
        Entry::Link(Link::Contract(_)) => "contract",
        Entry::Link(Link::Compliance(_)) => "compliance",
        Entry::Link(Link::License(_)) => "license",
        Entry::Link(Link::Template(_)) => "template",
        Entry::Link(Link::Kind(kind, _)) => *kind,
        Entry::Link(Link::Section(kind, _, _)) => *kind,
        Entry::KindList(kind) => *kind,
        Entry::Nav | Entry::Screen(_) | Entry::Unavailable => "request",
    };
    let linked_citation = match &entry {
        Entry::Link(Link::Citation(id)) => Some(id.clone()),
        Entry::Nav | Entry::Link(_) | Entry::Screen(_) | Entry::KindList(_) | Entry::Unavailable => {
            None
        }
    };
    let linked_section = match &entry {
        Entry::Link(Link::Section(_, _, section)) => Some(*section),
        Entry::Nav | Entry::Link(_) | Entry::Screen(_) | Entry::KindList(_) | Entry::Unavailable => {
            None
        }
    };
    let linked_id = match &entry {
        Entry::Link(Link::Citation(id)) => Some(id.clone()),
        Entry::Link(
            Link::Request(id)
            | Link::Matter(id)
            | Link::Contract(id)
            | Link::Compliance(id)
            | Link::License(id)
            | Link::Template(id),
        ) => Some(id.clone()),
        Entry::Link(Link::Kind(_, id)) => Some(id.clone()),
        Entry::Link(Link::Section(_, id, _)) => Some(id.clone()),
        Entry::Nav | Entry::Screen(_) | Entry::KindList(_) | Entry::Unavailable => None,
    };
    let linked_screen = match &entry {
        Entry::Link(Link::Citation(_)) => Screen::Citation,
        Entry::Link(_) => Screen::Record,
        Entry::Screen(tab) => *tab,
        Entry::KindList(_) => Screen::Kinds,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut kind_pick = use_signal(|| linked_kind);
    let mut record_kind = use_signal(|| linked_kind);
    let mut record_text = use_signal(|| linked_id.clone().unwrap_or_default());
    let mut record_id = use_signal(|| linked_id.clone());
    let mut citation_text = use_signal(|| linked_citation.clone().unwrap_or_default());
    let mut citation_id = use_signal(|| linked_citation);
    let mut section_pick = use_signal(|| linked_section);
    let mut seen_entry = use_signal(|| entry.clone());
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some(nav) = follow(&prev, &effect_entry) {
                screen.set(nav.screen);
                section_pick.set(nav.section);
                if let Some(kind) = nav.kind {
                    kind_pick.set(kind);
                    record_kind.set(kind);
                }
                if let Some(id) = &nav.record {
                    record_text.set(id.clone());
                    record_id.set(Some(id.clone()));
                }
                if let Some(id) = &nav.citation {
                    citation_text.set(id.clone());
                    citation_id.set(Some(id.clone()));
                }
            }
        }
    });
    let active = *screen.read();
    let kind_now = *kind_pick.read();
    let record_kind_now = *record_kind.read();
    let record_value = record_text.read().clone();
    let open_record = record_id.read().clone();
    let citation_value = citation_text.read().clone();
    let open_citation = citation_id.read().clone();
    let section_now = *section_pick.read();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "leg-root",
                section { class: "leg-card", aria_label: "Legal record link unavailable",
                    h2 { class: "leg-h2", "Record link unavailable" }
                    p { class: "leg-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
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
        Screen::Deadlines => rsx! {
            div { key: "{active.key()}-{tenant}",
                DeadlinesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Mine => rsx! {
            div { key: "{active.key()}-{tenant}",
                MineView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Citations => rsx! {
            div { key: "{active.key()}-{tenant}",
                CitationsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Citation => rsx! {
            div { key: "{active.key()}-{tenant}",
                div { class: "leg-tools",
                    input {
                        class: "leg-input",
                        type: "text",
                        value: "{citation_value}",
                        placeholder: "Citation source ID",
                        aria_label: "Citation source ID",
                        oninput: move |evt| citation_text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                if let Some(query) = clean_id(&citation_text.read()) {
                                    citation_id.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "leg-btn leg-btn-ghost",
                        type: "button",
                        disabled: !lookup_ready(&citation_value),
                        onclick: move |_| {
                            if let Some(query) = clean_id(&citation_text.read()) {
                                citation_id.set(Some(query));
                            }
                        },
                        "Open citation"
                    }
                }
                if let Some(id) = &open_citation {
                    div { key: "legal-citation-{tenant}-{id}",
                        CitationView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            }
        },
        Screen::Knowledge => rsx! {
            div { key: "{active.key()}-{tenant}",
                KnowledgeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Laws => rsx! {
            div { key: "{active.key()}-{tenant}",
                LawsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Thailand => rsx! {
            div { key: "{active.key()}-{tenant}",
                ThailandView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reports => rsx! {
            div { key: "{active.key()}-{tenant}",
                ReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Releases => rsx! {
            div { key: "{active.key()}-{tenant}",
                ReleasesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Requests => rsx! {
            div { key: "{active.key()}-{tenant}",
                RequestsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Matters => rsx! {
            div { key: "{active.key()}-{tenant}",
                MattersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Contracts => rsx! {
            div { key: "{active.key()}-{tenant}",
                ContractsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Kinds => rsx! {
            div { key: "{active.key()}-{tenant}",
            div { class: "leg-tools", role: "group", aria_label: "Legal kinds",
                for kind in KINDS {
                    button {
                        key: "{kind}",
                        class: "leg-toggle",
                        aria_pressed: if kind_now == kind { "true" } else { "false" },
                        onclick: move |_| kind_pick.set(kind),
                        "{kind_title(kind)}"
                    }
                }
            }
            div { key: "legal-kind-{tenant}-{kind_now}",
                KindsView { port: view.clone(), slug: slug.clone(), kind: kind_now }
            }
            }
        },
        Screen::Create => rsx! {
            div { key: "{active.key()}-{tenant}",
            div { class: "leg-tools", role: "group", aria_label: "Legal kinds",
                for kind in KINDS {
                    button {
                        key: "{kind}",
                        class: "leg-toggle",
                        aria_pressed: if kind_now == kind { "true" } else { "false" },
                        onclick: move |_| kind_pick.set(kind),
                        "{kind_title(kind)}"
                    }
                }
            }
            div { key: "legal-create-{tenant}-{kind_now}",
                CreateView { port: view.clone(), slug: slug.clone(), kind: kind_now }
            }
            }
        },
        Screen::Record => rsx! {
            div { class: "leg-root",
                section { class: "leg-card", aria_label: "Legal record",
                    h2 { class: "leg-h2", "Legal record" }
                    div { class: "leg-tools", role: "group", aria_label: "Legal record kinds",
                        for kind in KINDS {
                            button {
                                key: "{kind}",
                                class: "leg-toggle",
                                aria_pressed: if record_kind_now == kind { "true" } else { "false" },
                                onclick: move |_| {
                                    record_kind.set(kind);
                                    record_id.set(None);
                                    section_pick.set(None);
                                },
                                "{kind_title(kind)}"
                            }
                        }
                    }
                    div { class: "leg-tools",
                        input {
                            class: "leg-input",
                            type: "text",
                            value: "{record_value}",
                            placeholder: "Record number",
                            aria_label: "Record number",
                            oninput: move |evt| record_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    if let Some(query) = clean_id(&record_text.read()) {
                                        record_id.set(Some(query));
                                        section_pick.set(None);
                                    }
                                }
                            },
                        }
                        button {
                            class: "leg-btn leg-btn-ghost",
                            type: "button",
                            disabled: !lookup_ready(&record_value),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&record_text.read()) {
                                    record_id.set(Some(query));
                                    section_pick.set(None);
                                }
                            },
                            "Open record"
                        }
                    }
                }
            }
            if let Some(id) = &open_record {
                match section_now {
                    Some(sec) => match record_kind_now {
                        "compliance" => rsx! {
                            div { key: "legal-section-{tenant}-{record_kind_now}-{sec}-{id}",
                                ComplianceSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: sec.to_owned() }
                            }
                        },
                        "license" => rsx! {
                            div { key: "legal-section-{tenant}-{record_kind_now}-{sec}-{id}",
                                LicenseSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: sec.to_owned() }
                            }
                        },
                        "template" => rsx! {
                            div { key: "legal-section-{tenant}-{record_kind_now}-{sec}-{id}",
                                TemplateSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: sec.to_owned() }
                            }
                        },
                        _ => rsx! {
                            div { key: "legal-section-{tenant}-{record_kind_now}-{sec}-{id}",
                                SectionView { port: view.clone(), slug: slug.clone(), kind: record_kind_now, id: id.clone(), section: sec.to_owned() }
                            }
                        },
                    },
                    None => match record_kind_now {
                        "request" => rsx! {
                            div { key: "legal-record-{tenant}-request-{id}",
                                RequestView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        },
                        "matter" => rsx! {
                            div { key: "legal-record-{tenant}-matter-{id}",
                                MatterView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        },
                        "contract" => rsx! {
                            div { key: "legal-record-{tenant}-contract-{id}",
                                ContractView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        },
                        "compliance" => rsx! {
                            div { key: "legal-record-{tenant}-compliance-{id}",
                                ComplianceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        },
                        "license" => rsx! {
                            div { key: "legal-record-{tenant}-license-{id}",
                                LicenseView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        },
                        "template" => rsx! {
                            div { key: "legal-record-{tenant}-template-{id}",
                                TemplateView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        },
                        kind => rsx! {
                            div { key: "legal-record-{tenant}-{kind}-{id}",
                                KindView { port: view.clone(), slug: slug.clone(), kind, id: id.clone() }
                            }
                        },
                    },
                }
            }
        },
    };
    rsx! {
        div { class: "leg-tools", role: "group", aria_label: "Legal screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: "leg-toggle",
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
        Entry, FollowNav, Gate, Link, Screen, clean_id, entry_for, follow, gate, lookup_ready,
        port_key, section_link_ok, section_query, tenant_key,
    };
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, VirtualDom};
    use dioxus::prelude::Element;
    use erpx_legal_product_ui::{
        HttpLegalPort, LawCorpus, LawSource, LegalDetail, LegalError, LegalPort, LegalRecord,
        LegalReports, RecordActivity, RecordPage, ReleaseGate, ReleaseInputs, ReleaseStatus,
        ReleaseSubmission, RuntimeHealth, RuntimeTask,
    };
    use std::sync::Arc;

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
    fn entry_opens_authorized_tab_routes_in_the_matching_workspace() {
        assert_eq!(
            entry_for("acme", Some("/legal/acme/deadlines".to_owned())),
            Entry::Screen(Screen::Deadlines)
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/mine".to_owned())),
            Entry::Screen(Screen::Mine)
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/citations".to_owned())),
            Entry::Screen(Screen::Citations)
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/knowledge".to_owned())),
            Entry::Screen(Screen::Knowledge)
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/laws".to_owned())),
            Entry::Screen(Screen::Laws)
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/thailand".to_owned())),
            Entry::Screen(Screen::Thailand)
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/reports".to_owned())),
            Entry::Screen(Screen::Reports)
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/release".to_owned())),
            Entry::Screen(Screen::Releases)
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/mine?tab=work".to_owned())),
            Entry::Screen(Screen::Mine)
        );
        for kind in erpx_legal_product_ui::KINDS {
            assert_eq!(
                entry_for("acme", Some(format!("/legal/acme/{kind}"))),
                Entry::KindList(kind),
                "{kind}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/legal/acme/obligation?tab=open".to_owned())),
            Entry::KindList("obligation")
        );
        assert_eq!(
            entry_for("acme", Some("/legal/other/obligation".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/obligation/".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn canonical_entry_opens_authorized_tab_routes_in_the_matching_workspace() {
        for (raw, screen) in [
            ("/holdings/acme/services/legal/deadlines", Screen::Deadlines),
            ("/holdings/acme/services/legal/mine", Screen::Mine),
            ("/holdings/acme/services/legal/citations", Screen::Citations),
            ("/holdings/acme/services/legal/knowledge", Screen::Knowledge),
            ("/holdings/acme/services/legal/laws", Screen::Laws),
            ("/holdings/acme/services/legal/thailand", Screen::Thailand),
            ("/holdings/acme/services/legal/reports", Screen::Reports),
            ("/holdings/acme/services/legal/release", Screen::Releases),
            (
                "/holdings/acme/@record/services/legal/mine",
                Screen::Mine,
            ),
            (
                "/holdings/acme/branches/main/services/legal/reports",
                Screen::Reports,
            ),
            (
                "/holdings/acme/departments/ops/services/legal/release",
                Screen::Releases,
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Screen(screen),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/compliance".to_owned())
            ),
            Entry::KindList("compliance")
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/holdings/acme/services/legal/bogus",
            "/holdings/acme/services/legal/releases",
            "/holdings/other/services/legal/mine",
            "/holdings/acme/services/legal/mine/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn entry_denies_unsupported_tab_routes() {
        assert_eq!(
            entry_for("acme", Some("/legal/acme/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/releases".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/other/mine".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/other/release".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/mine/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/release/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/mine/".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn missing_tabs_render_authorized_screens_behind_the_gate() {
        assert!(Screen::all().contains(&Screen::Mine));
        assert_eq!(Screen::Mine.key(), "legal-mine");
        assert_eq!(Screen::Mine.label(), "Mine");
        assert!(Screen::all().contains(&Screen::Citations));
        assert_eq!(Screen::Citations.key(), "legal-citations");
        assert_eq!(Screen::Citations.label(), "Citations");
        assert!(Screen::all().contains(&Screen::Knowledge));
        assert_eq!(Screen::Knowledge.key(), "legal-knowledge");
        assert_eq!(Screen::Knowledge.label(), "Knowledge");
        assert!(Screen::all().contains(&Screen::Laws));
        assert_eq!(Screen::Laws.key(), "legal-laws");
        assert_eq!(Screen::Laws.label(), "Laws");
        assert!(Screen::all().contains(&Screen::Thailand));
        assert_eq!(Screen::Thailand.key(), "legal-thailand");
        assert_eq!(Screen::Thailand.label(), "Thailand");
        assert!(Screen::all().contains(&Screen::Reports));
        assert_eq!(Screen::Reports.key(), "legal-reports");
        assert_eq!(Screen::Reports.label(), "Reports");
        assert!(Screen::all().contains(&Screen::Releases));
        assert_eq!(Screen::Releases.key(), "legal-releases");
        assert_eq!(Screen::Releases.label(), "Releases");
        let source = include_str!("legal.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("MineList(port.0, slug)"));
        assert!(production.contains("CitationList(port.0, slug)"));
        assert!(production.contains("KnowledgeList(port.0, slug)"));
        assert!(production.contains("LawsList(port.0, slug)"));
        assert!(production.contains("ThailandList(port.0, slug)"));
        assert!(production.contains("ReportsList(port.0, slug)"));
        assert!(production.contains("ReleasesList(port.0, slug)"));
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLegalPort::new").expect("port");
        for view in [
            "MineView { port: view.clone(), slug: slug.clone() }",
            "CitationsView { port: view.clone(), slug: slug.clone() }",
            "KnowledgeView { port: view.clone(), slug: slug.clone() }",
            "LawsView { port: view.clone(), slug: slug.clone() }",
            "ThailandView { port: view.clone(), slug: slug.clone() }",
            "ReportsView { port: view.clone(), slug: slug.clone() }",
            "ReleasesView { port: view.clone(), slug: slug.clone() }",
        ] {
            let at = mount.find(view).expect("tab view behind the gate");
            assert!(gate_at < port && port < at, "{view}");
        }
        let tabs = [
            (
                "Screen::Mine =>",
                "MineView { port: view.clone(), slug: slug.clone() }",
            ),
            (
                "Screen::Citations =>",
                "CitationsView { port: view.clone(), slug: slug.clone() }",
            ),
            (
                "Screen::Knowledge =>",
                "KnowledgeView { port: view.clone(), slug: slug.clone() }",
            ),
            (
                "Screen::Laws =>",
                "LawsView { port: view.clone(), slug: slug.clone() }",
            ),
            (
                "Screen::Thailand =>",
                "ThailandView { port: view.clone(), slug: slug.clone() }",
            ),
            (
                "Screen::Reports =>",
                "ReportsView { port: view.clone(), slug: slug.clone() }",
            ),
            (
                "Screen::Releases =>",
                "ReleasesView { port: view.clone(), slug: slug.clone() }",
            ),
        ];
        for (index, (arm, view)) in tabs.iter().enumerate() {
            let arm_at = mount.find(arm).expect("tab arm");
            let view_at = mount.find(view).expect("tab view");
            let next_at = if index + 1 < tabs.len() {
                mount.find(tabs[index + 1].0).expect("next tab arm")
            } else {
                mount.find("Screen::Requests =>").expect("requests arm")
            };
            assert!(arm_at < view_at && view_at < next_at, "{arm} -> {view}");
        }
        assert!(mount.contains("Entry::Screen(tab) => *tab"));
    }

    fn tab_record(id: &str, kind: &str, title: &str) -> LegalRecord {
        LegalRecord {
            id: id.to_owned(),
            kind: kind.to_owned(),
            title: title.to_owned(),
            description: "d".to_owned(),
            classification: "confidential".to_owned(),
            jurisdiction: "Thailand".to_owned(),
            priority: "high".to_owned(),
            due_date: "2026-01-31".to_owned(),
            owner_id: "u1".to_owned(),
            state: "active".to_owned(),
        }
    }

    struct TabsFake;

    impl LegalPort for TabsFake {
        fn list_kind<'a>(
            &'a self,
            kind: &'a str,
            page: i64,
        ) -> erpx_legal_product_ui::port::Fut<'a, RecordPage> {
            let items = match kind {
                "request" => vec![tab_record("r1", "request", "Review NDA")],
                "rule" => vec![tab_record("rule1", "rule", "Labour protection rule")],
                _ => Vec::new(),
            };
            Box::pin(async move {
                Ok(RecordPage {
                    total: items.len() as i64,
                    items,
                    page,
                    has_more: false,
                })
            })
        }

        fn list_mine<'a>(
            &'a self,
            kind: &'a str,
            page: i64,
        ) -> erpx_legal_product_ui::port::Fut<'a, RecordPage> {
            let items = if kind == "request" {
                vec![tab_record("r1", "request", "Review NDA")]
            } else {
                Vec::new()
            };
            Box::pin(async move {
                Ok(RecordPage {
                    total: items.len() as i64,
                    items,
                    page,
                    has_more: false,
                })
            })
        }

        fn get_kind<'a>(
            &'a self,
            _kind: &'a str,
            _id: &'a str,
        ) -> erpx_legal_product_ui::port::Fut<'a, Option<LegalDetail>> {
            Box::pin(async move { Ok(None) })
        }

        fn activity_kind<'a>(
            &'a self,
            _kind: &'a str,
            _id: &'a str,
        ) -> erpx_legal_product_ui::port::Fut<'a, Option<RecordActivity>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_laws<'a>(
            &'a self,
            _rule_id: &'a str,
        ) -> erpx_legal_product_ui::port::Fut<'a, LawCorpus> {
            Box::pin(async move {
                Ok(LawCorpus {
                    notice: "Official law corpus".to_owned(),
                    sources: vec![LawSource {
                        id: "src1".to_owned(),
                        rule_id: "rule1".to_owned(),
                        title: "Labour Act official text".to_owned(),
                        source_url: "https://www.moi.go.th/law".to_owned(),
                        state: "pending".to_owned(),
                        version: 1,
                        record_title: "Labour protection rule".to_owned(),
                    }],
                    revisions: Vec::new(),
                    applicability: Vec::new(),
                    checks: Vec::new(),
                    impacts: Vec::new(),
                    text_review_count: 0,
                    chunk_count: 0,
                })
            })
        }

        fn list_reports<'a>(&'a self) -> erpx_legal_product_ui::port::Fut<'a, LegalReports> {
            Box::pin(async move {
                Ok(LegalReports {
                    as_of: 1_770_000_000_000,
                    registers: Vec::new(),
                    upcoming: Vec::new(),
                    workflows: Vec::new(),
                    costs: Vec::new(),
                    access: Vec::new(),
                    jobs: Vec::new(),
                    invitations: Vec::new(),
                })
            })
        }

        fn release_status<'a>(&'a self) -> erpx_legal_product_ui::port::Fut<'a, ReleaseStatus> {
            Box::pin(async move {
                Ok(ReleaseStatus {
                    state: "pending".to_owned(),
                    inputs: ReleaseInputs {
                        scope_version: "scope-2026-01".to_owned(),
                        software_version: "1.2.3".to_owned(),
                        configuration_revision: 7,
                        setup_version: 3,
                        setup_accepted: true,
                        establishment_count: 2,
                        currency_compatible: true,
                    },
                    release: Some(ReleaseSubmission {
                        id: "rel1".to_owned(),
                        version: 1,
                        requested_by: "u-admin".to_owned(),
                        reason: "Initial Company acceptance".to_owned(),
                        scope_version: "scope-2026-01".to_owned(),
                        software_version: "1.2.3".to_owned(),
                        configuration_revision: 7,
                        setup_version: 3,
                        evidence_sha256: "abc123".to_owned(),
                        evidence: Default::default(),
                        revoked_at: None,
                        created_at: 1_770_000_000_000,
                    }),
                    gates: vec![ReleaseGate {
                        id: "legal-review".to_owned(),
                        label: "Legal review".to_owned(),
                        owner: "Legal lead".to_owned(),
                        permission: "legal.release.review".to_owned(),
                        state: "pending".to_owned(),
                        reviewer_id: None,
                        reason: None,
                        reviewed_at: None,
                    }],
                    blockers: vec!["Legal evidence review is pending.".to_owned()],
                })
            })
        }

        fn runtime_health<'a>(&'a self) -> erpx_legal_product_ui::port::Fut<'a, RuntimeHealth> {
            Box::pin(async move {
                Ok(RuntimeHealth {
                    company_ready: true,
                    notice: "Attributed workers reporting.".to_owned(),
                    tasks: vec![RuntimeTask {
                        task: "evidence_extract".to_owned(),
                        stale: false,
                        failure_count: 0,
                        last_error: None,
                    }],
                })
            })
        }
    }

    #[derive(Clone, PartialEq)]
    struct TabProps {
        port: super::Port,
        slug: String,
    }

    fn mine_tab(props: TabProps) -> Element {
        super::MineView(super::MineViewProps { port: props.port, slug: props.slug })
    }

    fn citations_tab(props: TabProps) -> Element {
        super::CitationsView(super::CitationsViewProps { port: props.port, slug: props.slug })
    }

    fn knowledge_tab(props: TabProps) -> Element {
        super::KnowledgeView(super::KnowledgeViewProps { port: props.port, slug: props.slug })
    }

    fn laws_tab(props: TabProps) -> Element {
        super::LawsView(super::LawsViewProps { port: props.port, slug: props.slug })
    }

    fn thailand_tab(props: TabProps) -> Element {
        super::ThailandView(super::ThailandViewProps { port: props.port, slug: props.slug })
    }

    fn reports_tab(props: TabProps) -> Element {
        super::ReportsView(super::ReportsViewProps { port: props.port, slug: props.slug })
    }

    fn releases_tab(props: TabProps) -> Element {
        super::ReleasesView(super::ReleasesViewProps { port: props.port, slug: props.slug })
    }

    fn collect_tab_texts(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn render_tab(root: fn(TabProps) -> Element) -> Vec<String> {
        let mut dom = VirtualDom::new_with_props(
            root,
            TabProps {
                port: super::Port(Arc::new(TabsFake)),
                slug: "acme".to_owned(),
            },
        );
        let mut texts = Vec::new();
        collect_tab_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_tab_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        texts
    }

    #[test]
    fn standalone_tabs_render_their_product_screens() {
        let tabs: [(fn(TabProps) -> Element, &[&str]); 7] = [
            (
                mine_tab,
                &[
                    "My legal work",
                    "Review NDA",
                    "/holdings/acme/services/legal/request/r1",
                ],
            ),
            (
                citations_tab,
                &[
                    "Citations",
                    "Open a reviewed passage or a law source by its citation source ID.",
                    "Citation source",
                ],
            ),
            (
                knowledge_tab,
                &["Knowledge", "Search term", "Search documents and laws"],
            ),
            (
                laws_tab,
                &[
                    "Official law corpus",
                    "Labour Act official text",
                    "Labour protection rule",
                ],
            ),
            (
                thailand_tab,
                &[
                    "Thailand legal resources",
                    "6 review topics",
                    "4 contract templates",
                    "Preview Thailand drafts",
                ],
            ),
            (
                reports_tab,
                &["Reports", "Refresh reports", "No matching records"],
            ),
            (
                releases_tab,
                &["Releases", "1.2.3", "Legal review", "evidence extract"],
            ),
        ];
        for (root, markers) in tabs {
            let texts = render_tab(root);
            for marker in markers {
                assert!(
                    texts.iter().any(|text| text.contains(marker)),
                    "missing {marker:?} in {texts:?}"
                );
            }
            assert!(
                !texts.iter().any(|text| text.contains("Access denied")),
                "tab rendered a denied placeholder: {texts:?}"
            );
        }
    }

    #[test]
    fn second_window_citation_route_uses_shared_record_behind_the_gate() {
        assert_eq!(
            entry_for("northstar", Some("/legal/northstar/citation/c9".to_owned())),
            Entry::Link(Link::Citation("c9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/legal/northstar/citation/c9?tab=source".to_owned())
            ),
            Entry::Link(Link::Citation("c9".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/northstar/citation/c9".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("northstar", Some("/legal/northstar/citation/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(Screen::Citation.key(), "legal-citation");
        assert_eq!(Screen::Citation.label(), "Citation");
        let source = include_str!("legal.rs");
        assert!(source.contains("CitationRecord(port.0, slug, id)"));
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLegalPort::new").expect("port");
        let view = mount
            .find("CitationView { port: view.clone(), slug: slug.clone(), id: id.clone() }")
            .expect("citation view behind the gate");
        assert!(gate_at < port && port < view);
        assert!(mount.contains("Entry::Link(Link::Citation(_)) => Screen::Citation"));
        assert!(mount.contains("Screen::Citation =>"));
        assert!(mount.contains("legal-citation-{tenant}-{id}"));
    }

    #[test]
    fn lookup_ready_needs_a_product_valid_id() {
        assert!(!lookup_ready(""));
        assert!(!lookup_ready("   "));
        assert!(lookup_ready(" r1 "));
        assert!(lookup_ready(&"x".repeat(200)));
        assert!(!lookup_ready(&"x".repeat(201)));
        assert!(!lookup_ready("r\n1"));
        assert_eq!(clean_id("  r1  ").as_deref(), Some("r1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/r1".to_owned())),
            Entry::Link(Link::Request("r1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/matter/m1".to_owned())),
            Entry::Link(Link::Matter("m1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/contract/c1".to_owned())),
            Entry::Link(Link::Contract("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/obligation/o1".to_owned())),
            Entry::Link(Link::Kind("obligation", "o1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/r1?tab=docs".to_owned())),
            Entry::Link(Link::Request("r1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/legal/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/legal/other/request/r1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal//request/r1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/bogus/r1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal//acme/request/r1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/ r1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/legal/acme/matter/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn query_record_on_nav_path_opens_the_typed_record() {
        assert_eq!(
            entry_for("acme", Some("/legal/acme?record=r1&kind=request".to_owned())),
            Entry::Link(Link::Request("r1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme?record=m1&kind=matter".to_owned())),
            Entry::Link(Link::Matter("m1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme?record=c1&kind=contract".to_owned())),
            Entry::Link(Link::Contract("c1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/legal/acme?kind=obligation&record=o1&tab=docs".to_owned())
            ),
            Entry::Link(Link::Kind("obligation", "o1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme?record=r%2d1&kind=request".to_owned())),
            Entry::Link(Link::Request("r-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme?kind=rule".to_owned())),
            Entry::KindList("rule")
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme?tab=work".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme#?record=r1&kind=request".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn query_record_fails_closed_without_a_valid_kind_or_id() {
        for raw in [
            "/legal/acme?record=r1",
            "/legal/acme?record=r1&kind=bogus",
            "/legal/acme?record=r1&kind=citation",
            "/legal/acme?record=&kind=request",
            "/legal/acme?record=r1&record=r2&kind=request",
            "/legal/acme?record=r1&kind=request&kind=matter",
            "/legal/acme?record=%zz&kind=request",
            "/legal/acme?record=%20r1&kind=request",
            "/legal/acme?record=r%201&kind=request",
            "/legal/acme?kind=bogus",
            "/legal/other?record=r1&kind=request",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn follow_replaces_stale_record_on_same_window_change_and_back() {
        let first = Entry::Link(Link::Request("r1".to_owned()));
        let second = Entry::Link(Link::Request("r2".to_owned()));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(
            follow(&Entry::Nav, &second),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("request"),
                record: Some("r2".to_owned()),
                citation: None,
                section: None,
            })
        );
        assert_eq!(
            follow(&first, &second).map(|nav| nav.record),
            Some(Some("r2".to_owned()))
        );
        assert_eq!(
            follow(&first, &Entry::Nav),
            Some(FollowNav {
                screen: Screen::Home,
                kind: None,
                record: None,
                citation: None,
                section: None,
            })
        );
        assert_eq!(follow(&first, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &second).map(|nav| nav.record),
            Some(Some("r2".to_owned()))
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::Link(Link::Citation("c9".to_owned()))),
            Some(FollowNav {
                screen: Screen::Citation,
                kind: Some("request"),
                record: Some("c9".to_owned()),
                citation: Some("c9".to_owned()),
                section: None,
            })
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &Entry::Link(Link::Kind("obligation", "o1".to_owned()))
            ),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("obligation"),
                record: Some("o1".to_owned()),
                citation: None,
                section: None,
            })
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::Screen(Screen::Mine)),
            Some(FollowNav {
                screen: Screen::Mine,
                kind: None,
                record: None,
                citation: None,
                section: None,
            })
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::KindList("rule")),
            Some(FollowNav {
                screen: Screen::Kinds,
                kind: Some("rule"),
                record: None,
                citation: None,
                section: None,
            })
        );
        let queried = entry_for("acme", Some("/legal/acme?record=m1&kind=matter".to_owned()));
        assert_eq!(
            follow(&first, &queried),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("matter"),
                record: Some("m1".to_owned()),
                citation: None,
                section: None,
            })
        );
    }

    #[test]
    fn back_forward_uses_the_shared_route_tick_unconditionally_before_the_gate() {
        let source = include_str!("legal.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert_eq!(
            mount.matches("crate::select::use_route_tick()").count(),
            1
        );
        let tick = mount
            .find("crate::select::use_route_tick()")
            .expect("shared tick");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        assert!(tick < gate_at && gate_at < entry_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        assert!(!mount.contains("watched"));
        assert!(!mount.contains("use_signal(|| 0u64)"));
        assert!(mount.contains("if prev != effect_entry"));
        let first = entry_for("acme", Some("/legal/acme/request/r1".to_owned()));
        let moved = entry_for("acme", Some("/legal/acme/request/r2".to_owned()));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(
            follow(&first, &moved).map(|nav| nav.record),
            Some(Some("r2".to_owned()))
        );
        let foreign =
            entry_for("acme", Some("/legal/other/request/r2".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        assert_eq!(
            follow(
                &moved,
                &entry_for("acme", Some("/legal/acme".to_owned()))
            ),
            Some(FollowNav {
                screen: Screen::Home,
                kind: None,
                record: None,
                citation: None,
                section: None,
            })
        );
    }

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_six_stamps() {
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
    fn denied_session_and_mismatched_fallback_never_open_the_gate() {
        let live = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let fallback = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let denied =
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), true)
                .ok()
                .flatten();
        assert_eq!(gate(denied), Gate::SignInRequired);
        let denied_fallback =
            crate::select::resolve_context(None, Some(fallback.clone()), true)
                .ok()
                .flatten();
        assert_eq!(gate(denied_fallback), Gate::SignInRequired);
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
                crate::select::resolve_context(Some(live.clone()), Some(contested), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(mismatched), Gate::SignInRequired);
        }
        let agreed =
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), false)
                .ok()
                .flatten();
        assert!(matches!(gate(agreed), Gate::Open(_)));
        let fallback_only = crate::select::resolve_context(None, Some(fallback), false)
            .ok()
            .flatten();
        assert!(matches!(gate(fallback_only), Gate::Open(_)));
    }

    #[test]
    fn changed_context_reopens_with_new_tenant_key_or_fails_closed() {
        let before = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("before");
        let after = erpx_client::Context::new(
            "co-acme",
            "as-7",
            5,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("after");
        let stale =
            crate::select::resolve_context(Some(after.clone()), Some(before.clone()), false)
                .ok()
                .flatten();
        assert_eq!(gate(stale), Gate::SignInRequired);
        let agreed =
            crate::select::resolve_context(Some(after.clone()), Some(after.clone()), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(agreed) else {
            panic!("changed agreeing context must reopen the gate");
        };
        assert_eq!(open.revision(), 5);
        assert_ne!(tenant_key(&open), tenant_key(&before));
        let live_only = crate::select::resolve_context(Some(after), None, false)
            .ok()
            .flatten();
        assert!(matches!(gate(live_only), Gate::Open(_)));
    }

    #[test]
    fn tenant_key_changes_on_any_stamp_and_ignores_the_proof() {
        let base = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("base");
        let same = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("same");
        assert_eq!(tenant_key(&base), tenant_key(&same));
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("company"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("assignment"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("revision"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("version"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("branch"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("department"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("unscoped"),
        ] {
            assert_ne!(tenant_key(&base), tenant_key(&changed));
        }
        let split_a = erpx_client::Context::new("co-a:b", "c", 4, 2, None, None).expect("split a");
        let split_b = erpx_client::Context::new("co-a", "b:c", 4, 2, None, None).expect("split b");
        assert_ne!(tenant_key(&split_a), tenant_key(&split_b));
        assert_eq!(
            tenant_key(&base.clone().with_proof("proof-a")),
            tenant_key(&base.with_proof("proof-b"))
        );
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_legal_fetch() {
        let source = include_str!("legal.rs");
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLegalPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        let resolved = mount.find("resolve_context").expect("resolved context");
        assert!(boot < resolved && resolved < gate_at);
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(
            "let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);"
        ));
        assert_eq!(
            mount.matches("crate::select::use_bound_context(&stand)").count(),
            1
        );
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(!mount.contains(".or(fallback)"));
        let fallback_at = mount
            .find("crate::select::context(\"LEGAL\")")
            .expect("fallback");
        assert!(fallback_at < boot);
        let user_at = mount.find(".with_context_user(user_id)").expect("user");
        assert!(gate_at < port && port < user_at);
        assert!(!mount.contains("crate::select::live_context"));
        assert!(mount.contains("tenant_key(&context)"));
        assert!(!source.contains(concat!("fn live_", "context(")));
        assert!(!source.contains(concat!("fn company_", "selector()")));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }

    #[test]
    fn standalone_mounts_create_for_the_picked_kind() {
        let source = include_str!("legal.rs");
        assert!(source.contains("KindCreate(port.0, slug, kind)"));
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("Screen::Create =>"));
        assert!(mount.contains("legal-create-{tenant}-{kind_now}"));
        assert!(
            mount.contains("CreateView { port: view.clone(), slug: slug.clone(), kind: kind_now }")
        );
        assert!(Screen::all().contains(&Screen::Create));
        assert_eq!(Screen::Create.key(), "legal-create");
        assert_eq!(Screen::Create.label(), "Create");
    }

    #[test]
    fn kind_list_route_opens_kinds_screen_behind_the_gate() {
        let source = include_str!("legal.rs");
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let list_at =
            mount.find("Entry::KindList(_) => Screen::Kinds").expect("kind list screen");
        let pick_at = mount.find("use_signal(|| linked_kind)").expect("seeded kind");
        let view_at = mount
            .find("KindsView { port: view.clone(), slug: slug.clone(), kind: kind_now }")
            .expect("kind list view");
        assert!(gate_at < list_at && gate_at < pick_at && pick_at < view_at);
        assert!(mount.contains("Entry::KindList(kind) => *kind"));
        assert!(mount.contains("Screen::Kinds =>"));
        assert_eq!(
            entry_for("acme", Some("/legal/acme/rule".to_owned())),
            Entry::KindList("rule")
        );
    }

    #[test]
    fn record_section_route_opens_the_shared_section_record_behind_the_gate() {
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/r1/holds".to_owned())),
            Entry::Link(Link::Section("request", "r1".to_owned(), "holds"))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/obligation/o1/overview".to_owned())),
            Entry::Link(Link::Section("obligation", "o1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/legal/acme/matter/m1/documents?tab=x".to_owned())
            ),
            Entry::Link(Link::Section("matter", "m1".to_owned(), "documents"))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/other/request/r1/holds".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/r1/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/citations/c9/holds".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/has space/holds".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/r1/holds/extra".to_owned())),
            Entry::Unavailable
        );
        let sectioned = entry_for("acme", Some("/legal/acme/request/r1/holds".to_owned()));
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("request"),
                record: Some("r1".to_owned()),
                citation: None,
                section: Some("holds"),
            })
        );
        assert_eq!(
            follow(&sectioned, &Entry::Nav).map(|nav| nav.section),
            Some(None)
        );
        let plain = entry_for("acme", Some("/legal/acme/request/r1".to_owned()));
        assert_eq!(follow(&sectioned, &plain).map(|nav| nav.section), Some(None));
        let source = include_str!("legal.rs");
        assert!(source.contains("KindSectionRecord(port.0, slug, kind, id, section)"));
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLegalPort::new").expect("port");
        let view = mount
            .find("SectionView { port: view.clone(), slug: slug.clone(), kind: record_kind_now, id: id.clone(), section: sec.to_owned() }")
            .expect("section view behind the gate");
        assert!(gate_at < port && port < view);
        assert!(mount.contains("Entry::Link(Link::Section(kind, _, _)) => *kind"));
        assert!(mount.contains("Entry::Link(Link::Section(_, id, _)) => Some(id.clone())"));
        assert!(mount.contains("use_signal(|| linked_section)"));
        assert!(mount.contains("section_pick.set(nav.section);"));
        assert!(mount.contains("section_pick.set(None);"));
        assert!(mount.contains("legal-section-{tenant}-{record_kind_now}-{sec}-{id}"));
    }

    #[test]
    fn record_section_query_rejects_conflicts_repeats_and_bad_encoding() {
        for raw in [
            "/legal/acme/request/r1?recordSection=bogus",
            "/legal/acme/request/r1?recordSection=",
            "/legal/acme/request/r1?recordSection=%zz",
            "/legal/acme/request/r1?section=holds&section=holds",
            "/legal/acme/request/r1?recordSection=holds&record%53ection=holds",
            "/legal/acme/matter/m1?%73ection=bogus",
            "/legal/acme/obligation/o1?recordSection=overview&section=overview",
            "/legal/acme/request/r1/holds?section=documents",
            "/legal/acme/request/r1/holds?%73ection=documents",
            "/legal/acme/request/r1/holds?section=holds&recordSection=holds",
            "/legal/acme/request/r1/holds?recordSection=%zz",
            "/legal/acme?record=r1&kind=request&section=bogus",
            "/legal/acme?record=r1&kind=request&section=holds&section=holds",
            "/holdings/acme/services/legal/request/r1?recordSection=bogus",
            "/holdings/acme/@record/services/legal/compliance/k1/overview?section=documents",
            "/holdings/acme/services/legal/compliance/k1?section=overview&recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/r1?section=holds".to_owned())),
            Entry::Link(Link::Section("request", "r1".to_owned(), "holds"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/legal/acme?record=m1&kind=matter&recordSection=documents".to_owned())
            ),
            Entry::Link(Link::Section("matter", "m1".to_owned(), "documents"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/compliance/k1?section=overview".to_owned())
            ),
            Entry::Link(Link::Section("compliance", "k1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/services/legal/matter/m1?section=documents".to_owned())
            ),
            Entry::Link(Link::Section("matter", "m1".to_owned(), "documents"))
        );
        let queried_section = entry_for(
            "acme",
            Some("/legal/acme?record=m1&kind=matter&section=documents".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &queried_section).map(|nav| nav.section),
            Some(Some("documents"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/legal/acme/request/r1/holds?section=holds".to_owned())
            ),
            Entry::Link(Link::Section("request", "r1".to_owned(), "holds"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/legal/acme/request/r1/holds?%73ection=%68olds".to_owned())
            ),
            Entry::Link(Link::Section("request", "r1".to_owned(), "holds"))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/request/r1?tab=docs".to_owned())),
            Entry::Link(Link::Request("r1".to_owned()))
        );
        assert_eq!(
            section_query("/legal/acme/request/r1?section=holds"),
            Ok(Some("holds"))
        );
        assert_eq!(section_query("/legal/acme/request/r1?tab=docs"), Ok(None));
        assert!(section_query("/legal/acme/request/r1?section=bogus").is_err());
        assert!(section_link_ok(
            "/legal/acme/request/r1/holds?section=holds",
            "holds"
        ));
        assert!(!section_link_ok(
            "/legal/acme/request/r1/holds?section=documents",
            "holds"
        ));
        let source = include_str!("legal.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("record_section_from_raw(raw, &RECORD_SECTIONS)"));
        assert!(production.contains("record_entry(kind, id.to_owned(), section)"));
        assert!(production.contains("record_entry(kind, id, section)"));
    }

    #[test]
    fn canonical_detail_and_section_open_and_restore_in_the_matching_workspace() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/compliance/k1".to_owned())
            ),
            Entry::Link(Link::Compliance("k1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/services/legal/compliance/k1".to_owned())
            ),
            Entry::Link(Link::Compliance("k1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/services/legal/compliance/k1?tab=docs".to_owned())
            ),
            Entry::Link(Link::Compliance("k1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/request/r1".to_owned())
            ),
            Entry::Link(Link::Request("r1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/services/legal/matter/m1".to_owned())
            ),
            Entry::Link(Link::Matter("m1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/contract/c1".to_owned())
            ),
            Entry::Link(Link::Contract("c1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/citations/c9".to_owned())
            ),
            Entry::Link(Link::Citation("c9".to_owned()))
        );
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/@record/services/legal/compliance/k1/overview".to_owned()),
        );
        assert_eq!(
            sectioned,
            Entry::Link(Link::Section("compliance", "k1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/compliance/k1/documents".to_owned())
            ),
            Entry::Link(Link::Section("compliance", "k1".to_owned(), "documents"))
        );
        let plain = entry_for(
            "acme",
            Some("/holdings/acme/@record/services/legal/compliance/k1".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("compliance"),
                record: Some("k1".to_owned()),
                citation: None,
                section: Some("overview"),
            })
        );
        assert_eq!(
            follow(&sectioned, &plain).map(|nav| (nav.record, nav.section)),
            Some((Some("k1".to_owned()), None))
        );
        assert_eq!(
            follow(&plain, &sectioned).map(|nav| nav.section),
            Some(Some("overview"))
        );
        assert_eq!(
            follow(&sectioned, &Entry::Nav),
            Some(FollowNav {
                screen: Screen::Home,
                kind: None,
                record: None,
                citation: None,
                section: None,
            })
        );
    }

    #[test]
    fn canonical_detail_fails_closed_and_unrelated_holdings_preserve_nav() {
        for raw in [
            "/holdings/other/services/legal/compliance/k1",
            "/holdings/other/@record/services/legal/compliance/k1/overview",
            "/holdings/ACME/services/legal/compliance/k1",
            "/holdings//services/legal/compliance/k1",
            "/holdings/acme/services/legal/bogus/k1",
            "/holdings/acme/services/legal/compliance/has space",
            "/holdings/acme/services/legal/compliance/ k1",
            "/holdings/acme/services/legal/compliance/",
            "/holdings/acme/services/legal/compliance/k1/bogus",
            "/holdings/acme/services/legal/compliance/k1/Overview",
            "/holdings/acme/services/legal/compliance/k1/",
            "/holdings/acme/services/legal/compliance/k1/overview/extra",
            "/holdings/acme/services/legal/citations/c9/overview",
            "/holdings/acme/@record/services/legal/compliance/k1/bogus",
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
                Some(format!("/holdings/acme/services/legal/compliance/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme",
            "/holdings/acme/other",
            "/holdings/acme/services/other/compliance/k1",
            "/holdings/acme/@record/other/compliance/k1",
            "/holdings/acme/services/legal",
            "/holdings/other/other",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/@record/services/legal/compliance/k1".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &foreign), None);
    }

    #[test]
    fn canonical_compliance_section_opens_across_workspace_aliases_and_fails_closed() {
        let sectioned = Entry::Link(Link::Section("compliance", "k1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/services/legal/compliance/k1/overview",
            "/holdings/acme/@record/services/legal/compliance/k1/overview",
            "/holdings/acme/branches/main/services/legal/compliance/k1/overview",
            "/holdings/acme/departments/ops/services/legal/compliance/k1/overview",
            "/holdings/acme/branches/main/departments/ops/services/legal/compliance/k1/overview",
            "/holdings/acme/branches/main/@record/services/legal/compliance/k1/overview",
            "/holdings/acme/branches/main/departments/ops/@record/services/legal/compliance/k1/overview",
            "/legal/acme/compliance/k1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), sectioned, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main/services/legal/compliance/k1".to_owned())
            ),
            Entry::Link(Link::Compliance("k1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/compliance/k%2D1/%6Fverview".to_owned())
            ),
            Entry::Link(Link::Section("compliance", "k-1".to_owned(), "overview"))
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some(
                        "/holdings/acme/branches/main/departments/ops/@record/services/legal/compliance/k1/documents"
                            .to_owned()
                    )
                )
            ),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("compliance"),
                record: Some("k1".to_owned()),
                citation: None,
                section: Some("documents"),
            })
        );
        for raw in [
            "/holdings/other/branches/main/services/legal/compliance/k1/overview",
            "/holdings/acme/branches/main/services/legal/compliance//overview",
            "/holdings/acme/branches/main/services/legal/compliance/",
            "/holdings/acme/branches/main/services/legal/compliance/k1/bogus",
            "/holdings/acme/branches/main/services/legal/compliance/k1/Overview",
            "/holdings/acme/branches//services/legal/compliance/k1/overview",
            "/holdings/acme/branches/main%2Fevil/services/legal/compliance/k1/overview",
            "/holdings/acme/branches/../services/legal/compliance/k1/overview",
            "/holdings/acme/departments/ops/branches/main/services/legal/compliance/k1/overview",
            "/holdings/acme/branches/main/branches/east/services/legal/compliance/k1/overview",
            "/holdings/acme/bogus/services/legal/compliance/k1/overview",
            "/holdings/acme/branches/main/services/legal/compliance/k%2F1/overview",
            "/holdings/acme/branches/main/services/legal/compliance/has%20space/overview",
            "/holdings/acme/branches/main/services/legal/compliance/k%zz/overview",
            "/holdings/acme/branches/main/services/legal/compliance/k1/over%zzview",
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
                Some(
                    format!(
                        "/holdings/acme/branches/main/services/legal/compliance/{}/overview",
                        "x".repeat(201)
                    )
                )
            ),
            Entry::Unavailable
        );
        let source = include_str!("legal.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("ComplianceSectionRecord(port.0, slug, id, section)"));
        assert!(production.contains("\"compliance\" => rsx! {"));
    }

    #[test]
    fn legacy_plural_citations_route_opens_the_shared_citation_record() {
        assert_eq!(
            entry_for("acme", Some("/legal/acme/citations/c9".to_owned())),
            Entry::Link(Link::Citation("c9".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/citations/c9?asOf=2026-01-01".to_owned())),
            Entry::Link(Link::Citation("c9".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/legal/other/citations/c9".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/legal/acme/citations/has space".to_owned())),
            Entry::Unavailable
        );
        let plural = entry_for("acme", Some("/legal/acme/citations/c9".to_owned()));
        assert_eq!(
            follow(&Entry::Nav, &plural).map(|nav| nav.citation),
            Some(Some("c9".to_owned()))
        );
        let source = include_str!("legal.rs");
        assert!(source.contains("\"citation\" | \"citations\" => Entry::Link(Link::Citation(id.to_owned()))"));
    }

    #[test]
    fn port_key_stable_until_actor_scope_session_or_slug_changes() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(
                company,
                assignment,
                revision,
                version,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context")
        };
        let context = ctx("co-acme", "as-7", 4, 2);
        let headers = vec![
            ("cookie".to_owned(), "session-secret-a".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        let first = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            Some(&context),
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&context),
                Some("u-1"),
            )
        );
        assert!(!first.contains("session-secret-a"));
        let proofed = context.clone().with_proof("proof-secret-a");
        let proofed_key = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            Some(&proofed),
            Some("u-1"),
        );
        assert!(!proofed_key.contains("proof-secret-a"));
        assert_ne!(proofed_key, first);
        let reproofed = proofed.clone().with_proof("proof-secret-b");
        assert_ne!(
            proofed_key,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&reproofed),
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3101",
                "acme",
                &headers,
                Some(&context),
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "north",
                &headers,
                Some(&context),
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&context),
                Some("u-2"),
            )
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &headers, Some(&context), None)
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &headers, None, Some("u-1"))
        );
        let rotated = vec![
            ("cookie".to_owned(), "session-secret-b".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        let rotated_key = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &rotated,
            Some(&context),
            Some("u-1"),
        );
        assert_ne!(first, rotated_key);
        assert!(!rotated_key.contains("session-secret-b"));
        let collide_a = ctx("co-acme-x", "as-7", 4, 2);
        let collide_b = ctx("co-acme", "x-as-7", 4, 2);
        assert_ne!(
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&collide_a),
                Some("u-1"),
            ),
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&collide_b),
                Some("u-1"),
            )
        );
        for changed in [
            ctx("co-other", "as-7", 4, 2),
            ctx("co-acme", "as-9", 4, 2),
            ctx("co-acme", "as-7", 5, 2),
            ctx("co-acme", "as-7", 4, 3),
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
            context.clone().with_module("legal"),
            context.clone().with_destination("legal"),
        ] {
            assert_ne!(
                first,
                port_key(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    Some(&changed),
                    Some("u-1"),
                )
            );
        }
        let source = include_str!("legal.rs");
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("&stand.headers,"));
        assert_eq!(mount.matches("HttpLegalPort::new").count(), 1);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(mount.contains("current.0 != key || current.1.is_none()"));
        let memo_at = mount.find("let mut port_memo = use_signal").expect("memo");
        let signin_at = mount.find("Sign in required").expect("sign in view");
        assert!(memo_at < signin_at);
    }

    #[derive(Clone)]
    struct Rec {
        log: std::sync::Arc<std::sync::Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        status: u16,
        body: String,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                status,
                body: body.to_owned(),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl erpx_client::Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            Ok(erpx_client::TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(value) => return value,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn gated_port(rec: Rec) -> HttpLegalPort<Rec> {
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        HttpLegalPort::new(
            "https://acme.example.test",
            "acme",
            vec![(
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            )],
            rec,
        )
        .with_context(open)
    }

    #[test]
    fn gate_open_context_stamps_legal_port_requests() {
        let rec = Rec::new(200, r#"{"data":{"records":[],"total":0,"page":1,"counts":[],"enabled":true,"can_edit":false,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#);
        let port = gated_port(rec.clone());
        let page = run(port.list_requests(1)).expect("page");
        assert!(page.items.is_empty());
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/holdings/acme/legal/records?kind=request&page=1"
        );
        let sent = &calls[0].2;
        assert_eq!(header(sent, "x-erpx-context-company"), Some("co-acme"));
        assert_eq!(
            sent.iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .count(),
            1
        );
        assert_eq!(header(sent, "x-erpx-context-assignment"), Some("as-7"));
        assert_eq!(header(sent, "x-erpx-context-revision"), Some("4"));
        assert_eq!(
            header(sent, "x-erpx-context-assignment-version"),
            Some("2")
        );
        assert_eq!(header(sent, "x-erpx-workspace-branch"), None);
        assert_eq!(header(sent, "x-erpx-workspace-department"), None);
        assert_eq!(header(sent, "accept"), Some("application/json"));
    }

    #[test]
    fn legal_port_maps_409_to_conflict() {
        let rec = Rec::new(
            409,
            r#"{"error":{"code":"STALE_VERSION","message":"Reload the record before trying again."}}"#,
        );
        let port = gated_port(rec.clone());
        let err = run(port.list_requests(1)).expect_err("stale read must fail");
        assert_eq!(
            err,
            LegalError::Conflict("Reload the record before trying again.".to_owned())
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            header(&calls[0].2, "x-erpx-context-company"),
            Some("co-acme")
        );
    }

    #[test]
    fn compliance_links_open_authorized_records_sections_and_record_aliases() {
        for raw in [
            "/legal/acme/compliance/k1",
            "/legal/acme?record=k1&kind=compliance",
            "/holdings/acme/services/legal/compliance/k1?tab=docs",
            "/holdings/acme/@record/services/legal/compliance/k1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Compliance("k1".to_owned())),
                "{raw}"
            );
        }
        for (raw, section) in [
            ("/legal/acme/compliance/k1/overview", "overview"),
            ("/legal/acme/compliance/k1?section=holds", "holds"),
            (
                "/legal/acme?record=k1&kind=compliance&section=holds",
                "holds",
            ),
            (
                "/holdings/acme/@record/services/legal/compliance/k1/holds",
                "holds",
            ),
            (
                "/holdings/acme/services/legal/compliance/k1/documents",
                "documents",
            ),
            (
                "/holdings/acme/@record/services/legal/compliance/k1?section=retention",
                "retention",
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Section("compliance", "k1".to_owned(), section)),
                "{raw}"
            );
        }
        for raw in [
            "/legal/acme/compliance/k1/bogus",
            "/legal/acme/compliance/k1/Overview",
            "/legal/acme/compliance/k1?section=bogus",
            "/legal/acme/compliance/k1?section=overview&recordSection=overview",
            "/legal/acme/compliance/k1/overview?section=documents",
            "/legal/acme/compliance/has space",
            "/legal/other/compliance/k1",
            "/holdings/acme/@record/services/legal/compliance/k1/bogus",
            "/holdings/acme/@record/services/legal/compliance/k1/overview?section=documents",
            "/holdings/other/@record/services/legal/compliance/k1/holds",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let plain = entry_for("acme", Some("/holdings/acme/@record/services/legal/compliance/k1".to_owned()));
        assert_eq!(
            follow(&Entry::Nav, &plain),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("compliance"),
                record: Some("k1".to_owned()),
                citation: None,
                section: None,
            })
        );
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/@record/services/legal/compliance/k1/holds".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("compliance"),
                record: Some("k1".to_owned()),
                citation: None,
                section: Some("holds"),
            })
        );
        assert_eq!(
            follow(&sectioned, &plain).map(|nav| nav.section),
            Some(None)
        );
        let source = include_str!("legal.rs");
        assert!(source.contains("ComplianceRecord(port.0, slug, id)"));
        assert!(source.contains("ComplianceSectionRecord(port.0, slug, id, section)"));
        assert!(source.contains("\"compliance\" => Entry::Link(Link::Compliance(id))"));
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLegalPort::new").expect("port");
        let record = mount
            .find("ComplianceView { port: view.clone(), slug: slug.clone(), id: id.clone() }")
            .expect("compliance view behind the gate");
        let section = mount
            .find("ComplianceSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: sec.to_owned() }")
            .expect("compliance section view behind the gate");
        assert!(gate_at < port && port < record && port < section);
        assert!(mount.contains("Entry::Link(Link::Compliance(_)) => \"compliance\""));
        assert!(mount.contains("legal-record-{tenant}-compliance-{id}"));
        assert!(mount.contains("\"compliance\" => rsx! {"));
    }

    #[test]
    fn license_links_open_authorized_records_sections_and_record_aliases() {
        for raw in [
            "/legal/acme/license/l1",
            "/legal/acme?record=l1&kind=license",
            "/holdings/acme/services/legal/license/l1?tab=docs",
            "/holdings/acme/@record/services/legal/license/l1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::License("l1".to_owned())),
                "{raw}"
            );
        }
        for (raw, section) in [
            ("/legal/acme/license/l1/overview", "overview"),
            ("/legal/acme/license/l1?section=holds", "holds"),
            (
                "/legal/acme?record=l1&kind=license&section=holds",
                "holds",
            ),
            (
                "/holdings/acme/@record/services/legal/license/l1/holds",
                "holds",
            ),
            (
                "/holdings/acme/services/legal/license/l1/documents",
                "documents",
            ),
            (
                "/holdings/acme/@record/services/legal/license/l1?section=retention",
                "retention",
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Section("license", "l1".to_owned(), section)),
                "{raw}"
            );
        }
        for raw in [
            "/legal/acme/license/l1/bogus",
            "/legal/acme/license/l1/Overview",
            "/legal/acme/license/l1?section=bogus",
            "/legal/acme/license/l1?section=overview&recordSection=overview",
            "/legal/acme/license/l1/overview?section=documents",
            "/legal/acme/license/has space",
            "/legal/other/license/l1",
            "/holdings/other/services/legal/license/l1",
            "/holdings/acme/@record/services/legal/license/l1/bogus",
            "/holdings/acme/@record/services/legal/license/l1/overview?section=documents",
            "/holdings/other/@record/services/legal/license/l1/holds",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/legal/acme/compliance/k1".to_owned())),
            Entry::Link(Link::Compliance("k1".to_owned()))
        );
        let plain = entry_for("acme", Some("/holdings/acme/@record/services/legal/license/l1".to_owned()));
        assert_eq!(
            follow(&Entry::Nav, &plain),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("license"),
                record: Some("l1".to_owned()),
                citation: None,
                section: None,
            })
        );
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/@record/services/legal/license/l1/holds".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("license"),
                record: Some("l1".to_owned()),
                citation: None,
                section: Some("holds"),
            })
        );
        assert_eq!(
            follow(&sectioned, &plain).map(|nav| nav.section),
            Some(None)
        );
        let source = include_str!("legal.rs");
        assert!(source.contains("KindRecord(port.0, slug, \"license\", id)"));
        assert!(source.contains("KindSectionRecord(port.0, slug, \"license\", id, section)"));
        assert!(source.contains("\"license\" => Entry::Link(Link::License(id))"));
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLegalPort::new").expect("port");
        let record = mount
            .find("LicenseView { port: view.clone(), slug: slug.clone(), id: id.clone() }")
            .expect("license view behind the gate");
        let section = mount
            .find("LicenseSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: sec.to_owned() }")
            .expect("license section view behind the gate");
        assert!(gate_at < port && port < record && port < section);
        assert!(mount.contains("Entry::Link(Link::License(_)) => \"license\""));
        assert!(mount.contains("legal-record-{tenant}-license-{id}"));
        assert!(mount.contains("\"license\" => rsx! {"));
    }

    #[test]
    fn license_id_page_opens_canonical_record_and_fails_closed_on_stale_scope() {
        let plain = entry_for(
            "acme",
            Some("/holdings/acme/services/legal/license/l1".to_owned()),
        );
        assert_eq!(plain, Entry::Link(Link::License("l1".to_owned())));
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/license/l1?kind=matter".to_owned())
            ),
            Entry::Link(Link::License("l1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/license/l1?section=overview".to_owned())
            ),
            Entry::Link(Link::Section("license", "l1".to_owned(), "overview"))
        );
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/services/legal/license/l1/overview".to_owned()),
        );
        assert_eq!(
            sectioned,
            Entry::Link(Link::Section("license", "l1".to_owned(), "overview"))
        );
        assert_eq!(
            follow(&Entry::Nav, &plain),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("license"),
                record: Some("l1".to_owned()),
                citation: None,
                section: None,
            })
        );
        assert_eq!(
            follow(&sectioned, &plain).map(|nav| nav.section),
            Some(None)
        );
        for raw in [
            "/holdings/acme/services/legal/license/l1/",
            "/holdings/ACME/services/legal/license/l1",
            "/holdings/acme/services/legal/license/l1?section=overview&recordSection=overview",
            "/holdings/acme/services/legal/license/l1?section=%zz",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn license_record_section_page_opens_typed_section_across_scopes_and_fails_closed() {
        for section in erpx_legal_product_ui::RECORD_SECTIONS {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/services/legal/license/l1/{section}"
                    ))
                ),
                Entry::Link(Link::Section("license", "l1".to_owned(), section)),
                "{section}"
            );
        }
        for raw in [
            "/holdings/acme/@record/services/legal/license/l1/holds",
            "/holdings/acme/branches/main/services/legal/license/l1/holds",
            "/holdings/acme/departments/ops/services/legal/license/l1/holds",
            "/holdings/acme/branches/main/departments/ops/services/legal/license/l1/holds",
            "/holdings/acme/branches/main/@record/services/legal/license/l1/holds",
            "/holdings/acme/branches/main/departments/ops/@record/services/legal/license/l1/holds",
            "/holdings/acme/services/legal/license/l1/holds?recordSection=holds",
            "/holdings/acme/services/legal/license/l1/holds?section=holds",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Section("license", "l1".to_owned(), "holds")),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/license/l%2D1/%6Fverview".to_owned())
            ),
            Entry::Link(Link::Section("license", "l-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/legal/l%69cense/l1/overview".to_owned())
            ),
            Entry::Link(Link::Section("license", "l1".to_owned(), "overview"))
        );
        for raw in [
            "/holdings/acme/services/legal/license/l1/bogus",
            "/holdings/acme/services/legal/license/l1/Overview",
            "/holdings/acme/services/legal/license/l1/",
            "/holdings/acme/services/legal/license/l1/holds/extra",
            "/holdings/acme/services/legal/license/l1/holds?section=documents",
            "/holdings/acme/services/legal/license/l1/holds?recordSection=documents",
            "/holdings/acme/services/legal/license/l1/holds?section=holds&recordSection=holds",
            "/holdings/other/services/legal/license/l1/holds",
            "/holdings/other/branches/main/services/legal/license/l1/holds",
            "/holdings/ACME/services/legal/license/l1/holds",
            "/holdings/acme/branches//services/legal/license/l1/holds",
            "/holdings/acme/branches/main%2Fevil/services/legal/license/l1/holds",
            "/holdings/acme/branches/../services/legal/license/l1/holds",
            "/holdings/acme/departments/ops/branches/main/services/legal/license/l1/holds",
            "/holdings/acme/bogus/services/legal/license/l1/holds",
            "/holdings/acme/services/legal/license/l%2F1/holds",
            "/holdings/acme/services/legal/license/has%20space/holds",
            "/holdings/acme/services/legal/license/l%zz/holds",
            "/holdings/acme/services/legal/license/l1/ho%zzlds",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/services/legal/license/l1/holds".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("license"),
                record: Some("l1".to_owned()),
                citation: None,
                section: Some("holds"),
            })
        );
        let source = include_str!("legal.rs");
        assert!(source.contains("KindSectionRecord(port.0, slug, \"license\", id, section)"));
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("\"license\" => rsx! {"));
        assert!(mount.contains(
            "LicenseSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: sec.to_owned() }"
        ));
        assert_eq!(
            mount.matches("entry_for(&stand.slug, raw_route(&stand.slug))").count(),
            1
        );
    }

    #[test]
    fn template_section_links_open_authorized_record_across_scopes_and_fail_closed() {
        for raw in [
            "/legal/acme/template/t1",
            "/legal/acme?record=t1&kind=template",
            "/holdings/acme/services/legal/template/t1?tab=docs",
            "/holdings/acme/@record/services/legal/template/t1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Template("t1".to_owned())),
                "{raw}"
            );
        }
        for section in [
            "overview",
            "tasks",
            "documents",
            "workflow",
            "access",
            "holds",
            "retention",
            "ai",
            "activity",
        ] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/services/legal/template/t1/{section}"
                    ))
                ),
                Entry::Link(Link::Section("template", "t1".to_owned(), section)),
                "{section}"
            );
        }
        for (raw, section) in [
            ("/legal/acme/template/t1/overview", "overview"),
            ("/legal/acme/template/t1?section=holds", "holds"),
            (
                "/legal/acme?record=t1&kind=template&section=holds",
                "holds",
            ),
            (
                "/holdings/acme/@record/services/legal/template/t1/holds",
                "holds",
            ),
            (
                "/holdings/acme/services/legal/template/t1/documents",
                "documents",
            ),
            (
                "/holdings/acme/branches/main/services/legal/template/t1/documents",
                "documents",
            ),
            (
                "/holdings/acme/departments/ops/services/legal/template/t1/overview",
                "overview",
            ),
            (
                "/holdings/acme/branches/main/departments/ops/services/legal/template/t1/overview",
                "overview",
            ),
            (
                "/holdings/acme/branches/main/@record/services/legal/template/t1/overview",
                "overview",
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/services/legal/template/t1/retention",
                "retention",
            ),
            (
                "/holdings/acme/@record/services/legal/template/t1?section=retention",
                "retention",
            ),
            (
                "/holdings/acme/services/legal/template/t%2D1/%6Fverview",
                "overview",
            ),
        ] {
            let id = if raw.contains("t%2D1") { "t-1" } else { "t1" };
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Section("template", id.to_owned(), section)),
                "{raw}"
            );
        }
        for raw in [
            "/legal/acme/template/t1/bogus",
            "/legal/acme/template/t1/Overview",
            "/legal/acme/template/t1?section=bogus",
            "/legal/acme/template/t1?section=overview&recordSection=overview",
            "/legal/acme/template/t1/overview?section=documents",
            "/legal/acme/template/has space",
            "/legal/acme/template/.",
            "/legal/acme/template/..",
            "/legal/acme/template/\\",
            "/legal/acme/template/t\\1",
            "/legal/acme/template/./overview",
            "/legal/acme/template/../overview",
            "/legal/acme/template/\\/overview",
            "/legal/acme/template/t\\1/overview",
            "/legal/acme/citation/..",
            "/legal/acme?record=.&kind=template",
            "/legal/acme?record=..&kind=template",
            "/legal/acme?record=%2E%2E&kind=template",
            "/legal/acme?record=t%2F1&kind=template",
            "/legal/acme?record=t%5C1&kind=template",
            "/legal/acme?record=t\\1&kind=template",
            "/legal/other/template/t1/overview",
            "/holdings/acme/services/legal/template/t1/bogus",
            "/holdings/acme/services/legal/template/t1/Overview",
            "/holdings/acme/services/legal/template/t1/",
            "/holdings/acme/services/legal/template/t1/overview/extra",
            "/holdings/acme/services/legal/template/t1/overview?section=documents",
            "/holdings/acme/services/legal/template/t1?section=overview&recordSection=overview",
            "/holdings/acme/services/legal/template/t1?section=%zz",
            "/holdings/ACME/services/legal/template/t1/overview",
            "/holdings/other/services/legal/template/t1/overview",
            "/holdings/other/branches/main/services/legal/template/t1/overview",
            "/holdings/acme/branches//services/legal/template/t1/overview",
            "/holdings/acme/branches/main%2Fevil/services/legal/template/t1/overview",
            "/holdings/acme/branches/../services/legal/template/t1/overview",
            "/holdings/acme/departments/ops/branches/main/services/legal/template/t1/overview",
            "/holdings/acme/branches/main/branches/east/services/legal/template/t1/overview",
            "/holdings/acme/bogus/services/legal/template/t1/overview",
            "/holdings/acme/services/legal/template/t%2F1/overview",
            "/holdings/acme/services/legal/template/t%5C1/overview",
            "/holdings/acme/services/legal/template/./overview",
            "/holdings/acme/services/legal/template/../overview",
            "/holdings/acme/services/legal/template/has%20space/overview",
            "/holdings/acme/services/legal/template/t%zz/overview",
            "/holdings/acme/services/legal/template/t1/over%zzview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let plain = entry_for(
            "acme",
            Some("/holdings/acme/@record/services/legal/template/t1".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &plain),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("template"),
                record: Some("t1".to_owned()),
                citation: None,
                section: None,
            })
        );
        let sectioned = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/services/legal/template/t1/holds".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &sectioned),
            Some(FollowNav {
                screen: Screen::Record,
                kind: Some("template"),
                record: Some("t1".to_owned()),
                citation: None,
                section: Some("holds"),
            })
        );
        assert_eq!(
            follow(&sectioned, &plain).map(|nav| nav.section),
            Some(None)
        );
        let source = include_str!("legal.rs");
        assert!(source.contains("KindRecord(port.0, slug, \"template\", id)"));
        assert!(source.contains("KindSectionRecord(port.0, slug, \"template\", id, section)"));
        assert!(source.contains("\"template\" => Entry::Link(Link::Template(id))"));
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLegalPort::new").expect("port");
        let record = mount
            .find("TemplateView { port: view.clone(), slug: slug.clone(), id: id.clone() }")
            .expect("template view behind the gate");
        let section = mount
            .find("TemplateSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: sec.to_owned() }")
            .expect("template section view behind the gate");
        assert!(gate_at < port && port < record && port < section);
        assert!(mount.contains("Entry::Link(Link::Template(_)) => \"template\""));
        assert!(mount.contains("legal-record-{tenant}-template-{id}"));
        assert!(mount.contains("\"template\" => rsx! {"));
    }
}
