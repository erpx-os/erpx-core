use std::sync::Arc;

use dioxus::prelude::*;
use erpx_manufacturing_product_ui::{
    Access, ExistingPostingSetup, HttpManufacturingPort, InitialStockRecord, InitialStockSettings,
    ManufacturingHome, ManufacturingPort, ManufacturingSettings, OrderList, OrderPanel, OrderRecord,
    PostingPreparation, PostingSettings, ResourceList, ScenarioList, ScenarioRecord, SpecList,
    SpecRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn ManufacturingPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Specs,
    Spec,
    Scenarios,
    Scenario,
    Order,
    Orders,
    OrderList,
    Resources,
    Settings,
    PostingSettings,
    PostingPreparation,
    ExistingPostingSetup,
    InitialStock,
    InitialStockRecord,
}

impl Screen {
    fn all() -> [Screen; 15] {
        [
            Screen::Home,
            Screen::Specs,
            Screen::Spec,
            Screen::Scenarios,
            Screen::Scenario,
            Screen::Order,
            Screen::Orders,
            Screen::OrderList,
            Screen::Resources,
            Screen::Settings,
            Screen::PostingSettings,
            Screen::PostingPreparation,
            Screen::ExistingPostingSetup,
            Screen::InitialStock,
            Screen::InitialStockRecord,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "mfg-home",
            Screen::Specs => "mfg-specs",
            Screen::Spec => "mfg-spec",
            Screen::Scenarios => "mfg-scenarios",
            Screen::Scenario => "mfg-scenario",
            Screen::Order => "mfg-order",
            Screen::Orders => "mfg-orders",
            Screen::OrderList => "mfg-order-list",
            Screen::Resources => "mfg-resources",
            Screen::Settings => "mfg-settings",
            Screen::PostingSettings => "mfg-posting-settings",
            Screen::PostingPreparation => "mfg-posting-preparation",
            Screen::ExistingPostingSetup => "mfg-existing-posting-setup",
            Screen::InitialStock => "mfg-initial-stock",
            Screen::InitialStockRecord => "mfg-initial-stock-record",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Specs => "Specifications",
            Screen::Spec => "Specification",
            Screen::Scenarios => "Scenarios",
            Screen::Scenario => "Scenario",
            Screen::Order => "Work order",
            Screen::Orders => "Work orders",
            Screen::OrderList => "Work order list",
            Screen::Resources => "Resources",
            Screen::Settings => "Settings",
            Screen::PostingSettings => "Posting settings",
            Screen::PostingPreparation => "Posting preparation",
            Screen::ExistingPostingSetup => "Existing posting setup",
            Screen::InitialStock => "Initial stock settings",
            Screen::InitialStockRecord => "Initial stock count",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.len() <= 180
        && !text.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Spec(String),
    Scenario(String),
    Order(String),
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
    if !path.starts_with("/manufacturing/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "manufacturing" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "manufacturing" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "spec" => Entry::Link(Link::Spec(id.to_owned())),
        "scenario" => Entry::Link(Link::Scenario(id.to_owned())),
        "order" => Entry::Link(Link::Order(id.to_owned())),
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
        if let Some(route) = crate::select::setting("ERPX_MANUFACTURING_ROUTE") {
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

fn return_to() -> Option<String> {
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
        None
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_MANUFACTURING_SPEC_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/manufacturing/{slug}/spec/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_MANUFACTURING_SCENARIO_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/manufacturing/{slug}/scenario/{id}"));
    }
    crate::select::setting("ERPX_MANUFACTURING_ORDER_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/manufacturing/{slug}/order/{id}"))
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "mfg-root",
            section { class: "mfg-card", aria_label: "{title}",
                h2 { class: "mfg-h2", "{title}" }
                input {
                    class: "mfg-input",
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
                    class: "mfg-btn mfg-btn-ghost",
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
    ManufacturingHome(port.0, slug)
}

#[component]
fn SpecsView(port: Port, slug: String) -> Element {
    SpecList(port.0, slug)
}

#[component]
fn SpecView(port: Port, slug: String, id: String) -> Element {
    SpecRecord(port.0, slug, id)
}

#[component]
fn ScenariosView(port: Port, slug: String) -> Element {
    ScenarioList(port.0, slug)
}

#[component]
fn ScenarioView(port: Port, slug: String, id: String) -> Element {
    ScenarioRecord(port.0, slug, id)
}

#[component]
fn OrderView(port: Port, slug: String, id: String) -> Element {
    OrderRecord(port.0, slug, id)
}

#[component]
fn OrdersView(port: Port) -> Element {
    OrderPanel(port.0, None, None, true, Access::none())
}

#[component]
fn OrderListView(port: Port, slug: String) -> Element {
    OrderList(port.0, slug)
}

#[component]
fn ResourcesView(port: Port, slug: String) -> Element {
    ResourceList(port.0, slug)
}

#[component]
fn SettingsView(port: Port, slug: String) -> Element {
    ManufacturingSettings(port.0, slug)
}

#[component]
fn PostingSettingsView(port: Port, slug: String) -> Element {
    PostingSettings(port.0, slug)
}

#[component]
fn PostingPreparationView(port: Port, slug: String) -> Element {
    PostingPreparation(port.0, slug)
}

#[component]
fn ExistingPostingSetupView(port: Port, slug: String) -> Element {
    ExistingPostingSetup(port.0, slug)
}

#[component]
fn InitialStockView(port: Port, slug: String) -> Element {
    InitialStockSettings(port.0, slug)
}

#[component]
fn InitialStockRecordView(port: Port, slug: String, id: String) -> Element {
    InitialStockRecord(port.0, slug, id)
}

#[component]
pub fn ManufacturingStandalone() -> Element {
    let stand = crate::select::stand("MANUFACTURING");
    let fallback = crate::select::context("MANUFACTURING");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
        let front = crate::select::account_origin()
            .and_then(|origin| erpx_ui::live_front_access(&origin));
        return match front {
            Some(port) => rsx! {
                div { class: "mfg-root",
                    erpx_ui::Login {
                        port: port,
                        next: return_to(),
                        forgot_href: None,
                        verify_href: None,
                        session_expired: None,
                    }
                }
            },
            None => rsx! {
                div { class: "mfg-root",
                    section { class: "mfg-card", aria_label: "Manufacturing sign in required",
                        h2 { class: "mfg-h2", "Sign in required" }
                        p { class: "mfg-muted", "Sign in and choose a company workspace to open Manufacturing." }
                    }
                }
            },
        };
    };
    let mut http = HttpManufacturingPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn ManufacturingPort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Spec(_)) => Screen::Spec,
        Entry::Link(Link::Scenario(_)) => Screen::Scenario,
        Entry::Link(Link::Order(_)) => Screen::Order,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_spec = match &entry {
        Entry::Link(Link::Spec(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_scenario = match &entry {
        Entry::Link(Link::Scenario(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_order = match &entry {
        Entry::Link(Link::Order(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut spec_text = use_signal(|| linked_spec.clone().unwrap_or_default());
    let mut spec_id = use_signal(|| linked_spec.clone());
    let mut scenario_text = use_signal(|| linked_scenario.clone().unwrap_or_default());
    let mut scenario_id = use_signal(|| linked_scenario.clone());
    let mut order_text = use_signal(|| linked_order.clone().unwrap_or_default());
    let mut order_id = use_signal(|| linked_order.clone());
    let mut stock_text = use_signal(String::new);
    let mut stock_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_spec = spec_id.read().clone();
    let open_scenario = scenario_id.read().clone();
    let open_order = order_id.read().clone();
    let open_stock = stock_id.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "mfg-root",
                section { class: "mfg-card", aria_label: "Manufacturing record link unavailable",
                    h2 { class: "mfg-h2", "Record link unavailable" }
                    p { class: "mfg-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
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
        Screen::Specs => rsx! {
            div { key: "{active.key()}",
                SpecsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Spec => rsx! {
            { lookup("Specification", "Open specification", spec_text, spec_id) }
            if let Some(id) = &open_spec {
                div { key: "mfg-spec-{id}",
                    SpecView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Scenarios => rsx! {
            div { key: "{active.key()}",
                ScenariosView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Scenario => rsx! {
            { lookup("Scenario", "Open scenario", scenario_text, scenario_id) }
            if let Some(id) = &open_scenario {
                div { key: "mfg-scenario-{id}",
                    ScenarioView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Order => rsx! {
            { lookup("Work order", "Open work order", order_text, order_id) }
            if let Some(id) = &open_order {
                div { key: "mfg-order-{id}",
                    OrderView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Orders => rsx! {
            div { key: "{active.key()}",
                OrdersView { port: view.clone() }
            }
        },
        Screen::OrderList => rsx! {
            div { key: "{active.key()}",
                OrderListView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Resources => rsx! {
            div { key: "{active.key()}",
                ResourcesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settings => rsx! {
            div { key: "{active.key()}",
                SettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PostingSettings => rsx! {
            div { key: "{active.key()}",
                PostingSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PostingPreparation => rsx! {
            div { key: "{active.key()}",
                PostingPreparationView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ExistingPostingSetup => rsx! {
            div { key: "{active.key()}",
                ExistingPostingSetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::InitialStock => rsx! {
            div { key: "{active.key()}",
                InitialStockView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::InitialStockRecord => rsx! {
            { lookup("Initial stock count", "Open initial stock count", stock_text, stock_id) }
            if let Some(id) = &open_stock {
                div { key: "mfg-initial-stock-record-{id}",
                    InitialStockRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
    };
    rsx! {
        nav { aria_label: "Manufacturing screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "mfg-btn" } else { "mfg-btn mfg-btn-ghost" },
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
        assert_eq!(all.len(), 15);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("spec1"));
        assert!(id_ok("  spec1  "));
        assert!(id_ok("ord:2026.01_1"));
        assert!(id_ok(&"x".repeat(180)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("spec\n1"));
        assert!(!id_ok("spec 1"));
        assert!(!id_ok(&"x".repeat(181)));
        assert_eq!(clean_id("  spec1  ").as_deref(), Some("spec1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("spec 1"), None);
        assert_eq!(clean_id(&"x".repeat(181)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/manufacturing/acme/spec/spec1".to_owned())),
            Entry::Link(Link::Spec("spec1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/scenario/scen1".to_owned())
            ),
            Entry::Link(Link::Scenario("scen1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/manufacturing/acme/order/ord1".to_owned())),
            Entry::Link(Link::Order("ord1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/order/ord1?tab=lines".to_owned())
            ),
            Entry::Link(Link::Order("ord1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/manufacturing/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/manufacturing/other/spec/spec1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/manufacturing/acme/spec/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/manufacturing/acme/spec".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/bogus/record1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing//acme/spec/spec1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/order/has space".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/manufacturing/acme/order/{}", "x".repeat(181)))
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
    fn standalone_mount_bootstraps_and_gates_before_any_manufacturing_fetch() {
        let source = include_str!("manufacturing.rs");
        let start = source.find("pub fn ManufacturingStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpManufacturingPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
        let login = mount.find("erpx_ui::Login").expect("login");
        assert!(gate_at < login && login < port);
        assert!(mount.contains("live_front_access"));
        assert!(mount.contains("account_origin()"));
        assert!(mount.contains("next: return_to()"));
    }

    #[test]
    fn return_path_accepts_manufacturing_paths_and_rejects_open_redirects() {
        assert!(erpx_ui::valid_return_path("/"));
        assert!(erpx_ui::valid_return_path("/manufacturing/acme"));
        assert!(erpx_ui::valid_return_path("/manufacturing/acme/spec/spec1"));
        assert!(erpx_ui::valid_return_path(
            "/manufacturing/acme/order/ord1?tab=lines"
        ));
        assert!(!erpx_ui::valid_return_path("https://evil.example/login"));
        assert!(!erpx_ui::valid_return_path("//evil.example/login"));
        assert!(!erpx_ui::valid_return_path("/\\evil.example"));
        assert!(!erpx_ui::valid_return_path("/%2f%2fevil.example"));
        assert!(!erpx_ui::valid_return_path("/%5cevil.example"));
        assert!(!erpx_ui::valid_return_path("relative/path"));
        assert!(!erpx_ui::valid_return_path("/has space"));
        assert!(!erpx_ui::valid_return_path(
            "/manufacturing/acme/order/has space"
        ));
    }
}
