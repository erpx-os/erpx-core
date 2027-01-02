use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::{now_millis, stored_company_selector};
use super::{blocked_transport, client_transport, held_context, with_selector_header};

#[derive(Clone)]
pub(super) struct ItPort {
    pub(super) port: Arc<dyn erpx_it_product_ui::ItPort>,
    pub(super) approvals: Arc<dyn erpx_it_product_ui::ApprovalPort>,
    pub(super) executive: Arc<dyn erpx_it_product_ui::ExecutivePort>,
    pub(super) usage: Arc<dyn erpx_it_product_ui::UsagePort>,
}

impl PartialEq for ItPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port)
    }
}

pub(super) fn live_it_port(held: Option<erpx_client::Context>) -> ItPort {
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
    let mut http = erpx_it_product_ui::HttpItPort::new(base, slug, headers, transport)
        .with_origin(anchor.clone());
    if let Some(context) = context {
        http = http.with_context(context);
    }
    let http = Arc::new(http);
    ItPort {
        port: http.clone(),
        approvals: http.clone(),
        executive: http.clone(),
        usage: http,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ItScreen {
    Home,
    Entries,
    Entry,
    Assignments,
    Assignment,
    Directory,
    Policies,
    Resources,
    Settings,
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

pub(super) fn it_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty() && id.chars().count() <= 200 && !id.chars().any(char::is_control)).then(|| id.to_owned())
}

pub(super) fn it_agent(kind: &str, id: &str) -> Option<(String, String)> {
    let kind = kind.trim();
    let id = it_id(id)?;
    (erpx_it_product_ui::AgentKind::parse(kind).is_some() && erpx_it_product_ui::agent_id_ok(&id))
        .then(|| (kind.to_owned(), id))
}

pub(super) fn it_approval(kind: &str, id: &str) -> Option<(String, String)> {
    let kind = kind.trim();
    let id = id.trim();
    (erpx_it_product_ui::evidence_query_ok(kind, id)).then(|| (kind.to_owned(), id.to_owned()))
}

pub(super) fn it_usage(month: &str, id: &str) -> Option<(String, String)> {
    let month = month.trim();
    let id = id.trim();
    let item_ok = !id.is_empty()
        && id.chars().count() <= 512
        && !id.chars().any(char::is_control)
        && !id.chars().any(char::is_whitespace);
    (erpx_it_product_ui::usage::usage_month_ok(month) && item_ok)
        .then(|| (month.to_owned(), id.to_owned()))
}

pub(super) fn it_month() -> String {
    erpx_it_product_ui::screens::bangkok_month_at(now_millis() / 1000)
}

#[cfg(test)]
#[test]
fn it_id_trims_and_rejects_empty() {
    assert_eq!(it_id("  person:p-1  "), Some("person:p-1".to_owned()));
    assert_eq!(it_id(""), None);
    assert_eq!(it_id("   "), None);
    assert_eq!(it_id("a\nb"), None);
    assert_eq!(it_id(&"x".repeat(201)), None);
    assert_eq!(it_id(&"x".repeat(200)), Some("x".repeat(200)));
}

#[cfg(test)]
#[test]
fn it_pair_lookups_need_valid_kind_and_id() {
    assert_eq!(
        it_agent(" agent_version ", " av-1 "),
        Some(("agent_version".to_owned(), "av-1".to_owned()))
    );
    assert_eq!(it_agent("bogus", "av-1"), None);
    assert_eq!(it_agent("agent_version", ""), None);
    assert_eq!(
        it_approval(" expense ", "rec-1"),
        Some(("expense".to_owned(), "rec-1".to_owned()))
    );
    assert_eq!(it_approval("bogus", "rec-1"), None);
    assert_eq!(it_approval("expense", "has space"), None);
    assert_eq!(
        it_usage(" 2026-12 ", "item-1"),
        Some(("2026-12".to_owned(), "item-1".to_owned()))
    );
    assert_eq!(it_usage("2026-13", "item-1"), None);
    assert_eq!(it_usage("2026-12", ""), None);
    assert_eq!(it_usage("2026-12", "has space"), None);
}

#[component]
pub(super) fn ItHomeView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ItHome(port.port, slug)
}

