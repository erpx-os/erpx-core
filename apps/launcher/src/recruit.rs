use std::sync::Arc;

use dioxus::prelude::*;
use erpx_recruit_product_ui::{
    ApplicationList, ApplicationRecord, ApplicationRecordPaneSection, ApplicationRecordSection,
    CandidatePipeline, CandidatePrivacyRecord, CandidatePrivacyRecordSection, CandidateRecord,
    CandidateRecordPaneSection, CandidateRecordSection,
    HireHandoffQueue, HireHandoffRecord, HttpRecruitPort, RecruitHome, RecruitPort,
    RequisitionList, RequisitionRecord, RequisitionRecordPaneSection, RequisitionRecordSection,
};

use crate::select::{Gate, gate};

const CSS: &str = include_str!("../../../products/recruit/ui-dioxus/src/recruit.css");

#[derive(Clone)]
struct Port(Arc<dyn RecruitPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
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
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Unavailable,
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/holdings/") {
        return entry_for_holding(path, slug, &raw);
    }
    if !path.starts_with("/recruit/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "recruit" && parts[2] == slug {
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
            _ => Entry::Unavailable,
        };
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "recruit"
        && parts[2] == slug
        && parts[3] == "requisition"
    {
        let id = parts[4];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return match req_section(parts[5]) {
            Some(section) if req_query_ok(&raw, Some(section)) => {
                Entry::Link(Link::RequisitionSection(id.to_owned(), section))
            }
            _ => Entry::Unavailable,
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
            _ => Entry::Unavailable,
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
            _ => Entry::Unavailable,
        };
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "recruit" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id
        || !id_ok(id)
        || ((parts[3] == "application" || parts[3] == "privacy") && id.contains(".."))
    {
        return Entry::Unavailable;
    }
    match parts[3] {
        "requisition" if req_query_ok(&raw, None) => Entry::Link(Link::Requisition(id.to_owned())),
        "application" if talent_query_ok(&raw, None) => Entry::Link(Link::Application(id.to_owned())),
        "candidate" => Entry::Link(Link::Candidate(id.to_owned())),
        "privacy" if talent_query_ok(&raw, None) => Entry::Link(Link::Privacy(id.to_owned())),
        "handoff" => Entry::Link(Link::Handoff(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let base = if parts.get(3) == Some(&"@record") && parts.get(4) == Some(&"people-organization") {
        4
    } else if parts.get(3) == Some(&"people-organization") {
        3
    } else {
        return Entry::Nav;
    };
    if parts.get(base + 1) != Some(&"talent") {
        return Entry::Nav;
    }
    if parts.get(base + 2) == Some(&"records") {
        let is_req = parts.get(base + 3) == Some(&"talent_requisition");
        let is_cand = parts.get(base + 3) == Some(&"talent_candidate");
        if !is_req && !is_cand {
            return Entry::Nav;
        }
        if parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts.len() <= base + 4 {
            return Entry::Nav;
        }
        let id = parts[base + 4];
        if id.trim() != id || !id_ok(id) || id.contains("..") {
            return Entry::Unavailable;
        }
        if is_cand {
            let pane = base == 4;
            if parts.len() == base + 5 {
                return match crate::select::record_section_from_raw(raw, &["overview"]) {
                    Ok(Some(_)) => Entry::Link(if pane {
                        Link::CandidatePaneSection(id.to_owned(), "overview")
                    } else {
                        Link::CandidateSection(id.to_owned(), "overview")
                    }),
                    Ok(None) => Entry::Link(Link::Candidate(id.to_owned())),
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
        let pane = base == 4;
        if parts.len() == base + 5 {
            return match crate::select::record_section_from_raw(raw, &["overview"]) {
                Ok(Some(_)) => Entry::Link(if pane {
                    Link::RequisitionPaneSection(id.to_owned(), "overview")
                } else {
                    Link::RequisitionSection(id.to_owned(), "overview")
                }),
                Ok(None) => Entry::Link(Link::Requisition(id.to_owned())),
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
    if parts.get(base + 2) == Some(&"candidates") && parts.len() > base + 3 {
        if base != 3 || parts[2] != slug {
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
        return Entry::Nav;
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
                    Some(section) if base == 4 => {
                        Entry::Link(Link::PaneSection(id.to_owned(), section))
                    }
                    Some(section) => {
                        Entry::Link(Link::ApplicationSection(id.to_owned(), section))
                    }
                    None => Entry::Unavailable,
                }
            }
            Ok(None) => Entry::Nav,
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
    if base == 4 {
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
                Link::Handoff(_) => Screen::Handoff,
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
            | Link::Handoff(id) => {
                id.clone()
            }
        }),
        _ => None,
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
        if let Some(route) = crate::select::setting("ERPX_RECRUIT_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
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
pub fn RecruitStandalone() -> Element {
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
        Err(()) => {
            return rsx! {
                div { class: "rec-root",
                    style { "{CSS}" }
                    section { class: "rec-card", aria_label: "Recruit sign in required",
                        h2 { class: "rec-h2", "Sign in required" }
                        p { class: "rec-muted", "The signed-in workspace and the configured workspace disagree. Sign in again and choose one company workspace to open Recruit." }
                    }
                }
            };
        }
    };
    let Gate::Open(context) = gate(context) else {
        return rsx! {
            div { class: "rec-root",
                style { "{CSS}" }
                section { class: "rec-card", aria_label: "Recruit sign in required",
                    h2 { class: "rec-h2", "Sign in required" }
                    p { class: "rec-muted", "Sign in and choose a company workspace to open Recruit." }
                }
            }
        };
    };
    let key_context = context.clone();
    let port_user = held_user.filter(|_| live_won);
    let key = port_key(&stand.base, &slug, &stand.headers, &context, port_user.as_deref());
    let mut port_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn RecruitPort>>)
    });
    let current = port_memo.read().clone();
    if current.0 != key || current.1.is_none() {
        let mut http = HttpRecruitPort::new(
            stand.base.clone(),
            slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context);
        if let Some(user_id) = port_user.clone() {
            http = http.with_context_user(user_id);
        }
        let built: Arc<dyn RecruitPort> = Arc::new(http);
        port_memo.set((key.clone(), Some(built)));
    }
    let port: Arc<dyn RecruitPort> = port_memo
        .read()
        .clone()
        .1
        .expect("memoized recruit port");
    let entry = entry_for(&slug, raw);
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
        Entry::Link(Link::Handoff(_)) => Screen::Handoff,
        Entry::Nav | Entry::Unavailable => Screen::Home,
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
    let linked_hand = entry_id(&entry, |link| matches!(link, Link::Handoff(_)));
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
    let mut seen_entry = use_signal(|| entry.clone());
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(
                        Link::Requisition(id)
                        | Link::RequisitionSection(id, _)
                        | Link::RequisitionPaneSection(id, _),
                    ) => {
                        req_text.set(id.clone());
                        req_id.set(Some(id));
                    }
                    Some(
                        Link::Application(id)
                        | Link::ApplicationSection(id, _)
                        | Link::PaneSection(id, _),
                    ) => {
                        app_text.set(id.clone());
                        app_id.set(Some(id));
                    }
                    Some(Link::Candidate(id))
                    | Some(Link::CandidateSection(id, _))
                    | Some(Link::CandidatePaneSection(id, _)) => {
                        cand_text.set(id.clone());
                        cand_id.set(Some(id));
                    }
                    Some(Link::Privacy(id)) | Some(Link::PrivacySection(id, _)) => {
                        priv_text.set(id.clone());
                        priv_id.set(Some(id));
                    }
                    Some(Link::Handoff(id)) => {
                        hand_text.set(id.clone());
                        hand_id.set(Some(id));
                    }
                    None => {}
                }
            }
        }
    });
    let active = *screen.read();
    let open_req = req_id.read().clone();
    let open_app = app_id.read().clone();
    let open_cand = cand_id.read().clone();
    let open_priv = priv_id.read().clone();
    let open_hand = hand_id.read().clone();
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
            div {
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Requisitions => rsx! {
            div {
                ReqsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Requisition => rsx! {
            { lookup("Requisition", "Open requisition", req_text, req_id) }
            if let Some(id) = &open_req {
                match req_link {
                    Some((section, false)) => rsx! {
                        div { key: "{requisition_record_key}-{section}",
                            ReqSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                        }
                    },
                    Some((section, true)) => rsx! {
                        div {
                            ReqsView { port: view.clone(), slug: slug.clone() }
                        }
                        div { key: "{requisition_record_key}-pane-{section}",
                            ReqPaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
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
            div {
                PipelineView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Applications => rsx! {
            div {
                AppsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Application => rsx! {
            { lookup("Application", "Open application", app_text, app_id) }
            if let Some(id) = &open_app {
                match app_link {
                    Some((section, false)) => rsx! {
                        div { key: "{application_record_key}-{section}",
                            AppSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                        }
                    },
                    Some((section, true)) => rsx! {
                        div {
                            AppsView { port: view.clone(), slug: slug.clone() }
                        }
                        div { key: "{application_record_key}-pane-{section}",
                            AppPaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                        }
                    },
                    None => rsx! {
                        div { key: "rec-application-{id}",
                            AppView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                }
            }
        },
        Screen::Candidate => rsx! {
            { lookup("Candidate", "Open candidate", cand_text, cand_id) }
            if let Some(id) = &open_cand {
                match cand_link {
                    Some((section, false)) => rsx! {
                        div { key: "{candidate_record_key}-{section}",
                            CandidateSectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
                        }
                    },
                    Some((section, true)) => rsx! {
                        div {
                            PipelineView { port: view.clone(), slug: slug.clone() }
                        }
                        div { key: "{candidate_record_key}-pane-{section}",
                            CandidatePaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: section.to_owned() }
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
            div {
                HandoffsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Handoff => rsx! {
            { lookup("Hire handoff", "Open hire handoff", hand_text, hand_id) }
            if let Some(id) = &open_hand {
                div { key: "{handoff_record_key}",
                    HandoffView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
    };
    rsx! {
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
        Entry, Gate, Link, Screen, app_section, cand_section, clean_id, entry_for, follow, gate,
        holding_slug, id_ok, path_slug, port_key, priv_section, req_section, slug_ok, view_key,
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
        assert!(!id_ok(&"x".repeat(181)));
        assert_eq!(clean_id("  req-1  ").as_deref(), Some("req-1"));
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
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/recruit/other/requisition/req-1".to_owned())),
            Entry::Unavailable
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
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/recruit//acme/requisition/req-1".to_owned())),
            Entry::Unavailable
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
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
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
        assert!(mount.contains("Sign in required"));
        assert!(source.contains("products/recruit/ui-dioxus/src/recruit.css"));
        assert_eq!(mount.matches("style { \"{CSS}\" }").count(), 5);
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
        let entry_at = mount.find("entry_for(&slug, raw)").expect("entry");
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
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
    }

    #[test]
    fn handoff_link_opens_typed_record_and_context_switch_remounts() {
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/handoff/hand-1".to_owned())),
            Entry::Link(Link::Handoff("hand-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/other/handoff/hand-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/recruit/acme/handoff/has space".to_owned())),
            Entry::Unavailable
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
        assert!(production.contains("ERPX_RECRUIT_HANDOFF_ID"));
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("view_key(Screen::Handoff, &slug, &key_context"));
        assert!(mount.contains("key: \"{handoff_record_key}\""));
        assert!(mount.contains("HandoffsView"));
        assert!(mount.contains("HandoffView"));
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
            "/recruit/other/privacy/cand-1",
            "/recruit/acme/privacy/a..b",
            "/recruit/acme/privacy/cand-1/history",
            "/recruit/acme/privacy/cand-1?recordSection=history",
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
            "/recruit/acme/application/app-1/history",
            "/recruit/acme/application/app-1/",
            "/recruit/acme/application/a..b/overview",
            "/recruit/other/application/app-1/overview",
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
                    "/holdings/acme/people-organization/talent/{}/overview",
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
            Entry::Nav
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
        assert!(mount.contains("AppsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("Link::PaneSection(id, section)"));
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
            "/recruit/acme/requisition/req-1/history",
            "/recruit/acme/requisition/req-1/",
            "/recruit/other/requisition/req-1/overview",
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
            "/holdings/other/people-organization/talent/app-1",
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
        let entry_at = mount.find("entry_for(&slug, raw)").expect("entry");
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
        for raw in [
            "/holdings/acme/people-organization/talent/records/talent_candidate/cand-1",
            "/holdings/acme/@record/people-organization/talent/records/talent_candidate/cand-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Candidate("cand-1".to_owned())),
                "{raw}"
            );
        }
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
        let entry_at = mount.find("entry_for(&slug, raw)").expect("entry");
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
            "/recruit/acme/candidate/cand-1/history",
            "/recruit/other/candidate/cand-1/overview",
            "/recruit/acme/candidate/a..b/overview",
            "/recruit/acme/candidate/cand-1/overview?recordSection=history",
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
}
