use std::sync::Arc;

use dioxus::prelude::*;
use erpx_crm_product_ui::{
    ActivityChangePanel, ActivityList, ActivityRecord, CrmHome, CrmPort, HttpCrmPort,
    IdentitiesPanel, LeadCapture, LeadList, LeadRecord, OpportunityPanel, ReportsPanel,
    valid_close_reference,
};

use crate::select::{Gate, gate, record_section_query_ok};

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
        matches!(
            self,
            Screen::Lead | Screen::Opportunity | Screen::Activities
        )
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

fn lead_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn activity_query_ok(raw: &str) -> bool {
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

fn detail_key(prefix: &str, tenant: &str, id: &str, attempt: u64) -> String {
    format!("{prefix}-{tenant}-{id}-{attempt}")
}

fn next_attempt(attempt: u64) -> u64 {
    attempt.wrapping_add(1)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Lead(String),
    Activities(String),
    Activity(String),
    Identities,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    List(Screen),
    Link(Link),
    Unavailable,
}

fn decode_part(value: &str) -> Result<String, ()> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = |byte: u8| match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                b'A'..=b'F' => Some(byte - b'A' + 10),
                _ => None,
            };
            let high = bytes.get(index + 1).copied().and_then(hex).ok_or(())?;
            let low = bytes.get(index + 2).copied().and_then(hex).ok_or(())?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

fn legacy_reports(raw: &str) -> Result<bool, ()> {
    let head = raw.split('#').next().unwrap_or_default();
    let Some((_, query)) = head.split_once('?') else {
        return Ok(false);
    };
    let mut seen = [false; 2];
    let mut reports = false;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let slot = match decode_part(key)?.as_str() {
            "from" => 0,
            "to" => 1,
            _ => continue,
        };
        if seen[slot] {
            return Err(());
        }
        seen[slot] = true;
        if !decode_part(value)?.is_empty() {
            reports = true;
        }
    }
    Ok(reports)
}

fn slug_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn scope_ok(scope: &[&str]) -> bool {
    let core = match scope.last() {
        Some(&"@record") => &scope[..scope.len() - 1],
        _ => scope,
    };
    match core {
        [] => true,
        ["branches", branch] => slug_ok(branch),
        ["departments", department] => slug_ok(department),
        ["branches", branch, "departments", department] => {
            slug_ok(branch) && slug_ok(department)
        }
        _ => false,
    }
}

fn entry_for_holding(slug: &str, path: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" {
        return Entry::Nav;
    }
    let Some(root) = (3..parts.len()).find(|&index| {
        parts[index] == "customers-sales" && scope_ok(&parts[3..index])
    }) else {
        return if parts[3..].contains(&"customers-sales") {
            Entry::Unavailable
        } else {
            Entry::Nav
        };
    };
    let at_record = root > 3 && parts[root - 1] == "@record";
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() == root + 1 {
        return Entry::Nav;
    }
    let activities = raw.split('#').nth(1).is_some_and(|hash| hash == "crm-activities");
    let lead = |id: &str| {
        if id.contains('%') || id.trim() != id || !id_ok(id) || !lead_query_ok(raw) {
            Entry::Unavailable
        } else if activities {
            Entry::Link(Link::Activities(id.to_owned()))
        } else {
            Entry::Link(Link::Lead(id.to_owned()))
        }
    };
    match (parts[root + 1], parts.get(root + 2).copied()) {
        ("sales", Some("pipeline")) => match (at_record, parts.len()) {
            (false, len) if len == root + 3 => Entry::List(Screen::Leads),
            (_, len) if len == root + 4 => lead(parts[root + 3]),
            (_, len) if len == root + 5 && parts[root + 4] == "overview" => lead(parts[root + 3]),
            _ => Entry::Unavailable,
        },
        ("customers", Some("prospects")) => {
            if !at_record && parts.len() == root + 3 {
                Entry::Link(Link::Identities)
            } else {
                Entry::Unavailable
            }
        }
        _ => Entry::Nav,
    }
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/holdings/") {
        return entry_for_holding(slug, path, &raw);
    }
    if path == "/crm" {
        return match legacy_reports(&raw) {
            Ok(true) => Entry::List(Screen::Reports),
            Ok(false) => Entry::List(Screen::Leads),
            Err(()) => Entry::Unavailable,
        };
    }
    if !path.starts_with("/crm/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "crm" && parts[2] == slug {
        return Entry::Nav;
    }
    let activities = raw.split('#').nth(1).is_some_and(|hash| hash == "crm-activities");
    if parts.len() == 3 && parts[1] == "crm" {
        let id = parts[2];
        if id.contains('%') || id.trim() != id || !id_ok(id) || !lead_query_ok(&raw) {
            return Entry::Unavailable;
        }
        return Entry::Link(if activities {
            Link::Activities(id.to_owned())
        } else {
            Link::Lead(id.to_owned())
        });
    }
    if parts.len() == 4 && parts[1] == "crm" && parts[2] == slug && parts[3] == "identities" {
        return Entry::Link(Link::Identities);
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "crm" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "lead" if lead_query_ok(&raw) => Entry::Link(if activities {
            Link::Activities(id.to_owned())
        } else {
            Link::Lead(id.to_owned())
        }),
        "activity" if activity_query_ok(&raw) => Entry::Link(Link::Activity(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::List(screen) => Some((*screen, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Lead(_) => Screen::Lead,
                Link::Activities(_) => Screen::Activities,
                Link::Activity(_) => Screen::Activity,
                Link::Identities => Screen::Identities,
            },
            Some(link.clone()),
        )),
    }
}

