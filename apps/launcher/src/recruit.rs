use std::sync::Arc;

use dioxus::prelude::*;
use erpx_recruit_product_ui::{
    ApplicationList, ApplicationRecord, CandidatePipeline, CandidatePrivacyRecord,
    CandidateRecord, HttpRecruitPort, RecruitHome, RecruitPort, RequisitionList, RequisitionRecord,
};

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
}

impl Screen {
    fn all() -> [Screen; 8] {
        [
            Screen::Home,
            Screen::Requisitions,
            Screen::Requisition,
            Screen::Pipeline,
            Screen::Applications,
            Screen::Application,
            Screen::Candidate,
            Screen::Privacy,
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
    if parts.next() != Some("") || parts.next() != Some("recruit") {
        return None;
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

fn resolve_context(
    live: Option<erpx_client::Context>,
    fallback: Option<erpx_client::Context>,
) -> Result<Option<erpx_client::Context>, ()> {
    if let (Some(live), Some(fallback)) = (&live, &fallback) {
        let contested = live.company() != fallback.company()
            || live.assignment() != fallback.assignment()
            || live.revision() != fallback.revision()
            || live.assignment_version() != fallback.assignment_version()
            || matches!((live.branch(), fallback.branch()), (Some(a), Some(b)) if a != b)
            || matches!(
                (live.department(), fallback.department()),
                (Some(a), Some(b)) if a != b
            );
        if contested {
            return Err(());
        }
    }
    Ok(live.or(fallback))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Requisition(String),
    Application(String),
    Candidate(String),
    Privacy(String),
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
    if !path.starts_with("/recruit/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "recruit" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "recruit" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "requisition" => Entry::Link(Link::Requisition(id.to_owned())),
        "application" => Entry::Link(Link::Application(id.to_owned())),
        "candidate" => Entry::Link(Link::Candidate(id.to_owned())),
        "privacy" => Entry::Link(Link::Privacy(id.to_owned())),
        _ => Entry::Unavailable,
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum Gate {
    Open(erpx_client::Context),
    SignInRequired,
}

fn gate(context: Option<erpx_client::Context>) -> Gate {
    match context {
        Some(context) => Gate::Open(context),
        None => Gate::SignInRequired,
    }
}

#[cfg(target_arch = "wasm32")]
fn company_selector() -> Option<String> {
    crate::select::stored_company_selector()
}

#[cfg(not(target_arch = "wasm32"))]
fn company_selector() -> Option<String> {
    None
}

fn live_context(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
) -> (Option<erpx_client::Context>, Option<String>) {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    let user_id = inbox
        .work_context()
        .and_then(|work| work.user_id().map(str::to_owned));
    (inbox.context().cloned(), user_id)
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_RECRUIT_REQUISITION_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/recruit/{slug}/requisition/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_RECRUIT_APPLICATION_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/recruit/{slug}/application/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_RECRUIT_CANDIDATE_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/recruit/{slug}/candidate/{id}"));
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
fn CandidateView(port: Port, slug: String, id: String) -> Element {
    CandidateRecord(port.0, slug, id)
}

#[component]
fn PrivacyView(port: Port, slug: String, candidate_id: String) -> Element {
    CandidatePrivacyRecord(port.0, slug, candidate_id)
}

#[component]
pub fn RecruitStandalone() -> Element {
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
    let held = use_signal(|| live_context(&stand.base, &slug, &stand.headers));
    let (held_context, held_user) = held.read().clone();
    let live_won = held_context.is_some();
    let context = match resolve_context(held_context, fallback) {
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
    let mut http = HttpRecruitPort::new(
        stand.base,
        slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user.filter(|_| live_won) {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn RecruitPort> = Arc::new(http);
    let entry = entry_for(&slug, raw);
    let linked_screen = match &entry {
        Entry::Link(Link::Requisition(_)) => Screen::Requisition,
        Entry::Link(Link::Application(_)) => Screen::Application,
        Entry::Link(Link::Candidate(_)) => Screen::Candidate,
        Entry::Link(Link::Privacy(_)) => Screen::Privacy,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_req = match &entry {
        Entry::Link(Link::Requisition(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_app = match &entry {
        Entry::Link(Link::Application(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_cand = match &entry {
        Entry::Link(Link::Candidate(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_priv = match &entry {
        Entry::Link(Link::Privacy(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let req_text = use_signal(|| linked_req.clone().unwrap_or_default());
    let req_id = use_signal(|| linked_req.clone());
    let app_text = use_signal(|| linked_app.clone().unwrap_or_default());
    let app_id = use_signal(|| linked_app.clone());
    let cand_text = use_signal(|| linked_cand.clone().unwrap_or_default());
    let cand_id = use_signal(|| linked_cand.clone());
    let priv_text = use_signal(|| linked_priv.clone().unwrap_or_default());
    let priv_id = use_signal(|| linked_priv.clone());
    let active = *screen.read();
    let open_req = req_id.read().clone();
    let open_app = app_id.read().clone();
    let open_cand = cand_id.read().clone();
    let open_priv = priv_id.read().clone();
    let view = Port(port.clone());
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
                div { key: "rec-requisition-{id}",
                    ReqView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
                div { key: "rec-application-{id}",
                    AppView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Candidate => rsx! {
            { lookup("Candidate", "Open candidate", cand_text, cand_id) }
            if let Some(id) = &open_cand {
                div { key: "rec-candidate-{id}",
                    CandidateView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Privacy => rsx! {
            { lookup("Candidate", "Open candidate privacy", priv_text, priv_id) }
            if let Some(id) = &open_priv {
                div { key: "rec-privacy-{id}",
                    PrivacyView { port: view.clone(), slug: slug.clone(), candidate_id: id.clone() }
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
        Entry, Gate, Link, Screen, clean_id, entry_for, gate, holding_slug, id_ok, path_slug,
        resolve_context, slug_ok,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 8);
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
        assert_eq!(
            entry_for("acme", Some("/nowhere".to_owned())),
            Entry::Nav
        );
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
            entry_for(
                "acme",
                Some("/recruit//acme/requisition/req-1".to_owned())
            ),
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
        assert_eq!(holding_slug("", Some("/recruit/ACME/requisition/req-1")), None);
        assert_eq!(holding_slug("", Some("/recruit/ac.me/requisition/req-1")), None);
        assert_eq!(
            entry_for(
                &holding_slug("", Some("/recruit/acme/requisition/req-1")).expect("derived slug"),
                Some("/recruit/acme/requisition/req-1".to_owned())
            ),
            Entry::Link(Link::Requisition("req-1".to_owned()))
        );
    }

    #[test]
    fn resolve_context_rejects_contested_stamps_and_keeps_agreeing_ones() {
        let live = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("live");
        let agreeing = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("agree");
        let other_company =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("other");
        let stale_revision =
            erpx_client::Context::new("co-acme", "as-7", 3, 2, None, None).expect("stale");
        assert_eq!(resolve_context(None, None), Ok(None));
        assert_eq!(
            resolve_context(Some(live.clone()), None),
            Ok(Some(live.clone()))
        );
        assert_eq!(resolve_context(None, Some(live.clone())), Ok(Some(live.clone())));
        let resolved = resolve_context(
            Some(
                erpx_client::Context::new(
                    "co-acme",
                    "as-7",
                    4,
                    2,
                    Some("main".to_owned()),
                    Some("ops".to_owned()),
                )
                .expect("agree"),
            ),
            Some(agreeing),
        )
        .expect("agreeing stamps resolve");
        let resolved = resolved.expect("resolved context");
        assert_eq!(resolved.branch(), Some("main"));
        assert_eq!(resolved.department(), Some("ops"));
        assert_eq!(resolve_context(Some(other_company), Some(live.clone())), Err(()));
        assert_eq!(resolve_context(Some(live), Some(stale_revision)), Err(()));
    }

    #[test]
    fn resolve_context_rejects_conflicting_populated_branch_and_department() {
        fn context(branch: Option<&str>, department: Option<&str>) -> erpx_client::Context {
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                branch.map(|value| value.to_owned()),
                department.map(|value| value.to_owned()),
            )
            .expect("context")
        }
        let live = context(Some("main"), Some("ops"));
        assert_eq!(
            resolve_context(Some(context(Some("east"), Some("ops"))), Some(live.clone())),
            Err(())
        );
        assert_eq!(
            resolve_context(Some(live.clone()), Some(context(Some("east"), Some("ops")))),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(context(Some("main"), Some("sales"))),
                Some(live.clone())
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(live.clone()),
                Some(context(Some("main"), Some("sales")))
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(context(Some("east"), Some("sales"))),
                Some(live.clone())
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(context(Some("east"), None)),
                Some(context(Some("main"), None))
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(context(None, Some("sales"))),
                Some(context(None, Some("ops")))
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(Some(context(Some("main"), Some("ops"))), Some(live.clone())),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(
                Some(context(Some("main"), None)),
                Some(context(Some("main"), Some("ops")))
            ),
            Ok(Some(context(Some("main"), None)))
        );
        assert_eq!(
            resolve_context(Some(context(None, Some("ops"))), Some(live.clone())),
            Ok(Some(context(None, Some("ops"))))
        );
        assert_eq!(
            resolve_context(Some(live.clone()), Some(context(None, None))),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(Some(context(None, None)), Some(live.clone())),
            Ok(Some(context(None, None)))
        );
        assert_eq!(
            resolve_context(Some(live.clone()), None),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(None, Some(live.clone())),
            Ok(Some(live.clone()))
        );
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_recruit_fetch() {
        let source = include_str!("recruit.rs");
        let start = source.find("pub fn RecruitStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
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
        let resolved = mount.find("resolve_context").expect("resolved context");
        assert!(checked < port && derived < port && resolved < gate_at);
        assert!(mount.contains("Workspace unavailable"));
        assert!(mount.contains("Configuration unavailable"));
    }
}
