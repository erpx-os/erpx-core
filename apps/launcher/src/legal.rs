use std::sync::Arc;

use dioxus::prelude::*;
use erpx_legal_product_ui::{
    ContractList, ContractRecord, DeadlineList, HttpLegalPort, KINDS, KindCreate, KindList,
    KindRecord, LegalHome, LegalPort, MatterList, MatterRecord, RequestList, RequestRecord,
    checked_target, kind_title, valid_kind,
};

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
    Requests,
    Matters,
    Contracts,
    Kinds,
    Create,
    Record,
}

impl Screen {
    fn all() -> [Screen; 8] {
        [
            Screen::Home,
            Screen::Deadlines,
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Request(String),
    Matter(String),
    Contract(String),
    Kind(&'static str, String),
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
    if !path.starts_with("/legal/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "legal" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "legal" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if checked_target(id).as_deref() != Some(id) || id.chars().any(char::is_whitespace) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "request" => Entry::Link(Link::Request(id.to_owned())),
        "matter" => Entry::Link(Link::Matter(id.to_owned())),
        "contract" => Entry::Link(Link::Contract(id.to_owned())),
        kind if valid_kind(kind) => Entry::Link(Link::Kind(
            KINDS
                .iter()
                .copied()
                .find(|known| *known == kind)
                .unwrap_or("request"),
            id.to_owned(),
        )),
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
        if let Some(route) = crate::select::setting("ERPX_LEGAL_ROUTE") {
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
fn KindView(port: Port, slug: String, kind: &'static str, id: String) -> Element {
    KindRecord(port.0, slug, kind, id)
}

#[component]
pub fn LegalStandalone() -> Element {
    let stand = crate::select::stand("LEGAL");
    let fallback = crate::select::context("LEGAL");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
        return rsx! {
            div { class: "leg-root",
                section { class: "leg-card", aria_label: "Legal sign in required",
                    h2 { class: "leg-h2", "Sign in required" }
                    p { class: "leg-muted", "Sign in and choose a company workspace to open Legal." }
                }
            }
        };
    };
    let mut http = HttpLegalPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn LegalPort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_kind = match &entry {
        Entry::Link(Link::Request(_)) => "request",
        Entry::Link(Link::Matter(_)) => "matter",
        Entry::Link(Link::Contract(_)) => "contract",
        Entry::Link(Link::Kind(kind, _)) => *kind,
        Entry::Nav | Entry::Unavailable => "request",
    };
    let linked_id = match &entry {
        Entry::Link(Link::Request(id) | Link::Matter(id) | Link::Contract(id)) => Some(id.clone()),
        Entry::Link(Link::Kind(_, id)) => Some(id.clone()),
        Entry::Nav | Entry::Unavailable => None,
    };
    let linked_screen = if matches!(entry, Entry::Link(_)) {
        Screen::Record
    } else {
        Screen::Home
    };
    let mut screen = use_signal(|| linked_screen);
    let mut kind_pick = use_signal(|| "request");
    let mut record_kind = use_signal(|| linked_kind);
    let mut record_text = use_signal(|| linked_id.clone().unwrap_or_default());
    let mut record_id = use_signal(|| linked_id.clone());
    let active = *screen.read();
    let kind_now = *kind_pick.read();
    let record_kind_now = *record_kind.read();
    let record_value = record_text.read().clone();
    let open_record = record_id.read().clone();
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
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Deadlines => rsx! {
            div { key: "{active.key()}",
                DeadlinesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Requests => rsx! {
            div { key: "{active.key()}",
                RequestsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Matters => rsx! {
            div { key: "{active.key()}",
                MattersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Contracts => rsx! {
            div { key: "{active.key()}",
                ContractsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Kinds => rsx! {
            div { key: "{active.key()}",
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
            div { key: "legal-kind-{kind_now}",
                KindsView { port: view.clone(), slug: slug.clone(), kind: kind_now }
            }
            }
        },
        Screen::Create => rsx! {
            div { key: "{active.key()}",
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
            div { key: "legal-create-{kind_now}",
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
                                }
                            },
                            "Open record"
                        }
                    }
                }
            }
            if let Some(id) = &open_record {
                match record_kind_now {
                    "request" => rsx! {
                        div { key: "legal-record-request-{id}",
                            RequestView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                    "matter" => rsx! {
                        div { key: "legal-record-matter-{id}",
                            MatterView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                    "contract" => rsx! {
                        div { key: "legal-record-contract-{id}",
                            ContractView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    },
                    kind => rsx! {
                        div { key: "legal-record-{kind}-{id}",
                            KindView { port: view.clone(), slug: slug.clone(), kind, id: id.clone() }
                        }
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
    use super::{Entry, Gate, Link, Screen, clean_id, entry_for, gate, lookup_ready};
    use erpx_legal_product_ui::{HttpLegalPort, LegalError, LegalPort};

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
            entry_for("acme", Some("/legal/acme/request".to_owned())),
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
    fn standalone_mount_bootstraps_and_gates_before_any_legal_fetch() {
        let source = include_str!("legal.rs");
        let start = source.find("pub fn LegalStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLegalPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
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
        assert!(mount.contains("legal-create-{kind_now}"));
        assert!(
            mount.contains("CreateView { port: view.clone(), slug: slug.clone(), kind: kind_now }")
        );
        assert!(Screen::all().contains(&Screen::Create));
        assert_eq!(Screen::Create.key(), "legal-create");
        assert_eq!(Screen::Create.label(), "Create");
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
}