#[component]
pub(super) fn ItEntryListView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::EntryList(port.port, slug)
}

#[component]
pub(super) fn ItEntryRecordView(port: ItPort, slug: String, id: String) -> Element {
    erpx_it_product_ui::EntryRecord(port.port, slug, id)
}

#[component]
pub(super) fn ItAssignmentListView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::AssignmentList(port.port, slug)
}

#[component]
pub(super) fn ItAssignmentRecordView(port: ItPort, slug: String, id: String) -> Element {
    erpx_it_product_ui::AssignmentRecord(port.port, slug, id)
}

#[component]
pub(super) fn ItDirectoryView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::DirectorySection(port.port, slug)
}

#[component]
pub(super) fn ItPoliciesView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::PoliciesSection(port.port, slug)
}

#[component]
pub(super) fn ItResourcesView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ResourcesSection(port.port, slug)
}

#[component]
pub(super) fn ItSettingsView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::SettingsSection(port.port, slug)
}

#[component]
pub(super) fn ItAgentListView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::AgentList(port.port, slug)
}

#[component]
pub(super) fn ItAgentRecordView(port: ItPort, slug: String, kind: String, id: String) -> Element {
    erpx_it_product_ui::AgentRecord(port.port, slug, kind, id)
}

#[component]
pub(super) fn ItAccessSetupView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::AccessSetup(port.port, slug)
}

#[component]
pub(super) fn ItApprovalsView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ApprovalSection(port.port, slug)
}

#[component]
pub(super) fn ItApprovalRecordView(port: ItPort, slug: String, kind: String, id: String) -> Element {
    erpx_it_product_ui::ApprovalRecord(port.approvals, slug, kind, id)
}

#[component]
pub(super) fn ItAiProvidersView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::AiAdminSection(port.port, slug)
}

#[component]
pub(super) fn ItNotificationsView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::NotificationsSection(port.port, slug)
}

#[component]
pub(super) fn ItExecutiveReportsView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ExecutiveSection(port.port, slug)
}

#[component]
pub(super) fn ItExecutiveRecordView(port: ItPort, slug: String, id: String) -> Element {
    erpx_it_product_ui::ExecutiveRecord(port.executive, slug, id)
}

#[component]
pub(super) fn ItReadinessView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ReadinessSection(port.port, slug)
}

#[component]
pub(super) fn ItUsageView(port: ItPort, slug: String, month: String) -> Element {
    erpx_it_product_ui::UsageSection(port.port, slug, month)
}

#[component]
pub(super) fn ItUsageRecordView(port: ItPort, slug: String, month: String, id: String) -> Element {
    erpx_it_product_ui::UsageRecord(port.usage, slug, month, id)
}

#[component]
pub(super) fn ItPlatformUsageView(port: ItPort, month: String) -> Element {
    erpx_it_product_ui::PlatformUsageList(port.usage, month)
}

#[component]
pub(super) fn ItSuiteView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ItSuite(port.port, slug)
}

