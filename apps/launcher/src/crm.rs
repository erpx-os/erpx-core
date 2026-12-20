use std::sync::Arc;

use dioxus::prelude::*;
use erpx_crm_product_ui::{
    ActivityChangePanel, ActivityList, ActivityRecord, CrmHome, CrmPort, HttpCrmPort,
    IdentitiesPanel, LeadCapture, LeadList, LeadRecord, OpportunityPanel, ReportsPanel,
    valid_close_reference,
};

#[derive(Clone)]
struct Port(Arc<dyn CrmPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Leads,
    Capture,
    Lead,
    Opportunity,
    Activities,
    Activity,
    ActivityChange,
    Identities,
    Reports,
}

impl Screen {
    fn all() -> [Screen; 10] {
        [
            Screen::Home,
            Screen::Leads,
            Screen::Capture,
            Screen::Lead,
            Screen::Opportunity,
            Screen::Activities,
            Screen::Activity,
            Screen::ActivityChange,
            Screen::Identities,
            Screen::Reports,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "crm-home",
            Screen::Leads => "crm-leads",
            Screen::Capture => "crm-capture",
            Screen::Lead => "crm-lead",
            Screen::Opportunity => "crm-opportunity",
            Screen::Activities => "crm-activities",
            Screen::Activity => "crm-activity",
            Screen::ActivityChange => "crm-activity-change",
            Screen::Identities => "crm-identities",
            Screen::Reports => "crm-reports",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Leads => "Leads",
            Screen::Capture => "Capture lead",
            Screen::Lead => "Lead record",
            Screen::Opportunity => "Opportunity",
            Screen::Activities => "Activities",
            Screen::Activity => "Activity record",
            Screen::ActivityChange => "Activity change",
            Screen::Identities => "Identities",
            Screen::Reports => "Reports",
        }
    }

    fn lead_lookup(self) -> bool {
        matches!(self, Screen::Lead | Screen::Opportunity | Screen::Activities)
    }

    fn activity_lookup(self) -> bool {
        matches!(self, Screen::Activity | Screen::ActivityChange)
    }
}

fn id_ok(text: &str) -> bool {
    valid_close_reference(text) && !text.trim().chars().any(char::is_whitespace)
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Lead(String),
    Activity(String),
    Identities,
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
    if !path.starts_with("/crm/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "crm" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[1] == "crm" && parts[2] == slug && parts[3] == "identities" {
        return Entry::Link(Link::Identities);
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "crm" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "lead" => Entry::Link(Link::Lead(id.to_owned())),
        "activity" => Entry::Link(Link::Activity(id.to_owned())),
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
        if let Some(route) = crate::select::setting("ERPX_CRM_ROUTE") {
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
    fallback: Option<erpx_client::Context>,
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
    (inbox.context().cloned().or(fallback), user_id)
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_CRM_LEAD_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/crm/{slug}/lead/{id}"));
    }
    crate::select::setting("ERPX_CRM_ACTIVITY_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/crm/{slug}/activity/{id}"))
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    CrmHome(port.0, slug)
}

#[component]
fn LeadsView(port: Port, slug: String) -> Element {
    LeadList(port.0, slug)
}

#[component]
fn CaptureView(port: Port, slug: String, on_created: Callback<String>) -> Element {
    LeadCapture(port.0, slug, on_created)
}

#[component]
fn LeadView(port: Port, slug: String, id: String) -> Element {
    LeadRecord(port.0, slug, id)
}

#[component]
fn OpportunityView(port: Port, slug: String, lead_id: String) -> Element {
    OpportunityPanel(port.0, slug, lead_id)
}

#[component]
fn ActivitiesView(port: Port, slug: String, lead_id: String) -> Element {
    ActivityList(port.0, slug, lead_id)
}

#[component]
fn ActivityView(port: Port, slug: String, id: String) -> Element {
    ActivityRecord(port.0, slug, id)
}

#[component]
fn ActivityChangeView(port: Port, slug: String, activity_id: String) -> Element {
    ActivityChangePanel(port.0, slug, activity_id)
}

#[component]
fn IdentitiesView(port: Port, slug: String) -> Element {
    IdentitiesPanel(port.0, slug)
}

#[component]
fn ReportsView(port: Port, slug: String) -> Element {
    ReportsPanel(port.0, slug)
}

