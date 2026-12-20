use std::sync::Arc;

use dioxus::prelude::*;
use erpx_service_product_ui::{
    AgreementScreen, CollaborationList, CustomerPreparationScreen, ExceptionList, ExceptionRecord,
    ExecutiveEvidenceScreen, ExecutiveScreen, HttpServicePort, InboxList, InitialCountRecordScreen,
    InitialCountScreen, JobList, JobRecord, OrderCreateScreen, PartsPrerequisitesScreen,
    PartsSetupScreen, RequestScreen, ServiceHome, ServicePort, SupportRecord,
};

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
}

impl Screen {
    fn all() -> [Screen; 18] {
        [
            Screen::Home,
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
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "svc-home",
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
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Job(String),
    Exception(String),
    Support(String),
    InitialCount(String),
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
    if !path.starts_with("/service/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "service" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "service" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "job" => Entry::Link(Link::Job(id.to_owned())),
        "exception" => Entry::Link(Link::Exception(id.to_owned())),
        "support" => Entry::Link(Link::Support(id.to_owned())),
        "initial-count" => Entry::Link(Link::InitialCount(id.to_owned())),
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
        if let Some(route) = crate::select::setting("ERPX_SERVICE_ROUTE") {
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

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    ServiceHome(port.0, slug)
}

#[component]
fn JobsView(port: Port, slug: String) -> Element {
    JobList(port.0, slug)
}

#[component]
fn JobView(port: Port, slug: String, id: String) -> Element {
    JobRecord(port.0, slug, id)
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
pub fn ServiceStandalone() -> Element {
    let stand = crate::select::stand("SERVICE");
    let fallback = crate::select::context("SERVICE");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
        return rsx! {
            div { class: "svc-root",
                section { class: "svc-card", aria_label: "Service sign in required",
                    h2 { class: "svc-h2", "Sign in required" }
                    p { class: "svc-muted", "Sign in and choose a company workspace to open Service." }
                }
            }
        };
    };
    let mut http = HttpServicePort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn ServicePort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Job(_)) => Screen::Job,
        Entry::Link(Link::Exception(_)) => Screen::Exception,
        Entry::Link(Link::Support(_)) => Screen::Support,
        Entry::Link(Link::InitialCount(_)) => Screen::InitialCount,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_job = match &entry {
        Entry::Link(Link::Job(id)) => Some(id.clone()),
        _ => None,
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
    let mut screen = use_signal(|| linked_screen);
    let mut job_text = use_signal(|| linked_job.clone().unwrap_or_default());
    let mut job_id = use_signal(|| linked_job.clone());
    let mut exc_text = use_signal(|| linked_exc.clone().unwrap_or_default());
    let mut exc_id = use_signal(|| linked_exc.clone());
    let mut sup_text = use_signal(|| linked_sup.clone().unwrap_or_default());
    let mut sup_id = use_signal(|| linked_sup.clone());
    let mut init_text = use_signal(|| linked_init.clone().unwrap_or_default());
    let mut init_id = use_signal(|| linked_init.clone());
    let active = *screen.read();
    let job_value = job_text.read().clone();
    let open_job = job_id.read().clone();
    let exc_value = exc_text.read().clone();
    let open_exc = exc_id.read().clone();
    let sup_value = sup_text.read().clone();
    let open_sup = sup_id.read().clone();
    let init_value = init_text.read().clone();
    let open_init = init_id.read().clone();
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
            div { key: "{Screen::Home.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Jobs => rsx! {
            div { key: "{Screen::Jobs.key()}",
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
                                }
                            },
                            "Open job"
                        }
                    }
                }
            }
            if let Some(id) = &open_job {
                div { key: "svc-job-{id}",
                    JobView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Exceptions => rsx! {
            div { key: "{Screen::Exceptions.key()}",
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
                                }
                            },
                            "Open exception"
                        }
                    }
                }
            }
            if let Some(id) = &open_exc {
                div { key: "svc-exception-{id}",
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
                                }
                            },
                            "Open support case"
                        }
                    }
                }
            }
            if let Some(id) = &open_sup {
                div { key: "svc-support-{id}",
                    SupportView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Collaboration => rsx! {
            div { key: "{Screen::Collaboration.key()}",
                CollaborationView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Evidence => rsx! {
            div { key: "{Screen::Evidence.key()}",
                EvidenceView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reports => rsx! {
            div { key: "{Screen::Reports.key()}",
                ReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PartsPrerequisites => rsx! {
            div { key: "{Screen::PartsPrerequisites.key()}",
                PartsPrerequisitesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Customers => rsx! {
            div { key: "{Screen::Customers.key()}",
                CustomersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Request => rsx! {
            div { key: "{Screen::Request.key()}",
                RequestView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Order => rsx! {
            div { key: "{Screen::Order.key()}",
                OrderView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Agreements => rsx! {
            div { key: "{Screen::Agreements.key()}",
                AgreementsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PartsSetup => rsx! {
            div { key: "{Screen::PartsSetup.key()}",
                PartsSetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::InitialCounts => rsx! {
            div { key: "{Screen::InitialCounts.key()}",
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
                                }
                            },
                            "Open initial count"
                        }
                    }
                }
            }
            if let Some(id) = &open_init {
                div { key: "svc-initial-count-{id}",
                    InitialCountView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Inbox => rsx! {
            div { key: "{Screen::Inbox.key()}",
                InboxView { port: view.clone(), slug: slug.clone() }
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
    use super::{Entry, Gate, Link, Screen, clean_id, entry_for, gate, id_ok};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 18);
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
            Entry::Link(Link::Job("job-1".to_owned()))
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
            Entry::Link(Link::Job("job-1".to_owned()))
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
    fn standalone_mount_bootstraps_and_gates_before_any_service_fetch() {
        let source = include_str!("service.rs");
        let start = source.find("pub fn ServiceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpServicePort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }
}