#[component]
pub(super) fn ItPanel(port: ItPort, slug: String) -> Element {
    let mut screen = use_signal(|| ItScreen::Home);
    let mut entry_text = use_signal(String::new);
    let mut entry_id = use_signal(|| None::<String>);
    let mut assignment_text = use_signal(String::new);
    let mut assignment_id = use_signal(|| None::<String>);
    let mut agent_kind_text = use_signal(String::new);
    let mut agent_id_text = use_signal(String::new);
    let mut agent_pick = use_signal(|| None::<(String, String)>);
    let mut approval_kind_text = use_signal(String::new);
    let mut approval_id_text = use_signal(String::new);
    let mut approval_pick = use_signal(|| None::<(String, String)>);
    let mut executive_text = use_signal(String::new);
    let mut executive_id = use_signal(|| None::<String>);
    let mut record_month_text = use_signal(it_month);
    let mut usage_item_text = use_signal(String::new);
    let mut usage_pick = use_signal(|| None::<(String, String)>);
    let seed_month = use_signal(it_month);
    let now = *screen.read();
    let entry_value = entry_text.read().clone();
    let assignment_value = assignment_text.read().clone();
    let agent_kind_value = agent_kind_text.read().clone();
    let agent_id_value = agent_id_text.read().clone();
    let approval_kind_value = approval_kind_text.read().clone();
    let approval_id_value = approval_id_text.read().clone();
    let executive_value = executive_text.read().clone();
    let record_month_value = record_month_text.read().clone();
    let usage_item_value = usage_item_text.read().clone();
    let entry = entry_id.read().clone();
    let assignment = assignment_id.read().clone();
    let agent = agent_pick.read().clone();
    let approval = approval_pick.read().clone();
    let executive = executive_id.read().clone();
    let usage = usage_pick.read().clone();
    let month_seed = seed_month.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Technology",
            nav { class: "fx-tiles", aria_label: "Technology screens",
                button {
                    class: if now == ItScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Home { "true" } else { "false" },
                    aria_label: "Open technology home",
                    onclick: move |_| screen.set(ItScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Entries { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Entries { "true" } else { "false" },
                    aria_label: "Open entries",
                    onclick: move |_| screen.set(ItScreen::Entries),
                    span { class: "fx-tile-label", "Entries" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Entry { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Entry { "true" } else { "false" },
                    aria_label: "Open entry",
                    onclick: move |_| screen.set(ItScreen::Entry),
                    span { class: "fx-tile-label", "Entry" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Assignments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Assignments { "true" } else { "false" },
                    aria_label: "Open assignments",
                    onclick: move |_| screen.set(ItScreen::Assignments),
                    span { class: "fx-tile-label", "Assignments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Assignment { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Assignment { "true" } else { "false" },
                    aria_label: "Open assignment",
                    onclick: move |_| screen.set(ItScreen::Assignment),
                    span { class: "fx-tile-label", "Assignment" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Directory { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Directory { "true" } else { "false" },
                    aria_label: "Open directory",
                    onclick: move |_| screen.set(ItScreen::Directory),
                    span { class: "fx-tile-label", "Directory" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Policies { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Policies { "true" } else { "false" },
                    aria_label: "Open policies",
                    onclick: move |_| screen.set(ItScreen::Policies),
                    span { class: "fx-tile-label", "Policies" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Resources { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Resources { "true" } else { "false" },
                    aria_label: "Open resources",
                    onclick: move |_| screen.set(ItScreen::Resources),
                    span { class: "fx-tile-label", "Resources" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Settings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Settings { "true" } else { "false" },
                    aria_label: "Open access settings",
                    onclick: move |_| screen.set(ItScreen::Settings),
                    span { class: "fx-tile-label", "Access settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Agents { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Agents { "true" } else { "false" },
                    aria_label: "Open agents",
                    onclick: move |_| screen.set(ItScreen::Agents),
                    span { class: "fx-tile-label", "Agents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Agent { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Agent { "true" } else { "false" },
                    aria_label: "Open agent",
                    onclick: move |_| screen.set(ItScreen::Agent),
                    span { class: "fx-tile-label", "Agent" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::AccessSetup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::AccessSetup { "true" } else { "false" },
                    aria_label: "Open access setup",
                    onclick: move |_| screen.set(ItScreen::AccessSetup),
                    span { class: "fx-tile-label", "Access setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Approvals { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Approvals { "true" } else { "false" },
                    aria_label: "Open approvals",
                    onclick: move |_| screen.set(ItScreen::Approvals),
                    span { class: "fx-tile-label", "Approvals" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::ApprovalRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::ApprovalRecord { "true" } else { "false" },
                    aria_label: "Open approval record",
                    onclick: move |_| screen.set(ItScreen::ApprovalRecord),
                    span { class: "fx-tile-label", "Approval record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::AiProviders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::AiProviders { "true" } else { "false" },
                    aria_label: "Open AI providers",
                    onclick: move |_| screen.set(ItScreen::AiProviders),
                    span { class: "fx-tile-label", "AI providers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Notifications { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Notifications { "true" } else { "false" },
                    aria_label: "Open notifications",
                    onclick: move |_| screen.set(ItScreen::Notifications),
                    span { class: "fx-tile-label", "Notifications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::ExecutiveReports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::ExecutiveReports { "true" } else { "false" },
                    aria_label: "Open executive reports",
                    onclick: move |_| screen.set(ItScreen::ExecutiveReports),
                    span { class: "fx-tile-label", "Executive reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::ExecutiveRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::ExecutiveRecord { "true" } else { "false" },
                    aria_label: "Open executive record",
                    onclick: move |_| screen.set(ItScreen::ExecutiveRecord),
                    span { class: "fx-tile-label", "Executive record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Readiness { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Readiness { "true" } else { "false" },
                    aria_label: "Open readiness",
                    onclick: move |_| screen.set(ItScreen::Readiness),
                    span { class: "fx-tile-label", "Readiness" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Usage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Usage { "true" } else { "false" },
                    aria_label: "Open usage",
                    onclick: move |_| screen.set(ItScreen::Usage),
                    span { class: "fx-tile-label", "Usage" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::UsageRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::UsageRecord { "true" } else { "false" },
                    aria_label: "Open usage record",
                    onclick: move |_| screen.set(ItScreen::UsageRecord),
                    span { class: "fx-tile-label", "Usage record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::PlatformUsage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::PlatformUsage { "true" } else { "false" },
                    aria_label: "Open platform usage",
                    onclick: move |_| screen.set(ItScreen::PlatformUsage),
                    span { class: "fx-tile-label", "Platform usage" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ItScreen::Suite { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Suite { "true" } else { "false" },
                    aria_label: "Open suite",
                    onclick: move |_| screen.set(ItScreen::Suite),
                    span { class: "fx-tile-label", "Suite" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                ItScreen::Home => rsx! {
                    ItHomeView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Entries => rsx! {
                    ItEntryListView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Entry => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{entry_value}",
                            placeholder: "Entry id",
                            aria_label: "Entry id",
                            oninput: move |evt| entry_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_id(&entry_value).is_none(),
                            onclick: move |_| entry_id.set(it_id(&entry_text.read())),
                            "Open entry"
                        }
                    }
                    if let Some(id) = &entry {
                        div { key: "{id}",
                            ItEntryRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an entry id to open the entry." }
                    }
                },
                ItScreen::Assignments => rsx! {
                    ItAssignmentListView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Assignment => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{assignment_value}",
                            placeholder: "Assignment id",
                            aria_label: "Assignment id",
                            oninput: move |evt| assignment_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_id(&assignment_value).is_none(),
                            onclick: move |_| assignment_id.set(it_id(&assignment_text.read())),
                            "Open assignment"
                        }
                    }
                    if let Some(id) = &assignment {
                        div { key: "{id}",
                            ItAssignmentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an assignment id to open the assignment." }
                    }
                },
                ItScreen::Directory => rsx! {
                    ItDirectoryView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Policies => rsx! {
                    ItPoliciesView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Resources => rsx! {
                    ItResourcesView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Settings => rsx! {
                    ItSettingsView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Agents => rsx! {
                    ItAgentListView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Agent => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{agent_kind_value}",
                            placeholder: "Agent kind",
                            aria_label: "Agent kind",
                            oninput: move |evt| agent_kind_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{agent_id_value}",
                            placeholder: "Agent id",
                            aria_label: "Agent id",
                            oninput: move |evt| agent_id_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_agent(&agent_kind_value, &agent_id_value).is_none(),
                            onclick: move |_| {
                                agent_pick.set(it_agent(&agent_kind_text.read(), &agent_id_text.read()))
                            },
                            "Open agent"
                        }
                    }
                    if let Some((kind, id)) = &agent {
                        div { key: "{kind}-{id}",
                            ItAgentRecordView { port: port.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an agent kind and id to open the agent." }
                    }
                },
                ItScreen::AccessSetup => rsx! {
                    ItAccessSetupView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Approvals => rsx! {
                    ItApprovalsView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::ApprovalRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{approval_kind_value}",
                            placeholder: "Approval kind",
                            aria_label: "Approval kind",
                            oninput: move |evt| approval_kind_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{approval_id_value}",
                            placeholder: "Record id",
                            aria_label: "Record id",
                            oninput: move |evt| approval_id_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_approval(&approval_kind_value, &approval_id_value).is_none(),
                            onclick: move |_| {
                                approval_pick.set(it_approval(&approval_kind_text.read(), &approval_id_text.read()))
                            },
                            "Open approval record"
                        }
                    }
                    if let Some((kind, id)) = &approval {
                        div { key: "{kind}-{id}",
                            ItApprovalRecordView { port: port.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an approval kind and record id to open the approval record." }
                    }
                },
                ItScreen::AiProviders => rsx! {
                    ItAiProvidersView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Notifications => rsx! {
                    ItNotificationsView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::ExecutiveReports => rsx! {
                    ItExecutiveReportsView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::ExecutiveRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{executive_value}",
                            placeholder: "Executive record id",
                            aria_label: "Executive record id",
                            oninput: move |evt| executive_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_id(&executive_value).is_none(),
                            onclick: move |_| executive_id.set(it_id(&executive_text.read())),
                            "Open executive record"
                        }
                    }
                    if let Some(id) = &executive {
                        div { key: "{id}",
                            ItExecutiveRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an executive record id to open the executive record." }
                    }
                },
                ItScreen::Readiness => rsx! {
                    ItReadinessView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Usage => rsx! {
                    ItUsageView { port: port.clone(), slug: slug.clone(), month: month_seed.clone() }
                },
                ItScreen::UsageRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{record_month_value}",
                            placeholder: "Month (YYYY-MM)",
                            aria_label: "Month (YYYY-MM)",
                            oninput: move |evt| record_month_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{usage_item_value}",
                            placeholder: "Item id",
                            aria_label: "Item id",
                            oninput: move |evt| usage_item_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_usage(&record_month_value, &usage_item_value).is_none(),
                            onclick: move |_| {
                                usage_pick.set(it_usage(&record_month_text.read(), &usage_item_text.read()))
                            },
                            "Open usage record"
                        }
                    }
                    if let Some((month, id)) = &usage {
                        div { key: "{month}-{id}",
                            ItUsageRecordView { port: port.clone(), slug: slug.clone(), month: month.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a month and item id to open the usage record." }
                    }
                },
                ItScreen::PlatformUsage => rsx! {
                    ItPlatformUsageView { port: port.clone(), month: month_seed.clone() }
                },
                ItScreen::Suite => rsx! {
                    ItSuiteView { port: port.clone(), slug: slug.clone() }
                },
            }
        }
    }
}

#[cfg(test)]
#[test]
fn it_panel_opens_technology_sections_through_typed_port() {
    let source = include_str!("it.rs");
    assert!(source.contains("erpx_it_product_ui::DirectorySection(port.port, slug)"));
    assert!(source.contains("erpx_it_product_ui::PoliciesSection(port.port, slug)"));
    assert!(source.contains("erpx_it_product_ui::ResourcesSection(port.port, slug)"));
    assert!(source.contains("erpx_it_product_ui::SettingsSection(port.port, slug)"));
    let start = source.find("fn ItPanel").expect("it panel");
    let rest = &source[start..];
    let end = rest.find("\n#[cfg(test)]\n#[test]\nfn it_panel_opens_technology_sections_through_typed_port()").expect("it panel test");
    let panel = &rest[..end];
    assert!(panel.contains("ItScreen::Directory"));
    assert!(panel.contains("ItDirectoryView { port: port.clone(), slug: slug.clone() }"));
    assert!(panel.contains("ItScreen::Policies"));
    assert!(panel.contains("ItPoliciesView { port: port.clone(), slug: slug.clone() }"));
    assert!(panel.contains("ItScreen::Resources"));
    assert!(panel.contains("ItResourcesView { port: port.clone(), slug: slug.clone() }"));
    assert!(panel.contains("ItScreen::Settings"));
    assert!(panel.contains("ItSettingsView { port: port.clone(), slug: slug.clone() }"));
    assert!(panel.contains("Open directory"));
    assert!(panel.contains("Open policies"));
    assert!(panel.contains("Open resources"));
    assert!(panel.contains("Open access settings"));
}
