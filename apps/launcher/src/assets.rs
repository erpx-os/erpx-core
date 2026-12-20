use std::sync::Arc;

use dioxus::prelude::*;
use erpx_assets_product_ui::{
    AssetList, AssetRecord, AssetsHome, AssetsPort, FinancialList, FinancialRecord,
    HttpAssetsPort, PlanList, PlanRecord, WorkList, WorkRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn AssetsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Assets,
    Asset,
    Work,
    WorkItem,
    Plans,
    Plan,
    Financial,
    FinancialAsset,
}

impl Screen {
    fn all() -> [Screen; 9] {
        [
            Screen::Home,
            Screen::Assets,
            Screen::Asset,
            Screen::Work,
            Screen::WorkItem,
            Screen::Plans,
            Screen::Plan,
            Screen::Financial,
            Screen::FinancialAsset,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "ast-home",
            Screen::Assets => "ast-assets",
            Screen::Asset => "ast-asset",
            Screen::Work => "ast-work",
            Screen::WorkItem => "ast-work-item",
            Screen::Plans => "ast-plans",
            Screen::Plan => "ast-plan",
            Screen::Financial => "ast-financial",
            Screen::FinancialAsset => "ast-financial-asset",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Assets => "Assets",
            Screen::Asset => "Asset",
            Screen::Work => "Work",
            Screen::WorkItem => "Work record",
            Screen::Plans => "Plans",
            Screen::Plan => "Plan",
            Screen::Financial => "Financial assets",
            Screen::FinancialAsset => "Financial asset",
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Asset(String),
    Work(String),
    Plan(String),
    FinancialAsset(String),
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
    if !path.starts_with("/assets/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "assets" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "assets" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "asset" => Entry::Link(Link::Asset(id.to_owned())),
        "work" => Entry::Link(Link::Work(id.to_owned())),
        "plan" => Entry::Link(Link::Plan(id.to_owned())),
        "financial-asset" => Entry::Link(Link::FinancialAsset(id.to_owned())),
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
        if let Some(route) = crate::select::setting("ERPX_ASSETS_ROUTE") {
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

fn stamp(context: erpx_client::Context) -> erpx_client::Context {
    context.with_module("assets").with_destination("assets")
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_ASSETS_ASSET_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/assets/{slug}/asset/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_ASSETS_WORK_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/assets/{slug}/work/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_ASSETS_PLAN_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/assets/{slug}/plan/{id}"));
    }
    crate::select::setting("ERPX_ASSETS_FINANCIAL_ASSET_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/assets/{slug}/financial-asset/{id}"))
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "ast-root",
            section { class: "ast-card", aria_label: "{title}",
                h2 { class: "ast-h2", "{title}" }
                input {
                    class: "ast-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} number or ID",
                    aria_label: "{title} number or ID",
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
                    class: "ast-btn ast-btn-ghost",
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
    AssetsHome(port.0, slug)
}

#[component]
fn AssetsView(port: Port, slug: String) -> Element {
    AssetList(port.0, slug)
}

#[component]
fn AssetView(port: Port, slug: String, id: String) -> Element {
    AssetRecord(port.0, slug, id)
}

#[component]
fn WorkView(port: Port, slug: String) -> Element {
    WorkList(port.0, slug)
}

#[component]
fn WorkItemView(port: Port, slug: String, id: String) -> Element {
    WorkRecord(port.0, slug, id)
}

#[component]
fn PlansView(port: Port, slug: String) -> Element {
    PlanList(port.0, slug)
}

#[component]
fn PlanView(port: Port, slug: String, id: String) -> Element {
    PlanRecord(port.0, slug, id)
}

#[component]
fn FinancialView(port: Port, slug: String) -> Element {
    FinancialList(port.0, slug)
}

#[component]
fn FinancialAssetView(port: Port, slug: String, id: String) -> Element {
    FinancialRecord(port.0, slug, id)
}

#[component]
pub fn AssetsStandalone() -> Element {
    let stand = crate::select::stand("ASSETS");
    let fallback = crate::select::context("ASSETS");
    let held = use_signal(|| live_context(&stand.base, &stand.slug, &stand.headers, fallback));
    let (held_context, held_user) = held.read().clone();
    let Gate::Open(context) = gate(held_context) else {
        return rsx! {
            div { class: "ast-root",
                section { class: "ast-card", aria_label: "Assets sign in required",
                    h2 { class: "ast-h2", "Sign in required" }
                    p { class: "ast-muted", "Sign in and choose a company workspace to open Assets." }
                }
            }
        };
    };
    let mut http = HttpAssetsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(stamp(context));
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn AssetsPort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Asset(_)) => Screen::Asset,
        Entry::Link(Link::Work(_)) => Screen::WorkItem,
        Entry::Link(Link::Plan(_)) => Screen::Plan,
        Entry::Link(Link::FinancialAsset(_)) => Screen::FinancialAsset,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_asset = match &entry {
        Entry::Link(Link::Asset(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_work = match &entry {
        Entry::Link(Link::Work(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_plan = match &entry {
        Entry::Link(Link::Plan(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_financial = match &entry {
        Entry::Link(Link::FinancialAsset(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let asset_text = use_signal(|| linked_asset.clone().unwrap_or_default());
    let asset_id = use_signal(|| linked_asset.clone());
    let work_text = use_signal(|| linked_work.clone().unwrap_or_default());
    let work_id = use_signal(|| linked_work.clone());
    let plan_text = use_signal(|| linked_plan.clone().unwrap_or_default());
    let plan_id = use_signal(|| linked_plan.clone());
    let financial_text = use_signal(|| linked_financial.clone().unwrap_or_default());
    let financial_id = use_signal(|| linked_financial.clone());
    let active = *screen.read();
    let open_asset = asset_id.read().clone();
    let open_work = work_id.read().clone();
    let open_plan = plan_id.read().clone();
    let open_financial = financial_id.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "ast-root",
                section { class: "ast-card", aria_label: "Asset record link unavailable",
                    h2 { class: "ast-h2", "Record link unavailable" }
                    p { class: "ast-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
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
        Screen::Assets => rsx! {
            div { key: "{Screen::Assets.key()}",
                AssetsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Asset => rsx! {
            { lookup("Asset", "Open asset", asset_text, asset_id) }
            if let Some(id) = &open_asset {
                div { key: "ast-asset-{id}",
                    AssetView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Work => rsx! {
            div { key: "{Screen::Work.key()}",
                WorkView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::WorkItem => rsx! {
            { lookup("Work record", "Open work", work_text, work_id) }
            if let Some(id) = &open_work {
                div { key: "ast-work-item-{id}",
                    WorkItemView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Plans => rsx! {
            div { key: "{Screen::Plans.key()}",
                PlansView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Plan => rsx! {
            { lookup("Preventive plan", "Open plan", plan_text, plan_id) }
            if let Some(id) = &open_plan {
                div { key: "ast-plan-{id}",
                    PlanView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Financial => rsx! {
            div { key: "{Screen::Financial.key()}",
                FinancialView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::FinancialAsset => rsx! {
            { lookup("Financial asset", "Open financial asset", financial_text, financial_id) }
            if let Some(id) = &open_financial {
                div { key: "ast-financial-asset-{id}",
                    FinancialAssetView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
    };
    rsx! {
        nav { class: "ast-chips", aria_label: "Asset screens",
            for tabbed in Screen::all() {
                button {
                    key: "{tabbed.key()}",
                    class: if tabbed == active { "ast-chip ast-chip-on" } else { "ast-chip" },
                    type: "button",
                    aria_pressed: if tabbed == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tabbed),
                    "{tabbed.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Gate, Link, Screen, clean_id, entry_for, gate, id_ok, stamp};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 9);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("asset-1"));
        assert!(id_ok("  asset-1  "));
        assert!(id_ok("work:2026.01_1"));
        assert!(id_ok(&"x".repeat(180)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("asset\n1"));
        assert!(!id_ok("asset 1"));
        assert!(!id_ok("asset/1"));
        assert!(!id_ok(&"x".repeat(181)));
        assert_eq!(clean_id("  asset-1  ").as_deref(), Some("asset-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("asset 1"), None);
        assert_eq!(clean_id(&"x".repeat(181)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/assets/acme/asset/asset-1".to_owned())),
            Entry::Link(Link::Asset("asset-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/assets/acme/work/work-1".to_owned())),
            Entry::Link(Link::Work("work-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/assets/acme/plan/plan-1".to_owned())),
            Entry::Link(Link::Plan("plan-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/assets/acme/financial-asset/financial-1".to_owned())
            ),
            Entry::Link(Link::FinancialAsset("financial-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/assets/acme/asset/asset-1?tab=parts".to_owned())
            ),
            Entry::Link(Link::Asset("asset-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/assets/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/assets/other/asset/asset-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/assets/acme/asset/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/assets/acme/asset".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/assets/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/assets//acme/asset/asset-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/assets/acme/asset/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/assets/acme/work/{}", "x".repeat(181)))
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
        let stamped = stamp(open);
        assert_eq!(stamped.module(), Some("assets"));
        assert_eq!(stamped.destination(), Some("assets"));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_assets_fetch() {
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpAssetsPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(stamp(context))"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }
}