fn linked(entry: &Entry) -> (Screen, Option<String>, Option<String>) {
    match entry {
        Entry::Link(Link::Lead(id)) => (Screen::Lead, Some(id.clone()), None),
        Entry::Link(Link::Activities(id)) => (Screen::Activities, Some(id.clone()), None),
        Entry::Link(Link::Activity(id)) => (Screen::Activity, None, Some(id.clone())),
        Entry::Link(Link::Identities) => (Screen::Identities, None, None),
        Entry::List(screen) => (*screen, None, None),
        Entry::Nav | Entry::Unavailable => (Screen::Home, None, None),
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

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_CRM_LEAD_ID").and_then(|value| clean_id(&value))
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
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("CRM");
    let fallback = crate::select::context("CRM");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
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
        move || (scoped, None::<Arc<dyn CrmPort>>)
    });
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "crm-root",
                section { class: "crm-card", aria_label: "CRM sign in required",
                    h2 { class: "crm-h2", "Sign in required" }
                    p { class: "crm-muted", "Sign in and choose a company workspace to open CRM." }
                }
            }
        };
    };
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut http = HttpCrmPort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone());
        if let Some(user_id) = &scope.user {
            http = http.with_context_user(user_id.clone());
        }
        let built: Arc<dyn CrmPort> = Arc::new(http);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port = memo.read().clone().1.expect("memoized crm port");
    let mut tenant = tenant_key(&context);
    stamp(&mut tenant, scope.user.as_deref().unwrap_or_default());
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let (linked_screen, linked_lead, linked_activity) = linked(&entry);
    let mut screen = use_signal(|| linked_screen);
    let mut lead_text = use_signal(|| linked_lead.clone().unwrap_or_default());
    let mut lead_id = use_signal(|| linked_lead.clone());
    let mut activity_text = use_signal(|| linked_activity.clone().unwrap_or_default());
    let mut activity_id = use_signal(|| linked_activity.clone());
    let mut lead_attempt = use_signal(|| 0u64);
    let mut activity_attempt = use_signal(|| 0u64);
    let mut seen_entry = use_signal(|| entry.clone());
    let mut seen_tenant = use_signal(|| tenant.clone());
    let _seen_route = route_tick;
    let prev_entry = seen_entry.read().clone();
    let stale_tenant = seen_tenant.read().clone() != tenant;
    if stale_tenant {
        seen_tenant.set(tenant.clone());
        seen_entry.set(entry.clone());
        screen.set(linked_screen);
        lead_text.set(linked_lead.clone().unwrap_or_default());
        lead_id.set(linked_lead.clone());
        activity_text.set(linked_activity.clone().unwrap_or_default());
        activity_id.set(linked_activity.clone());
    } else if prev_entry != entry {
        seen_entry.set(entry.clone());
        if let Some((target, link)) = follow(&prev_entry, &entry) {
            screen.set(target);
            match link {
                Some(Link::Lead(id)) | Some(Link::Activities(id)) => {
                    lead_text.set(id.clone());
                    lead_id.set(Some(id));
                    let cur = *lead_attempt.read();
                    lead_attempt.set(next_attempt(cur));
                }
                Some(Link::Activity(id)) => {
                    activity_text.set(id.clone());
                    activity_id.set(Some(id));
                    let cur = *activity_attempt.read();
                    activity_attempt.set(next_attempt(cur));
                }
                Some(Link::Identities) | None => {}
            }
        }
    }
    let active = *screen.read();
    let lead_value = lead_text.read().clone();
    let open_lead = lead_id.read().clone();
    let activity_value = activity_text.read().clone();
    let open_activity = activity_id.read().clone();
    let lead_try = *lead_attempt.read();
    let activity_try = *activity_attempt.read();
    let lead_key = detail_key(
        "crm-lead",
        &tenant,
        open_lead.as_deref().unwrap_or_default(),
        lead_try,
    );
    let opportunity_key = detail_key(
        "crm-opportunity",
        &tenant,
        open_lead.as_deref().unwrap_or_default(),
        lead_try,
    );
    let activities_key = detail_key(
        "crm-activities",
        &tenant,
        open_lead.as_deref().unwrap_or_default(),
        lead_try,
    );
    let activity_key = detail_key(
        "crm-activity",
        &tenant,
        open_activity.as_deref().unwrap_or_default(),
        activity_try,
    );
    let activity_change_key = detail_key(
        "crm-activity-change",
        &tenant,
        open_activity.as_deref().unwrap_or_default(),
        activity_try,
    );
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
        let cur = *lead_attempt.read();
        lead_attempt.set(next_attempt(cur));
        screen.set(Screen::Lead);
    });
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}-{tenant}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Leads => rsx! {
            div { key: "{active.key()}-{tenant}",
                LeadsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Capture => rsx! {
            div { key: "{active.key()}-{tenant}",
                CaptureView { port: view.clone(), slug: slug.clone(), on_created: created }
            }
        },
        Screen::Lead => {
            if let Some(id) = &open_lead {
                rsx! {
                    div { key: "{lead_key}",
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
                    div { key: "{opportunity_key}",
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
                    div { key: "{activities_key}",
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
                    div { key: "{activity_key}",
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
                    div { key: "{activity_change_key}",
                        ActivityChangeView { port: view.clone(), slug: slug.clone(), activity_id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Identities => rsx! {
            div { key: "{active.key()}-{tenant}",
                IdentitiesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reports => rsx! {
            div { key: "{active.key()}-{tenant}",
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
                    onclick: move |_| {
                        if tab == active {
                            match tab {
                                Screen::Lead | Screen::Opportunity | Screen::Activities => {
                                    let cur = *lead_attempt.read();
                                    lead_attempt.set(next_attempt(cur));
                                }
                                Screen::Activity | Screen::ActivityChange => {
                                    let cur = *activity_attempt.read();
                                    activity_attempt.set(next_attempt(cur));
                                }
                                Screen::Home
                                | Screen::Leads
                                | Screen::Capture
                                | Screen::Identities
                                | Screen::Reports => {}
                            }
                        }
                        screen.set(tab);
                    },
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
                                        let cur = *lead_attempt.read();
                                        lead_attempt.set(next_attempt(cur));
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
                                let cur = *lead_attempt.read();
                                lead_attempt.set(next_attempt(cur));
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
                                        let cur = *activity_attempt.read();
                                        activity_attempt.set(next_attempt(cur));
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
                                let cur = *activity_attempt.read();
                                activity_attempt.set(next_attempt(cur));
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

#[component]
fn ActivityView(port: Port, slug: String, id: String) -> Element {
    ActivityRecord(port.0, slug, id)
}

#[cfg(test)]
mod tests {
    use super::{
        Entry, Gate, Link, Screen, clean_id, detail_key, entry_for, follow, gate, id_ok, linked,
        next_attempt, port_scope, tenant_key,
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
            entry_for(
                "acme",
                Some("/crm/acme/lead/lead-1?tab=opportunity".to_owned())
            ),
            Entry::Link(Link::Lead("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/crm/acme/identities".to_owned())),
            Entry::Link(Link::Identities)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/crm/acme/identities?view=prospects".to_owned())
            ),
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
    fn entry_fails_closed_on_percent_encoded_path_ids() {
        for raw in [
            "/crm/acme/lead/lead%2D1",
            "/crm/acme/lead/has%20space",
            "/crm/acme/activity/act%zz",
            "/crm/acme/activity/activity%2D1#crm-activities",
            "/crm/lead%2D1",
            "/crm/lead%201",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let valid = entry_for("acme", Some("/crm/acme/lead/lead-1".to_owned()));
        let encoded = entry_for("acme", Some("/crm/acme/lead/lead%2D1".to_owned()));
        assert_eq!(follow(&valid, &encoded), None);
    }

    #[test]
    fn entry_opens_legacy_product_links_and_activities_fragment() {
        assert_eq!(
            entry_for("acme", Some("/crm/lead-1".to_owned())),
            Entry::Link(Link::Lead("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/crm/lead-1#crm-activities".to_owned())),
            Entry::Link(Link::Activities("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/crm/lead-1?tab=activities#crm-activities".to_owned())),
            Entry::Link(Link::Activities("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/crm/acme/lead/lead-1#crm-activities".to_owned())
            ),
            Entry::Link(Link::Activities("lead-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/crm/acme".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/crm/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm/lead-1/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("/crm/{}", "x".repeat(201)))),
            Entry::Unavailable
        );
    }

    #[test]
    fn entry_opens_holding_pipeline_prospects_and_record_panel_links() {
        let list = "/holdings/acme/customers-sales/sales/pipeline";
        assert_eq!(entry_for("acme", Some(list.to_owned())), Entry::List(Screen::Leads));
        for raw in [
            "/holdings/acme/customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/@record/customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/@record/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Lead("lead-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/sales/pipeline/lead-1#crm-activities".to_owned())
            ),
            Entry::Link(Link::Activities("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/customers/prospects".to_owned())
            ),
            Entry::Link(Link::Identities)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/customers-sales".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/sales/documents/quote/q-1".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/holdings/other/customers-sales/sales/pipeline",
            "/holdings/other/customers-sales/sales/pipeline/lead-1",
            "/holdings/other/customers-sales/customers/prospects",
            "/holdings/acme/@record/customers-sales/sales/pipeline",
            "/holdings/acme/@record/customers-sales/customers/prospects",
            "/holdings/acme/customers-sales/customers/prospects/extra",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/history",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview/extra",
            "/holdings/acme/customers-sales/sales/pipeline/has%20space",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let record = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/sales/pipeline/lead-2".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &record),
            Some((Screen::Lead, Some(Link::Lead("lead-2".to_owned()))))
        );
        assert_eq!(
            follow(&record, &entry_for("acme", Some(list.to_owned()))),
            Some((Screen::Leads, None))
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/customers-sales/sales/pipeline/lead-2".to_owned()),
        );
        assert_eq!(follow(&record, &foreign), None);
    }

    #[test]
    fn entry_opens_scoped_holding_pipeline_and_activity_links() {
        for raw in [
            "/holdings/acme/branches/main/customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/departments/ops/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/branches/main/@record/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/departments/ops/@record/customers-sales/sales/pipeline/lead-1?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Lead("lead-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/branches/main/customers-sales/sales/pipeline/lead-1#crm-activities",
            "/holdings/acme/departments/ops/customers-sales/sales/pipeline/lead-1/overview#crm-activities",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/pipeline/lead-1#crm-activities",
            "/holdings/acme/branches/main/@record/customers-sales/sales/pipeline/lead-1#crm-activities",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Activities("lead-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main/customers-sales/sales/pipeline".to_owned())
            ),
            Entry::List(Screen::Leads)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main/customers-sales/customers/prospects".to_owned())
            ),
            Entry::Link(Link::Identities)
        );
        let scoped = entry_for(
            "acme",
            Some(
                "/holdings/acme/branches/main/customers-sales/sales/pipeline/lead-2#crm-activities"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&Entry::Nav, &scoped),
            Some((
                Screen::Activities,
                Some(Link::Activities("lead-2".to_owned()))
            ))
        );
        for raw in [
            "/holdings/other/branches/main/customers-sales/sales/pipeline/lead-1#crm-activities",
            "/holdings/other/departments/ops/customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/branches//customers-sales/sales/pipeline/lead-1#crm-activities",
            "/holdings/acme/branches/Main/customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/branches/main/departments//customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/bogus/customers-sales/sales/pipeline/lead-1#crm-activities",
            "/holdings/acme/branches/main/@record/customers-sales/sales/pipeline",
            "/holdings/acme/branches/main/@record/customers-sales/customers/prospects",
            "/holdings/acme/branches/main/customers-sales/sales/pipeline/lead-1/history",
            "/holdings/acme/branches/main/customers-sales/sales/pipeline/lead-1?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some(
                "/holdings/other/branches/main/customers-sales/sales/pipeline/lead-2#crm-activities"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&scoped, &foreign), None);
    }

    #[test]
    fn legacy_crm_list_opens_pipeline_or_reports_with_date_filters() {
        assert_eq!(entry_for("acme", Some("/crm".to_owned())), Entry::List(Screen::Leads));
        assert_eq!(
            entry_for("acme", Some("/crm?from=".to_owned())),
            Entry::List(Screen::Leads)
        );
        for raw in ["/crm?from=2026-01-01", "/crm?to=2026-02-01", "/crm?view=x&from=2026-01-01#top"] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Reports),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::List(Screen::Home),
                &entry_for("acme", Some("/crm?from=2026-01-01".to_owned()))
            ),
            Some((Screen::Reports, None))
        );
        for raw in [
            "/crm?from=2026-01-01&to=2026-02-01",
            "/crm?to=&from=2026-01-01",
            "/crm?%66rom=2026-01-01",
            "/crm?from=%32",
            "/holdings/acme/customers-sales/sales/pipeline?from=2026-01-01",
        ] {
            let want = if raw.starts_with("/holdings/") {
                Entry::List(Screen::Leads)
            } else {
                Entry::List(Screen::Reports)
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        for raw in [
            "/crm?from=2026-01-01&from=2026-02-01",
            "/crm?from=2026-01-01&from=2026-01-01",
            "/crm?to=2026-01-01&to=2026-02-01",
            "/crm?from=2026-01-01&%66rom=2026-02-01",
            "/crm?from=%zz",
            "/crm?from=2026-01-01&to=%zz",
            "/crm?%zz=1&from=2026-01-01",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::List(Screen::Leads),
                &entry_for("acme", Some("/crm?from=2026-01-01&from=2026-02-01".to_owned()))
            ),
            None
        );
    }

    #[test]
    fn lead_section_query_rejects_encoded_conflicts_and_repeats() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/crm/acme/lead/lead-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Lead("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/crm/acme/lead/lead-1?recordSection=%6fverview".to_owned())
            ),
            Entry::Link(Link::Lead("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/crm/lead-1?section=overview#crm-activities".to_owned())
            ),
            Entry::Link(Link::Activities("lead-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/crm/acme/activity/activity-1?recordSection=history".to_owned())
            ),
            Entry::Unavailable
        );
        for raw in [
            "/crm/acme/lead/lead-1?recordSection=history",
            "/crm/acme/lead/lead-1?recordSection=overview&recordSection=overview",
            "/crm/acme/lead/lead-1?section=overview&recordSection=overview",
            "/crm/acme/lead/lead-1?section=overview&%73ection=overview",
            "/crm/acme/lead/lead-1?recordSection=%zz",
            "/crm/acme/lead/lead-1?recordSection=",
            "/crm/acme/lead/lead-1?recordSection=over+view",
            "/crm/lead-1?recordSection=history",
            "/crm/lead-1?recordSection=overview&record%53ection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn activity_section_query_rejects_unknown_conflicts_and_repeats() {
        for raw in [
            "/crm/acme/activity/activity-1?recordSection=overview",
            "/crm/acme/activity/activity-1?section=overview",
            "/crm/acme/activity/activity-1?recordSection=%6fverview",
            "/crm/acme/activity/activity-1?recordSection=overview#crm-activities",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Activity("activity-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/crm/acme/activity/activity-1?recordSection=history",
            "/crm/acme/activity/activity-1?section=history",
            "/crm/acme/activity/activity-1?recordSection=bogus",
            "/crm/acme/activity/activity-1?recordSection=overview&recordSection=overview",
            "/crm/acme/activity/activity-1?section=overview&recordSection=overview",
            "/crm/acme/activity/activity-1?section=overview&%73ection=overview",
            "/crm/acme/activity/activity-1?recordSection=%zz",
            "/crm/acme/activity/activity-1?recordSection=",
            "/crm/acme/activity/activity-1?recordSection=over+view",
            "/crm/acme/activity/activity-1?recordSection=overview&record%53ection=overview",
            "/crm/acme/activity/activity-1/history",
            "/crm/other/activity/activity-1?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/crm/acme/activity/activity-2?recordSection=overview".to_owned())
                )
            ),
            Some((
                Screen::Activity,
                Some(Link::Activity("activity-2".to_owned()))
            ))
        );
        assert_eq!(
            follow(
                &entry_for("acme", Some("/crm/acme/activity/activity-1".to_owned())),
                &entry_for(
                    "acme",
                    Some("/crm/acme/activity/activity-1?recordSection=bogus".to_owned())
                )
            ),
            None
        );
        let source = include_str!("crm.rs");
        let start = source.find("pub fn CrmStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(mount.contains("ActivityRecord(port.0, slug, id)"));
        assert!(mount.contains("key: \"{activity_key}\""));
        assert!(source.contains("Entry::Link(Link::Activity(id)) => (Screen::Activity, None, Some(id.clone()))"));
    }

    #[test]
    fn same_window_navigation_follows_new_entry_and_keeps_manual_picks() {
        let first = entry_for("acme", Some("/crm/lead-1".to_owned()));
        let second = entry_for("acme", Some("/crm/acme/activity/activity-2".to_owned()));
        assert_eq!(
            follow(&first, &second),
            Some((Screen::Activity, Some(Link::Activity("activity-2".to_owned()))))
        );
        let next_lead = entry_for("acme", Some("/crm/acme/lead/lead-2".to_owned()));
        assert_eq!(
            follow(&first, &next_lead),
            Some((Screen::Lead, Some(Link::Lead("lead-2".to_owned()))))
        );
        let activities = entry_for("acme", Some("/crm/lead-3#crm-activities".to_owned()));
        assert_eq!(
            follow(&first, &activities),
            Some((Screen::Activities, Some(Link::Activities("lead-3".to_owned()))))
        );
        let root = entry_for("acme", Some("/crm/acme".to_owned()));
        assert_eq!(follow(&second, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/crm/other/lead/lead-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        let malformed = entry_for("acme", Some("/crm/acme/lead/has space".to_owned()));
        assert_eq!(malformed, Entry::Unavailable);
        assert_eq!(follow(&first, &malformed), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Lead, Some(Link::Lead("lead-1".to_owned()))))
        );
    }

    #[test]
    fn second_window_route_opens_in_its_window_and_fails_closed_in_the_first() {
        assert_eq!(
            entry_for("northstar", Some("/crm/northstar/lead/lead-9".to_owned())),
            Entry::Link(Link::Lead("lead-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/crm/northstar/activity/activity-9".to_owned())
            ),
            Entry::Link(Link::Activity("activity-9".to_owned()))
        );
        assert_eq!(
            entry_for("northstar", Some("/crm/northstar/identities".to_owned())),
            Entry::Link(Link::Identities)
        );
        assert_eq!(
            entry_for("acme", Some("/crm/northstar/lead/lead-9".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("northstar", Some("/crm/acme/lead/lead-9".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/crm/northstar/identities".to_owned())),
            Entry::Unavailable
        );
        let acme = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("acme");
        let northstar =
            erpx_client::Context::new("co-northstar", "as-7", 4, 2, None, None).expect("northstar");
        assert_ne!(tenant_key(&acme), tenant_key(&northstar));
        assert_eq!(gate(Some(northstar.clone())), Gate::Open(northstar));
        assert_eq!(gate(None), Gate::SignInRequired);
    }

    #[test]
    fn scope_switch_clears_stale_detail_and_keeps_only_url_linked_record() {
        assert_eq!(linked(&Entry::Nav), (Screen::Home, None, None));
        assert_eq!(linked(&Entry::Unavailable), (Screen::Home, None, None));
        assert_eq!(linked(&Entry::List(Screen::Leads)), (Screen::Leads, None, None));
        assert_eq!(
            linked(&Entry::Link(Link::Lead("lead-1".to_owned()))),
            (Screen::Lead, Some("lead-1".to_owned()), None)
        );
        assert_eq!(
            linked(&Entry::Link(Link::Activities("lead-1".to_owned()))),
            (Screen::Activities, Some("lead-1".to_owned()), None)
        );
        assert_eq!(
            linked(&Entry::Link(Link::Activity("activity-1".to_owned()))),
            (Screen::Activity, None, Some("activity-1".to_owned()))
        );
        let acme = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("acme");
        let other =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("other");
        assert_ne!(
            detail_key("crm-lead", &tenant_key(&acme), "lead-1", 0),
            detail_key("crm-lead", &tenant_key(&other), "lead-1", 0)
        );
        let source = include_str!("crm.rs");
        let start = source.find("pub fn CrmStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        assert!(mount.contains("let mut seen_tenant = use_signal(|| tenant.clone());"));
        assert!(mount.contains("let stale_tenant = seen_tenant.read().clone() != tenant;"));
        assert!(mount.contains("seen_tenant.set(tenant.clone())"));
        assert!(mount.contains("lead_id.set(linked_lead.clone())"));
        assert!(mount.contains("activity_id.set(linked_activity.clone())"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let reset_at = mount.find("if stale_tenant {").expect("scope reset");
        let active_at = mount.find("let active = *screen.read();").expect("active");
        assert!(gate_at < reset_at && reset_at < active_at);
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
    fn denied_or_changed_context_fails_closed_instead_of_opening() {
        let live =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("live");
        let fallback = live.clone();
        assert_eq!(
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), true),
            Err(())
        );
        assert_eq!(
            gate(
                crate::select::resolve_context(
                    Some(live.clone()),
                    Some(fallback.clone()),
                    true,
                )
                .ok()
                .flatten()
            ),
            Gate::SignInRequired
        );
        let changed =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("changed");
        assert_eq!(
            crate::select::resolve_context(Some(changed.clone()), Some(fallback.clone()), false),
            Err(())
        );
        assert_eq!(
            gate(
                crate::select::resolve_context(Some(changed), Some(fallback.clone()), false)
                    .ok()
                    .flatten()
            ),
            Gate::SignInRequired
        );
        assert_eq!(
            gate(
                crate::select::resolve_context(Some(live.clone()), Some(fallback), false)
                    .ok()
                    .flatten()
            ),
            Gate::Open(live)
        );
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_crm_fetch() {
        let source = include_str!("crm.rs");
        let start = source.find("pub fn CrmStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert!(
            !mount.contains("crate::select::live_context"),
            "mount-only live snapshot must not return"
        );
        assert!(!source[..start].contains("fn live_context"));
        assert!(!source[..start].contains("fn company_selector"));
        assert!(mount.contains(
            "let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);"
        ));
        assert!(
            !mount.contains(".or(fallback)"),
            "denied or contested context must not fall back insecurely"
        );
        let fallback_at = mount
            .find("crate::select::context(\"CRM\")")
            .expect("fallback");
        let resolve_at = mount
            .find("crate::select::resolve_context(held_context, fallback, denied)")
            .expect("resolve");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpCrmPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(fallback_at < boot && boot < resolve_at);
        assert!(boot < resolve_at && resolve_at < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(scope.context.clone())"));
        assert!(mount.contains(".with_context_user(user_id.clone())"));
        assert!(mount.contains("Sign in required"));
        assert!(source.contains("Entry::Link(Link::Lead(id)) => (Screen::Lead, Some(id.clone()), None)"));
        assert!(source.contains("Entry::Link(Link::Identities) => (Screen::Identities, None, None)"));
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
        let source = include_str!("crm.rs");
        let start = source.find("pub fn CrmStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(mount.matches("key: \"{active.key()}-{tenant}\"").count(), 5);
        assert!(source.contains("context.branch().unwrap_or_default()"));
        assert!(source.contains("context.department().unwrap_or_default()"));
        assert!(
            !mount.contains("key: \"{active.key()}\","),
            "unscoped screen key must not return"
        );
    }

    #[test]
    fn detail_key_scopes_tenant_and_attempt_so_failed_loads_remount() {
        let first = detail_key("crm-lead", "co-acme:as-7:4:2", "lead-1", 0);
        assert_eq!(first, detail_key("crm-lead", "co-acme:as-7:4:2", "lead-1", 0));
        assert_ne!(first, detail_key("crm-lead", "co-other:as-7:4:2", "lead-1", 0));
        assert_ne!(
            first,
            detail_key(
                "crm-lead",
                "co-acme:as-7:4:2",
                "lead-1",
                next_attempt(0)
            )
        );
        assert_ne!(first, detail_key("crm-lead", "co-acme:as-7:4:2", "lead-2", 0));
        assert_eq!(next_attempt(0), 1);
        assert_eq!(next_attempt(41), 42);
    }

    #[test]
    fn lookup_actions_bump_attempt_and_detail_keys_use_tenant_scope() {
        let source = include_str!("crm.rs");
        let start = source.find("pub fn CrmStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("tenant_key(&context)"));
        assert!(mount.contains("\"crm-lead\""));
        assert!(mount.contains("\"crm-opportunity\""));
        assert!(mount.contains("\"crm-activities\""));
        assert!(mount.contains("\"crm-activity\""));
        assert!(mount.contains("\"crm-activity-change\""));
        assert!(mount.contains("key: \"{lead_key}\""));
        assert!(mount.contains("key: \"{opportunity_key}\""));
        assert!(mount.contains("key: \"{activities_key}\""));
        assert!(mount.contains("key: \"{activity_key}\""));
        assert!(mount.contains("key: \"{activity_change_key}\""));
        assert!(
            !mount.contains("next_attempt(*lead_attempt.read())"),
            "lead attempt guard must drop before set"
        );
        assert!(
            !mount.contains("next_attempt(*activity_attempt.read())"),
            "activity attempt guard must drop before set"
        );
        assert!(mount.contains("let cur = *lead_attempt.read();"));
        assert!(mount.contains("let cur = *activity_attempt.read();"));
        let bumped = next_attempt(0);
        assert_eq!(bumped, 1);
        assert_ne!(
            detail_key("crm-lead", "tenant", "lead-1", 0),
            detail_key("crm-lead", "tenant", "lead-1", bumped)
        );
        assert_ne!(
            detail_key("crm-activity", "tenant", "activity-1", 0),
            detail_key("crm-activity", "tenant", "activity-1", bumped)
        );
        assert_eq!(next_attempt(bumped), 2);
        assert!(mount.contains("activity_attempt"));
        assert!(
            !mount.contains("key: \"crm-lead-{id}\""),
            "unscoped lead key must not return"
        );
        assert!(
            !mount.contains("key: \"crm-activity-{id}\""),
            "unscoped activity key must not return"
        );
    }

    #[test]
    fn shared_route_tick_hook_replaces_local_popstate_watch_before_gate() {
        let source = include_str!("crm.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn CrmStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount.find("entry_for(&stand.slug, raw_route(&stand.slug))").expect("entry");
        assert!(hook_at < gate_at && gate_at < entry_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        assert!(!mount.contains("watched"));
        let first = entry_for("acme", Some("/crm/acme/lead/lead-1".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let foreign = entry_for("acme", Some("/crm/other/lead/lead-1".to_owned()));
        assert_eq!(follow(&first, &foreign), None);
        let moved = entry_for("acme", Some("/crm/acme/lead/lead-2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Lead, Some(Link::Lead("lead-2".to_owned()))))
        );
    }

    #[test]
    fn back_forward_reconciles_entry_during_render_not_in_an_effect() {
        let first = entry_for("acme", Some("/crm/acme/lead/lead-1".to_owned()));
        let moved = entry_for("acme", Some("/crm/acme/lead/lead-2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Lead, Some(Link::Lead("lead-2".to_owned()))))
        );
        assert_ne!(
            detail_key("crm-lead", "tenant", "lead-1", 0),
            detail_key("crm-lead", "tenant", "lead-2", 0)
        );
        let source = include_str!("crm.rs");
        let start = source.find("pub fn CrmStandalone").expect("mount");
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
        assert_eq!(mount.matches("lead_attempt.set(next_attempt(cur))").count(), 5);
        assert_eq!(
            mount.matches("activity_attempt.set(next_attempt(cur))").count(),
            4
        );
        assert!(!mount.contains("next_attempt(*lead_attempt.read())"));
        assert!(!mount.contains("next_attempt(*activity_attempt.read())"));
    }

    #[test]
    fn port_scope_stable_until_actor_header_slug_or_context_changes() {
        let ctx =
            |company: &str, assignment: &str, revision: u64, version: u64, branch: Option<&str>, department: Option<&str>| {
                erpx_client::Context::new(
                    company,
                    assignment,
                    revision,
                    version,
                    branch.map(str::to_owned),
                    department.map(str::to_owned),
                )
                .expect("context")
            };
        let context = ctx("co-acme", "as-7", 4, 2, Some("main"), Some("ops"));
        let headers = vec![("host".to_owned(), "acme.example".to_owned())];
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
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        assert_ne!(
            first,
            port_scope(
                "https://api.example.test",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "beacon",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &[], &context, Some("u-1"))
        );
        let other_headers = vec![("host".to_owned(), "other.example".to_owned())];
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &other_headers,
                &context,
                Some("u-1")
            )
        );
        for changed in [
            ctx("co-other", "as-7", 4, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-9", 4, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 5, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 4, 3, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 4, 2, Some("east"), Some("ops")),
            ctx("co-acme", "as-7", 4, 2, None, Some("ops")),
            ctx("co-acme", "as-7", 4, 2, Some("main"), Some("sales")),
            ctx("co-acme", "as-7", 4, 2, Some("main"), None),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
    }

    #[test]
    fn standalone_mount_memoizes_port_and_scopes_tenant_by_actor() {
        let source = include_str!("crm.rs");
        let start = source.find("pub fn CrmStandalone").expect("mount");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..tests_at];
        let memo_at = mount.find("let mut memo = use_signal").expect("port memo");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let build_at = mount
            .find("current.0.as_ref() != Some(&scope)")
            .expect("scope check");
        let port_at = mount.find("HttpCrmPort::new").expect("port");
        assert!(memo_at < gate_return_at && gate_return_at < build_at && build_at < port_at);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(
            mount.contains("let port = memo.read().clone().1.expect(\"memoized crm port\");")
        );
        assert!(
            mount.contains("stamp(&mut tenant, scope.user.as_deref().unwrap_or_default())")
        );
        assert_eq!(mount.matches("use_signal").count(), 10);
        let helper = source.find("fn tenant_key").expect("tenant helper");
        let scope_at = source.find("struct Scope").expect("scope struct");
        let helper_body = &source[helper..scope_at];
        assert!(!helper_body.contains("headers"));
    }
}
