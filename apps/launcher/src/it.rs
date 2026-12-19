use std::sync::Arc;

use dioxus::prelude::*;
use erpx_it_product_ui::{
    AccessSetup, AgentKind, AgentList, AgentRecord, AiAdminSection, ApprovalPort, ApprovalRecord,
    ApprovalSection, AssignmentList, AssignmentRecord, EntryList, EntryRecord, ExecutivePort,
    ExecutiveRecord, ExecutiveSection, HttpItPort, ItHome, ItPort, ItSuite, NotificationsSection,
    PlatformUsageList, ReadinessSection, UsagePort, UsageRecord, UsageSection, agent_id_ok,
    evidence_query_ok,
};

#[derive(Clone)]
struct ItP(Arc<dyn ItPort>);

impl PartialEq for ItP {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct ApP(Arc<dyn ApprovalPort>);

impl PartialEq for ApP {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct ExP(Arc<dyn ExecutivePort>);

impl PartialEq for ExP {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct UsP(Arc<dyn UsagePort>);

impl PartialEq for UsP {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Entries,
    Entry,
    Assignments,
    Assignment,
    Agents,
    Agent,
    AccessSetup,
    Approvals,
    ApprovalRecord,
    AiProviders,
    Notifications,
    ExecutiveReports,
    ExecutiveRecord,
    Readiness,
    Usage,
    UsageRecord,
    PlatformUsage,
    Suite,
}

impl Screen {
    fn all() -> [Screen; 19] {
        [
            Screen::Home,
            Screen::Entries,
            Screen::Entry,
            Screen::Assignments,
            Screen::Assignment,
            Screen::Agents,
            Screen::Agent,
            Screen::AccessSetup,
            Screen::Approvals,
            Screen::ApprovalRecord,
            Screen::AiProviders,
            Screen::Notifications,
            Screen::ExecutiveReports,
            Screen::ExecutiveRecord,
            Screen::Readiness,
            Screen::Usage,
            Screen::UsageRecord,
            Screen::PlatformUsage,
            Screen::Suite,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "it-home",
            Screen::Entries => "it-entries",
            Screen::Entry => "it-entry",
            Screen::Assignments => "it-assignments",
            Screen::Assignment => "it-assignment",
            Screen::Agents => "it-agents",
            Screen::Agent => "it-agent",
            Screen::AccessSetup => "it-access-setup",
            Screen::Approvals => "it-approvals",
            Screen::ApprovalRecord => "it-approval-record",
            Screen::AiProviders => "it-ai-providers",
            Screen::Notifications => "it-notifications",
            Screen::ExecutiveReports => "it-executive-reports",
            Screen::ExecutiveRecord => "it-executive-record",
            Screen::Readiness => "it-readiness",
            Screen::Usage => "it-usage",
            Screen::UsageRecord => "it-usage-record",
            Screen::PlatformUsage => "it-platform-usage",
            Screen::Suite => "it-suite",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Entries => "Entries",
            Screen::Entry => "Entry",
            Screen::Assignments => "Assignments",
            Screen::Assignment => "Assignment",
            Screen::Agents => "Agents",
            Screen::Agent => "Agent",
            Screen::AccessSetup => "Access setup",
            Screen::Approvals => "Approvals",
            Screen::ApprovalRecord => "Approval record",
            Screen::AiProviders => "AI providers",
            Screen::Notifications => "Notifications",
            Screen::ExecutiveReports => "Executive reports",
            Screen::ExecutiveRecord => "Executive record",
            Screen::Readiness => "Readiness",
            Screen::Usage => "Usage",
            Screen::UsageRecord => "Usage record",
            Screen::PlatformUsage => "Platform usage",
            Screen::Suite => "Suite",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().count() <= 200 && !text.chars().any(char::is_control)
}

fn agent_ready(kind: &str, id: &str) -> bool {
    AgentKind::parse(kind.trim()).is_some() && agent_id_ok(id.trim())
}

fn approval_ready(kind: &str, id: &str) -> bool {
    evidence_query_ok(kind.trim(), id.trim())
}

fn month_ready(text: &str) -> bool {
    erpx_it_product_ui::usage::usage_month_ok(text.trim())
}

fn item_ready(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= 512
        && !text.chars().any(char::is_control)
        && !text.chars().any(char::is_whitespace)
}

fn usage_ready(month: &str, id: &str) -> bool {
    month_ready(month) && item_ready(id)
}

fn executive_ready(text: &str) -> bool {
    erpx_it_product_ui::executive::report_id_ok(text.trim())
}

fn plain_id(text: &str) -> bool {
    id_ok(text) && !text.chars().any(char::is_whitespace)
}

fn segment_ok(text: &str) -> bool {
    !text.is_empty() && text.trim() == text && !text.chars().any(char::is_whitespace)
}

fn clean_plain(text: &str) -> Option<String> {
    let text = text.trim();
    plain_id(text).then(|| text.to_owned())
}

fn clean_executive(text: &str) -> Option<String> {
    let text = text.trim();
    (segment_ok(text) && executive_ready(text)).then(|| text.to_owned())
}

fn clean_agent(kind: &str, id: &str) -> Option<(String, String)> {
    let kind = kind.trim();
    let id = id.trim();
    (agent_ready(kind, id) && segment_ok(id)).then(|| (kind.to_owned(), id.to_owned()))
}

fn clean_approval(kind: &str, id: &str) -> Option<(String, String)> {
    let kind = kind.trim();
    let id = id.trim();
    (approval_ready(kind, id) && segment_ok(id)).then(|| (kind.to_owned(), id.to_owned()))
}

fn clean_usage(month: &str, id: &str) -> Option<(String, String)> {
    let month = month.trim();
    let id = id.trim();
    usage_ready(month, id).then(|| (month.to_owned(), id.to_owned()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Entry(String),
    Assignment(String),
    Agent(String, String),
    Approval(String, String),
    Executive(String),
    Usage(String, String),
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
    if !path.starts_with("/it/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "it" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() < 5 || parts[0] != "" || parts[1] != "it" || parts[2] != slug {
        return Entry::Unavailable;
    }
    match parts[3] {
        "entry" if parts.len() == 5 && segment_ok(parts[4]) && plain_id(parts[4]) => {
            Entry::Link(Link::Entry(parts[4].to_owned()))
        }
        "assignment" if parts.len() == 5 && segment_ok(parts[4]) && plain_id(parts[4]) => {
            Entry::Link(Link::Assignment(parts[4].to_owned()))
        }
        "agent"
            if parts.len() == 6
                && AgentKind::parse(parts[4]).is_some()
                && segment_ok(parts[5])
                && agent_id_ok(parts[5]) =>
        {
            Entry::Link(Link::Agent(parts[4].to_owned(), parts[5].to_owned()))
        }
        "approval"
            if parts.len() == 6 && segment_ok(parts[5]) && approval_ready(parts[4], parts[5]) =>
        {
            Entry::Link(Link::Approval(parts[4].to_owned(), parts[5].to_owned()))
        }
        "executive" if parts.len() == 5 && segment_ok(parts[4]) && executive_ready(parts[4]) => {
            Entry::Link(Link::Executive(parts[4].to_owned()))
        }
        "usage"
            if parts.len() == 6 && segment_ok(parts[5]) && usage_ready(parts[4], parts[5]) =>
        {
            Entry::Link(Link::Usage(parts[4].to_owned(), parts[5].to_owned()))
        }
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
        if let Some(route) = crate::select::setting("ERPX_IT_ROUTE") {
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
) -> Option<erpx_client::Context> {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    inbox.context().cloned().or(fallback)
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_IT_ENTRY_ID").and_then(|value| clean_plain(&value))
    {
        return Some(format!("/it/{slug}/entry/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_IT_ASSIGNMENT_ID").and_then(|value| clean_plain(&value))
    {
        return Some(format!("/it/{slug}/assignment/{id}"));
    }
    if let (Some(kind), Some(id)) = (
        crate::select::setting("ERPX_IT_AGENT_KIND"),
        crate::select::setting("ERPX_IT_AGENT_ID"),
    ) {
        if let Some((kind, id)) = clean_agent(&kind, &id) {
            return Some(format!("/it/{slug}/agent/{kind}/{id}"));
        }
    }
    if let (Some(kind), Some(id)) = (
        crate::select::setting("ERPX_IT_APPROVAL_KIND"),
        crate::select::setting("ERPX_IT_APPROVAL_ID"),
    ) {
        if let Some((kind, id)) = clean_approval(&kind, &id) {
            return Some(format!("/it/{slug}/approval/{kind}/{id}"));
        }
    }
    if let Some(id) =
        crate::select::setting("ERPX_IT_EXECUTIVE_ID").and_then(|value| clean_executive(&value))
    {
        return Some(format!("/it/{slug}/executive/{id}"));
    }
    if let (Some(month), Some(id)) = (
        crate::select::setting("ERPX_IT_USAGE_MONTH"),
        crate::select::setting("ERPX_IT_USAGE_ID"),
    ) {
        if let Some((month, id)) = clean_usage(&month, &id) {
            return Some(format!("/it/{slug}/usage/{month}/{id}"));
        }
    }
    None
}

fn month_now() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        String::new()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);
        erpx_it_product_ui::screens::bangkok_month_at(secs)
    }
}

fn lookup_id(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "it-root",
            section { class: "it-card", aria_label: "{title}",
                h2 { class: "it-h2", "{title}" }
                input {
                    class: "it-search-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} ID",
                    aria_label: "{title} ID",
                    oninput: move |evt| text.set(evt.value()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            let query = text.read().trim().to_owned();
                            if id_ok(&query) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "it-btn it-btn-ghost",
                    type: "button",
                    disabled: !id_ok(&value),
                    onclick: move |_| {
                        let query = text.read().trim().to_owned();
                        if id_ok(&query) {
                            picked.set(Some(query));
                        }
                    },
                    "{open}"
                }
            }
        }
    }
}

fn lookup_pair(
    title: &'static str,
    open: &'static str,
    first: &'static str,
    second: &'static str,
    mut first_text: Signal<String>,
    mut second_text: Signal<String>,
    mut picked: Signal<Option<(String, String)>>,
    ready: fn(&str, &str) -> bool,
) -> Element {
    let first_value = first_text.read().clone();
    let second_value = second_text.read().clone();
    let go = ready(&first_value, &second_value);
    rsx! {
        div { class: "it-root",
            section { class: "it-card", aria_label: "{title}",
                h2 { class: "it-h2", "{title}" }
                label { class: "it-form-label", r#for: "it-lookup-first",
                    "{first}"
                    input {
                        id: "it-lookup-first",
                        class: "it-search-input",
                        type: "text",
                        value: "{first_value}",
                        placeholder: "{first}",
                        aria_label: "{first}",
                        oninput: move |evt| first_text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let first_query = first_text.read().trim().to_owned();
                                let second_query = second_text.read().trim().to_owned();
                                if ready(&first_query, &second_query) {
                                    picked.set(Some((first_query, second_query)));
                                }
                            }
                        },
                    }
                }
                label { class: "it-form-label", r#for: "it-lookup-second",
                    "{second}"
                    input {
                        id: "it-lookup-second",
                        class: "it-search-input",
                        type: "text",
                        value: "{second_value}",
                        placeholder: "{second}",
                        aria_label: "{second}",
                        oninput: move |evt| second_text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let first_query = first_text.read().trim().to_owned();
                                let second_query = second_text.read().trim().to_owned();
                                if ready(&first_query, &second_query) {
                                    picked.set(Some((first_query, second_query)));
                                }
                            }
                        },
                    }
                }
                button {
                    class: "it-btn it-btn-ghost",
                    type: "button",
                    disabled: !go,
                    onclick: move |_| {
                        let first_query = first_text.read().trim().to_owned();
                        let second_query = second_text.read().trim().to_owned();
                        if ready(&first_query, &second_query) {
                            picked.set(Some((first_query, second_query)));
                        }
                    },
                    "{open}"
                }
            }
        }
    }
}

#[component]
fn HomeView(port: ItP, slug: String) -> Element {
    ItHome(port.0, slug)
}

#[component]
fn EntriesView(port: ItP, slug: String) -> Element {
    EntryList(port.0, slug)
}

#[component]
fn EntryView(port: ItP, slug: String, id: String) -> Element {
    EntryRecord(port.0, slug, id)
}

#[component]
fn AssignmentsView(port: ItP, slug: String) -> Element {
    AssignmentList(port.0, slug)
}

#[component]
fn AssignmentView(port: ItP, slug: String, id: String) -> Element {
    AssignmentRecord(port.0, slug, id)
}

#[component]
fn AgentsView(port: ItP, slug: String) -> Element {
    AgentList(port.0, slug)
}

#[component]
fn AgentView(port: ItP, slug: String, kind: String, id: String) -> Element {
    AgentRecord(port.0, slug, kind, id)
}

#[component]
fn AccessView(port: ItP, slug: String) -> Element {
    AccessSetup(port.0, slug)
}

#[component]
fn ApprovalsView(port: ItP, slug: String) -> Element {
    ApprovalSection(port.0, slug)
}

#[component]
fn ApprovalRecordView(port: ApP, slug: String, kind: String, id: String) -> Element {
    ApprovalRecord(port.0, slug, kind, id)
}

#[component]
fn AiView(port: ItP, slug: String) -> Element {
    AiAdminSection(port.0, slug)
}

#[component]
fn NotificationsView(port: ItP, slug: String) -> Element {
    NotificationsSection(port.0, slug)
}

#[component]
fn ExecutiveReportsView(port: ItP, slug: String) -> Element {
    ExecutiveSection(port.0, slug)
}

#[component]
fn ExecutiveRecordView(port: ExP, slug: String, id: String) -> Element {
    ExecutiveRecord(port.0, slug, id)
}

#[component]
fn ReadinessView(port: ItP, slug: String) -> Element {
    ReadinessSection(port.0, slug)
}

#[component]
fn UsageView(port: ItP, slug: String, month: String) -> Element {
    UsageSection(port.0, slug, month)
}

#[component]
fn UsageRecordView(port: UsP, slug: String, month: String, id: String) -> Element {
    UsageRecord(port.0, slug, month, id)
}

#[component]
fn PlatformUsageView(port: UsP, month: String) -> Element {
    PlatformUsageList(port.0, month)
}

#[component]
fn SuiteView(port: ItP, slug: String) -> Element {
    ItSuite(port.0, slug)
}

#[component]
pub fn ItStandalone() -> Element {
    let stand = crate::select::stand("IT");
    let fallback = crate::select::context("IT");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let Gate::Open(context) = gate(held.read().clone()) else {
        return rsx! {
            div { class: "it-root",
                section { class: "it-card", aria_label: "IT sign in required",
                    h2 { class: "it-h2", "Sign in required" }
                    p { class: "it-muted", "Sign in and choose a company workspace to open IT." }
                }
            }
        };
    };
    let make = || {
        let context = context.clone();
        HttpItPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context)
    };
    let it_port: Arc<dyn ItPort> = Arc::new(make());
    let approval_port: Arc<dyn ApprovalPort> = Arc::new(make());
    let executive_port: Arc<dyn ExecutivePort> = Arc::new(make());
    let usage_port: Arc<dyn UsagePort> = Arc::new(make());
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Entry(_)) => Screen::Entry,
        Entry::Link(Link::Assignment(_)) => Screen::Assignment,
        Entry::Link(Link::Agent(..)) => Screen::Agent,
        Entry::Link(Link::Approval(..)) => Screen::ApprovalRecord,
        Entry::Link(Link::Executive(_)) => Screen::ExecutiveRecord,
        Entry::Link(Link::Usage(..)) => Screen::UsageRecord,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_entry = match &entry {
        Entry::Link(Link::Entry(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_assignment = match &entry {
        Entry::Link(Link::Assignment(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_agent = match &entry {
        Entry::Link(Link::Agent(kind, id)) => Some((kind.clone(), id.clone())),
        _ => None,
    };
    let linked_agent_kind = linked_agent.as_ref().map(|(kind, _)| kind.clone());
    let linked_agent_id = linked_agent.as_ref().map(|(_, id)| id.clone());
    let linked_approval = match &entry {
        Entry::Link(Link::Approval(kind, id)) => Some((kind.clone(), id.clone())),
        _ => None,
    };
    let linked_approval_kind = linked_approval.as_ref().map(|(kind, _)| kind.clone());
    let linked_approval_id = linked_approval.as_ref().map(|(_, id)| id.clone());
    let linked_executive = match &entry {
        Entry::Link(Link::Executive(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_usage = match &entry {
        Entry::Link(Link::Usage(month, id)) => Some((month.clone(), id.clone())),
        _ => None,
    };
    let linked_usage_month = linked_usage.as_ref().map(|(month, _)| month.clone());
    let linked_usage_id = linked_usage.as_ref().map(|(_, id)| id.clone());
    let mut screen = use_signal(|| linked_screen);
    let entry_text = use_signal(|| linked_entry.clone().unwrap_or_default());
    let entry_id = use_signal(|| linked_entry.clone());
    let assignment_text = use_signal(|| linked_assignment.clone().unwrap_or_default());
    let assignment_id = use_signal(|| linked_assignment.clone());
    let agent_kind_text = use_signal(|| linked_agent_kind.clone().unwrap_or_default());
    let agent_id_text = use_signal(|| linked_agent_id.clone().unwrap_or_default());
    let agent_pick = use_signal(|| linked_agent.clone());
    let approval_kind_text = use_signal(|| linked_approval_kind.clone().unwrap_or_default());
    let approval_id_text = use_signal(|| linked_approval_id.clone().unwrap_or_default());
    let approval_pick = use_signal(|| linked_approval.clone());
    let executive_text = use_signal(|| linked_executive.clone().unwrap_or_default());
    let executive_id = use_signal(|| linked_executive.clone());
    let record_month_text =
        use_signal(|| linked_usage_month.clone().unwrap_or_else(month_now));
    let usage_item_text = use_signal(|| linked_usage_id.clone().unwrap_or_default());
    let usage_pick = use_signal(|| linked_usage.clone());
    let seed_month = use_signal(month_now);
    let active = *screen.read();
    let open_entry = entry_id.read().clone();
    let open_assignment = assignment_id.read().clone();
    let open_agent = agent_pick.read().clone();
    let open_approval = approval_pick.read().clone();
    let open_executive = executive_id.read().clone();
    let open_usage = usage_pick.read().clone();
    let month_seed = seed_month.read().clone();
    let view = ItP(it_port.clone());
    let approval_view = ApP(approval_port.clone());
    let executive_view = ExP(executive_port.clone());
    let usage_view = UsP(usage_port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "it-root",
                section { class: "it-card", aria_label: "IT record link unavailable",
                    h2 { class: "it-h2", "Record link unavailable" }
                    p { class: "it-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{Screen::Home.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Entries => rsx! {
            div { key: "{Screen::Entries.key()}",
                EntriesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Entry => rsx! {
            { lookup_id("Entry", "Open entry", entry_text, entry_id) }
            if let Some(id) = &open_entry {
                div { key: "it-entry-{id}",
                    EntryView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Assignments => rsx! {
            div { key: "{Screen::Assignments.key()}",
                AssignmentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Assignment => rsx! {
            { lookup_id("Assignment", "Open assignment", assignment_text, assignment_id) }
            if let Some(id) = &open_assignment {
                div { key: "it-assignment-{id}",
                    AssignmentView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Agents => rsx! {
            div { key: "{Screen::Agents.key()}",
                AgentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Agent => rsx! {
            { lookup_pair("Agent", "Open agent", "Agent kind", "Agent ID", agent_kind_text, agent_id_text, agent_pick, agent_ready) }
            if let Some((kind, id)) = &open_agent {
                div { key: "it-agent-{kind}-{id}",
                    AgentView { port: view.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                }
            }
        },
        Screen::AccessSetup => rsx! {
            div { key: "{Screen::AccessSetup.key()}",
                AccessView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Approvals => rsx! {
            div { key: "{Screen::Approvals.key()}",
                ApprovalsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ApprovalRecord => rsx! {
            { lookup_pair("Approval record", "Open approval record", "Approval kind", "Record ID", approval_kind_text, approval_id_text, approval_pick, approval_ready) }
            if let Some((kind, id)) = &open_approval {
                div { key: "it-approval-record-{kind}-{id}",
                    ApprovalRecordView { port: approval_view.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                }
            }
        },
        Screen::AiProviders => rsx! {
            div { key: "{Screen::AiProviders.key()}",
                AiView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Notifications => rsx! {
            div { key: "{Screen::Notifications.key()}",
                NotificationsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ExecutiveReports => rsx! {
            div { key: "{Screen::ExecutiveReports.key()}",
                ExecutiveReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ExecutiveRecord => rsx! {
            { lookup_id("Executive record", "Open executive record", executive_text, executive_id) }
            if let Some(id) = &open_executive {
                div { key: "it-executive-record-{id}",
                    ExecutiveRecordView { port: executive_view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Readiness => rsx! {
            div { key: "{Screen::Readiness.key()}",
                ReadinessView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Usage => rsx! {
            div { key: "{Screen::Usage.key()}",
                UsageView { port: view.clone(), slug: slug.clone(), month: month_seed.clone() }
            }
        },
        Screen::UsageRecord => rsx! {
            { lookup_pair("Usage record", "Open usage record", "Month (YYYY-MM)", "Item ID", record_month_text, usage_item_text, usage_pick, usage_ready) }
            if let Some((month, id)) = &open_usage {
                div { key: "it-usage-record-{month}-{id}",
                    UsageRecordView { port: usage_view.clone(), slug: slug.clone(), month: month.clone(), id: id.clone() }
                }
            }
        },
        Screen::PlatformUsage => rsx! {
            div { key: "{Screen::PlatformUsage.key()}",
                PlatformUsageView { port: usage_view.clone(), month: month_seed.clone() }
            }
        },
        Screen::Suite => rsx! {
            div { key: "{Screen::Suite.key()}",
                SuiteView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        nav { class: "it-nav", aria_label: "IT screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "it-tab it-tab-active" } else { "it-tab" },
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
mod screen_tests {
    use super::{
        Entry, Gate, Link, Screen, agent_ready, approval_ready, entry_for, executive_ready, gate,
        id_ok, item_ready, month_ready, usage_ready,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 19);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_id_needs_bounded_nonblank_text() {
        assert!(id_ok("person:p-1"));
        assert!(id_ok("  person:p-1  "));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("a\nb"));
        assert!(!id_ok(&"x".repeat(201)));
        assert!(id_ok(&"x".repeat(200)));
    }

    #[test]
    fn pair_lookups_need_valid_kind_and_id() {
        assert!(agent_ready("agent_version", "av-1"));
        assert!(agent_ready(" agent_pool ", " pool-1 "));
        assert!(!agent_ready("bogus", "av-1"));
        assert!(!agent_ready("agent_version", ""));
        assert!(!agent_ready("agent_version", &"x".repeat(201)));
        assert!(approval_ready("expense", "rec-1"));
        assert!(approval_ready(" leave_cancellation ", "rec-1"));
        assert!(!approval_ready("bogus", "rec-1"));
        assert!(!approval_ready("expense", "has space"));
        assert!(!approval_ready("expense", ""));
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/it/acme/entry/entry-1".to_owned())),
            Entry::Link(Link::Entry("entry-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/assignment/assign-1".to_owned())),
            Entry::Link(Link::Assignment("assign-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/it/acme/agent/agent_pool/pool-1".to_owned())
            ),
            Entry::Link(Link::Agent(
                "agent_pool".to_owned(),
                "pool-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/it/acme/approval/expense/rec-1".to_owned())
            ),
            Entry::Link(Link::Approval(
                "expense".to_owned(),
                "rec-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/executive/report-1".to_owned())),
            Entry::Link(Link::Executive("report-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/it/acme/usage/2026-12/item-1".to_owned())
            ),
            Entry::Link(Link::Usage(
                "2026-12".to_owned(),
                "item-1".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/it/acme/entry/entry-1?tab=detail".to_owned())
            ),
            Entry::Link(Link::Entry("entry-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/it/acme".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert!(executive_ready("report-1"));
        assert!(!executive_ready(""));
        assert!(!executive_ready("has space"));
        assert!(!executive_ready(&"x".repeat(201)));
        assert_eq!(
            entry_for("acme", Some("/it/other/entry/entry-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/entry/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/entry".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it//acme/entry/entry-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/entry/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/entry/entry-1/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/it/acme/entry/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/agent/bogus/pool-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/it/acme/agent/agent_pool/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/approval/bogus/rec-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/it/acme/approval/expense/has space".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/it/acme/executive/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/usage/2026-13/item-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/it/acme/usage/2026-12/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/it/acme/usage/2026-12/{}", "x".repeat(513)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn usage_lookups_need_valid_month_and_item() {
        assert!(month_ready("2026-12"));
        assert!(month_ready(" 2026-01 "));
        assert!(!month_ready(""));
        assert!(!month_ready("2026-13"));
        assert!(!month_ready("2026-1"));
        assert!(item_ready("item-1"));
        assert!(!item_ready(""));
        assert!(!item_ready("has space"));
        assert!(usage_ready("2026-12", "item-1"));
        assert!(!usage_ready("2026-13", "item-1"));
        assert!(!usage_ready("2026-12", ""));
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
    fn standalone_mount_bootstraps_and_gates_before_any_it_fetch() {
        let source = include_str!("it.rs");
        let start = source.find("pub fn ItStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpItPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert_eq!(mount.matches("Arc::new(make())").count(), 4);
        assert!(mount.contains("Sign in required"));
    }
}