#[component]
pub fn CrmStandalone() -> Element {
    let stand = crate::select::stand("CRM");
    let fallback = crate::select::context("CRM");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
        return rsx! {
            div { class: "crm-root",
                section { class: "crm-card", aria_label: "CRM sign in required",
                    h2 { class: "crm-h2", "Sign in required" }
                    p { class: "crm-muted", "Sign in and choose a company workspace to open CRM." }
                }
            }
        };
    };
    let mut http = HttpCrmPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn CrmPort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Lead(_)) => Screen::Lead,
        Entry::Link(Link::Activity(_)) => Screen::Activity,
        Entry::Link(Link::Identities) => Screen::Identities,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_lead = match &entry {
        Entry::Link(Link::Lead(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_activity = match &entry {
        Entry::Link(Link::Activity(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut lead_text = use_signal(|| linked_lead.clone().unwrap_or_default());
    let mut lead_id = use_signal(|| linked_lead.clone());
    let mut activity_text = use_signal(|| linked_activity.clone().unwrap_or_default());
    let mut activity_id = use_signal(|| linked_activity.clone());
    let active = *screen.read();
    let lead_value = lead_text.read().clone();
    let open_lead = lead_id.read().clone();
    let activity_value = activity_text.read().clone();
    let open_activity = activity_id.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "crm-root",
                section { class: "crm-card", aria_label: "CRM record link unavailable",
                    h2 { class: "crm-h2", "Record link unavailable" }
                    p { class: "crm-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let created = Callback::new(move |id: String| {
        lead_text.set(id.clone());
        lead_id.set(Some(id));
        screen.set(Screen::Lead);
    });
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Leads => rsx! {
            div { key: "{active.key()}",
                LeadsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Capture => rsx! {
            div { key: "{active.key()}",
                CaptureView { port: view.clone(), slug: slug.clone(), on_created: created }
            }
        },
        Screen::Lead => {
            if let Some(id) = &open_lead {
                rsx! {
                    div { key: "crm-lead-{id}",
                        LeadView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Opportunity => {
            if let Some(id) = &open_lead {
                rsx! {
                    div { key: "crm-opportunity-{id}",
                        OpportunityView { port: view.clone(), slug: slug.clone(), lead_id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Activities => {
            if let Some(id) = &open_lead {
                rsx! {
                    div { key: "crm-activities-{id}",
                        ActivitiesView { port: view.clone(), slug: slug.clone(), lead_id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Activity => {
            if let Some(id) = &open_activity {
                rsx! {
                    div { key: "crm-activity-{id}",
                        ActivityView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::ActivityChange => {
            if let Some(id) = &open_activity {
                rsx! {
                    div { key: "crm-activity-change-{id}",
                        ActivityChangeView { port: view.clone(), slug: slug.clone(), activity_id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Identities => rsx! {
            div { key: "{active.key()}",
                IdentitiesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reports => rsx! {
            div { key: "{active.key()}",
                ReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        nav { class: "crm-actions", aria_label: "CRM screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        if active.lead_lookup() {
            div { class: "crm-root",
                section { class: "crm-card", aria_label: "Lead lookup",
                    h2 { class: "crm-h2", "{active.label()}" }
                    label { class: "crm-form-label", r#for: "crm-lookup-lead",
                        "Lead ID"
                        input {
                            id: "crm-lookup-lead",
                            class: "crm-input",
                            type: "text",
                            value: "{lead_value}",
                            placeholder: "Lead ID",
                            aria_label: "Lead ID",
                            oninput: move |evt| lead_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    if let Some(query) = clean_id(&lead_text.read()) {
                                        lead_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "crm-btn",
                        type: "button",
                        disabled: !id_ok(&lead_value),
                        onclick: move |_| {
                            if let Some(query) = clean_id(&lead_text.read()) {
                                lead_id.set(Some(query));
                            }
                        },
                        "Open lead"
                    }
                }
            }
        }
        if active.activity_lookup() {
            div { class: "crm-root",
                section { class: "crm-card", aria_label: "Activity lookup",
                    h2 { class: "crm-h2", "{active.label()}" }
                    label { class: "crm-form-label", r#for: "crm-lookup-activity",
                        "Activity ID"
                        input {
                            id: "crm-lookup-activity",
                            class: "crm-input",
                            type: "text",
                            value: "{activity_value}",
                            placeholder: "Activity ID",
                            aria_label: "Activity ID",
                            oninput: move |evt| activity_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    if let Some(query) = clean_id(&activity_text.read()) {
                                        activity_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "crm-btn",
                        type: "button",
                        disabled: !id_ok(&activity_value),
                        onclick: move |_| {
                            if let Some(query) = clean_id(&activity_text.read()) {
                                activity_id.set(Some(query));
                            }
                        },
                        "Open activity"
                    }
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Gate, Link, Screen, clean_id, entry_for, gate, id_ok};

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
        assert!(id_ok("lead-1"));
        assert!(id_ok("  lead-1  "));
        assert!(id_ok("activity:2026.01_1"));
        assert!(id_ok(&"x".repeat(200)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("lead\n1"));
        assert!(!id_ok("lead 1"));
        assert!(!id_ok(&"x".repeat(201)));
        assert_eq!(clean_id("  lead-1  ").as_deref(), Some("lead-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("lead 1"), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/crm/acme/lead/lead-1".to_owned())),
            Entry::Link(Link::Lead("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/activity/activity-1".to_owned())),
            Entry::Link(Link::Activity("activity-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/lead/lead-1?tab=opportunity".to_owned())),
            Entry::Link(Link::Lead("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/identities".to_owned())),
            Entry::Link(Link::Identities)
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/identities?view=prospects".to_owned())),
            Entry::Link(Link::Identities)
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/crm/acme".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/crm/other/lead/lead-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/lead/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/lead".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm/other/identities".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/identities/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm//acme/lead/lead-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/lead/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/crm/acme/activity/{}", "x".repeat(201)))
            ),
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
    fn standalone_mount_bootstraps_and_gates_before_any_crm_fetch() {
        let source = include_str!("crm.rs");
        let start = source.find("pub fn CrmStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpCrmPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
        assert!(mount.contains("Entry::Link(Link::Lead(_)) => Screen::Lead"));
        assert!(mount.contains("Entry::Link(Link::Identities) => Screen::Identities"));
    }
}
