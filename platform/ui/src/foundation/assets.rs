use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::{
    blocked_transport, client_transport, held_context, pct_decode, with_selector_header,
};

#[derive(Clone)]
pub(super) struct AssetPort(pub(super) Arc<dyn erpx_assets_product_ui::AssetsPort>);

impl PartialEq for AssetPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_assets_port(
    held: Option<erpx_client::Context>,
    user_id: Option<String>,
) -> AssetPort {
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
    let mut http = erpx_assets_product_ui::HttpAssetsPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    if let Some(user_id) = user_id {
        http = http.with_context_user(user_id);
    }
    AssetPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AssetsScreen {
    Home,
    Assets,
    Asset,
    WorkOrders,
    WorkOrder,
    Plans,
    Plan,
    FinancialAssets,
    FinancialAsset,
    App,
}

pub(super) fn assets_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn assets_id_trims_and_rejects_empty() {
    assert_eq!(assets_id("  a1  "), Some("a1".to_owned()));
    assert_eq!(assets_id(""), None);
    assert_eq!(assets_id("   "), None);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum AssetsLink {
    Asset(String),
    WorkOrder(String),
    Plan(String),
    FinancialAsset(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum AssetsEntry {
    Nav,
    Tab(AssetsScreen),
    Link(AssetsLink),
    Unavailable,
}

pub(super) fn assets_clean_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (!decoded.is_empty()
        && decoded.trim() == decoded
        && decoded != "."
        && decoded != ".."
        && decoded.chars().count() <= 180
        && decoded
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')))
    .then(|| decoded)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn assets_slug_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 180
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub(super) fn assets_record_entry(kind: &str, raw_id: &str, section: Option<&str>) -> AssetsEntry {
    let Some(id) = assets_clean_id(raw_id) else {
        return AssetsEntry::Unavailable;
    };
    let (record_kind, link) = match kind {
        "register" => ("asset", AssetsLink::Asset(id)),
        "maintenance" => ("maintenance", AssetsLink::WorkOrder(id)),
        "plans" => ("maintenance_plan", AssetsLink::Plan(id)),
        "accounting" => ("", AssetsLink::FinancialAsset(id)),
        _ => return AssetsEntry::Unavailable,
    };
    if let Some(section) = section {
        if erpx_assets_product_ui::record_section(record_kind, Some(section)).is_none() {
            return AssetsEntry::Unavailable;
        }
    }
    AssetsEntry::Link(link)
}

pub(super) fn assets_tail_entry(tail: &[&str]) -> AssetsEntry {
    match tail {
        [] => AssetsEntry::Nav,
        ["register"] => AssetsEntry::Tab(AssetsScreen::Assets),
        ["maintenance"] => AssetsEntry::Tab(AssetsScreen::WorkOrders),
        ["plans"] => AssetsEntry::Tab(AssetsScreen::Plans),
        ["accounting"] => AssetsEntry::Tab(AssetsScreen::FinancialAssets),
        [kind, id] => assets_record_entry(kind, id, None),
        [kind, id, section] => assets_record_entry(kind, id, Some(section)),
        _ => AssetsEntry::Unavailable,
    }
}

pub(super) fn assets_entry(slug: &str, raw: Option<String>) -> AssetsEntry {
    let Some(raw) = raw else {
        return AssetsEntry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let mut parts: Vec<&str> = path.split('/').collect();
    if matches!(parts.get(1), Some(&"dom") | Some(&"blitz")) && parts.get(2) == Some(&"assets") {
        parts.remove(1);
    }
    let (scope, path) = match parts.as_slice() {
        ["", "holdings", owner, rest @ ..] => (Some(*owner), rest),
        ["", rest @ ..] => (None, rest),
        _ => return AssetsEntry::Nav,
    };
    let slot = path.strip_prefix(&["@record"]);
    let path = slot.unwrap_or(path);
    let (kind, tail) = match path {
        ["services", "assets", rest @ ..] => (None, rest),
        ["maintenance", "plans", rest @ ..] => (Some("plans"), rest),
        ["maintenance", rest @ ..] => (Some("maintenance"), rest),
        ["assets", "maintenance", rest @ ..] if scope.is_none() && rest.is_empty() => {
            (Some("maintenance"), rest)
        }
        ["assets", "maintenance", ..] if scope.is_none() => {
            return AssetsEntry::Unavailable;
        }
        ["assets", "accounting", ..] if scope.is_none() && path.len() > 3 => {
            return AssetsEntry::Unavailable;
        }
        ["assets", "accounting", rest @ ..] if scope.is_none() => (Some("accounting"), rest),
        ["assets", rest @ ..] => (Some("register"), rest),
        _ => return AssetsEntry::Nav,
    };
    if slug.is_empty() || scope.is_some_and(|owner| owner != slug) {
        return AssetsEntry::Unavailable;
    }
    let canonical = if slot.is_some() {
        raw.replacen("/@record/", "/", 1)
    } else {
        raw.clone()
    };
    let Some(decoded) = pct_decode(&canonical) else {
        return AssetsEntry::Unavailable;
    };
    if !crate::front_access::valid_return_path(&raw) || !crate::safe_nav_href(&decoded) {
        return AssetsEntry::Unavailable;
    }
    let entry = if let Some(kind) = kind {
        let mut canonical = vec![kind];
        canonical.extend_from_slice(tail);
        assets_tail_entry(&canonical)
    } else {
        assets_tail_entry(tail)
    };
    if slot.is_some() && !matches!(entry, AssetsEntry::Link(_)) {
        return AssetsEntry::Unavailable;
    }
    entry
}

pub(super) fn assets_register_query(entry: &AssetsEntry, raw: Option<&str>) -> String {
    if !matches!(
        entry,
        AssetsEntry::Tab(AssetsScreen::Assets) | AssetsEntry::Link(AssetsLink::Asset(_))
    ) {
        return String::new();
    }
    raw.and_then(|raw| {
        raw.split('#')
            .next()
            .and_then(|raw| raw.split_once('?'))
            .map(|(_, query)| query.to_owned())
    })
    .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn assets_synthesized_route(slug: &str) -> Option<String> {
    if !assets_slug_ok(slug) {
        return None;
    }
    if let Some(id) = setting("ERPX_ASSETS_ASSET_ID").and_then(|value| assets_clean_id(&value)) {
        return Some(format!("/holdings/{slug}/services/assets/register/{id}"));
    }
    if let Some(id) = setting("ERPX_ASSETS_WORK_ID").and_then(|value| assets_clean_id(&value)) {
        return Some(format!("/holdings/{slug}/services/assets/maintenance/{id}"));
    }
    if let Some(id) = setting("ERPX_ASSETS_PLAN_ID").and_then(|value| assets_clean_id(&value)) {
        return Some(format!("/holdings/{slug}/services/assets/plans/{id}"));
    }
    setting("ERPX_ASSETS_FINANCIAL_ID")
        .and_then(|value| assets_clean_id(&value))
        .map(|id| format!("/holdings/{slug}/services/assets/accounting/{id}"))
}

pub(super) fn assets_raw_route(slug: &str) -> Option<String> {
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
        if let Some(route) = setting("ERPX_ASSETS_ROUTE") {
            return Some(route);
        }
        assets_synthesized_route(slug)
    }
}

#[cfg(test)]
#[test]
fn assets_clean_id_decodes_encoded_ids_and_rejects_unsafe_text() {
    assert_eq!(assets_clean_id("a1"), Some("a1".to_owned()));
    assert_eq!(assets_clean_id("ast%3A1%2E2"), Some("ast:1.2".to_owned()));
    assert_eq!(assets_clean_id(""), None);
    assert_eq!(assets_clean_id(".."), None);
    assert_eq!(assets_clean_id("%2e%2e"), None);
    assert_eq!(assets_clean_id("a%2f1"), None);
    assert_eq!(assets_clean_id("a%252e%252e"), None);
    assert_eq!(assets_clean_id("a 1"), None);
    assert_eq!(assets_clean_id("a%201"), None);
    assert_eq!(assets_clean_id(&"x".repeat(181)), None);
    assert!(assets_clean_id(&"x".repeat(180)).is_some());
}

#[cfg(test)]
#[test]
fn assets_entry_opens_typed_records_and_tabs_in_the_matching_holding() {
    assert_eq!(assets_entry("acme", None), AssetsEntry::Nav);
    assert_eq!(assets_entry("acme", Some("/".to_owned())), AssetsEntry::Nav);
    assert_eq!(assets_entry("acme", Some("/nowhere".to_owned())), AssetsEntry::Nav);
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets".to_owned())),
        AssetsEntry::Nav
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/finance/journals".to_owned())),
        AssetsEntry::Nav
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register".to_owned())),
        AssetsEntry::Tab(AssetsScreen::Assets)
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/maintenance".to_owned())),
        AssetsEntry::Tab(AssetsScreen::WorkOrders)
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/plans".to_owned())),
        AssetsEntry::Tab(AssetsScreen::Plans)
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/accounting".to_owned())),
        AssetsEntry::Tab(AssetsScreen::FinancialAssets)
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/a1".to_owned())),
        AssetsEntry::Link(AssetsLink::Asset("a1".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/a1?tab=pay".to_owned())),
        AssetsEntry::Link(AssetsLink::Asset("a1".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/a1/overview".to_owned())),
        AssetsEntry::Link(AssetsLink::Asset("a1".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/ast%3A1%2E2".to_owned())),
        AssetsEntry::Link(AssetsLink::Asset("ast:1.2".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/ast%3A1%2E2?tab=pay".to_owned())),
        AssetsEntry::Link(AssetsLink::Asset("ast:1.2".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/maintenance/w1".to_owned())),
        AssetsEntry::Link(AssetsLink::WorkOrder("w1".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/plans/p1/overview".to_owned())),
        AssetsEntry::Link(AssetsLink::Plan("p1".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/accounting/f1".to_owned())),
        AssetsEntry::Link(AssetsLink::FinancialAsset("f1".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/services/assets/register/a1".to_owned())),
        AssetsEntry::Link(AssetsLink::Asset("a1".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/maintenance".to_owned())),
        AssetsEntry::Tab(AssetsScreen::WorkOrders)
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/maintenance?companyId=co-acme".to_owned())),
        AssetsEntry::Tab(AssetsScreen::WorkOrders)
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/assets/maintenance".to_owned())),
        AssetsEntry::Link(AssetsLink::Asset("maintenance".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/accounting".to_owned())),
        AssetsEntry::Tab(AssetsScreen::FinancialAssets)
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/accounting?companyId=co-acme".to_owned())),
        AssetsEntry::Tab(AssetsScreen::FinancialAssets)
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/accounting/fin-1".to_owned())),
        AssetsEntry::Link(AssetsLink::FinancialAsset("fin-1".to_owned()))
    );
    assert_eq!(
        assets_entry("acme", Some("/dom/assets/maintenance".to_owned())),
        AssetsEntry::Tab(AssetsScreen::WorkOrders)
    );
    assert_eq!(
        assets_entry("acme", Some("/blitz/assets/accounting/fin-1".to_owned())),
        AssetsEntry::Link(AssetsLink::FinancialAsset("fin-1".to_owned()))
    );
}

#[cfg(test)]
#[test]
fn assets_register_query_carries_filters_only_for_register_selection() {
    let raw = "/holdings/acme/services/assets/register?q=pump&unit=dept-1#frag";
    assert_eq!(
        assets_register_query(&AssetsEntry::Tab(AssetsScreen::Assets), Some(raw)),
        "q=pump&unit=dept-1"
    );
    assert_eq!(
        assets_register_query(
            &AssetsEntry::Link(AssetsLink::Asset("a1".to_owned())),
            Some("/holdings/acme/services/assets/register/a1?unit=dept-1")
        ),
        "unit=dept-1"
    );
    assert_eq!(
        assets_register_query(&AssetsEntry::Tab(AssetsScreen::WorkOrders), Some(raw)),
        ""
    );
    assert_eq!(
        assets_register_query(&AssetsEntry::Link(AssetsLink::WorkOrder("w1".to_owned())), Some(raw)),
        ""
    );
    assert_eq!(assets_register_query(&AssetsEntry::Nav, Some(raw)), "");
    assert_eq!(
        assets_register_query(&AssetsEntry::Tab(AssetsScreen::Assets), None),
        ""
    );
}

#[cfg(test)]
#[test]
fn assets_entry_fails_closed_on_unscoped_or_malformed_record_links() {
    assert_eq!(
        assets_entry("acme", Some("/holdings/other/services/assets/register/a1".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/other/services/assets/register".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register".to_owned())),
        AssetsEntry::Tab(AssetsScreen::Assets)
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/bogus/a1".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/has space".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/%2e%2e".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/ast%253A1".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/a%2f1".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/register/a1/history".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings/acme/services/assets/accounting/f1/overview".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry(
            "acme",
            Some(format!("/holdings/acme/services/assets/maintenance/{}", "x".repeat(181)))
        ),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/holdings//services/assets/register/a1".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("", Some("/assets/maintenance".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/@record/assets/maintenance".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/maintenance/w1".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/maintenance/".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/maintenance/overview".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/accounting/fin-1/overview".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("acme", Some("/assets/accounting/".to_owned())),
        AssetsEntry::Unavailable
    );
    assert_eq!(
        assets_entry("", Some("/assets/accounting".to_owned())),
        AssetsEntry::Unavailable
    );
}

#[component]
pub(super) fn AssetsHomeView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::AssetsHome(port.0, slug)
}

#[component]
pub(super) fn AssetListView(port: AssetPort, slug: String, query: String) -> Element {
    erpx_assets_product_ui::AssetListInitial(port.0, slug, query)
}

#[component]
pub(super) fn AssetRecordView(port: AssetPort, slug: String, id: String) -> Element {
    erpx_assets_product_ui::AssetRecord(port.0, slug, id)
}

#[component]
pub(super) fn WorkListView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::WorkList(port.0, slug)
}

#[component]
pub(super) fn PlanListView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::PlanList(port.0, slug)
}

#[component]
pub(super) fn FinancialListView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::FinancialList(port.0, slug)
}

#[component]
pub(super) fn FinancialRecordView(port: AssetPort, slug: String, id: String) -> Element {
    erpx_assets_product_ui::FinancialRecord(port.0, slug, id)
}

#[component]
pub(super) fn AssetsAppView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::AssetsStandalone(port.0, slug)
}

#[component]
pub(super) fn AssetWorkDrawer(port: AssetPort, slug: String, id: String) -> Element {
    erpx_assets_product_ui::WorkRecord(port.0, slug, id)
}

#[component]
pub(super) fn AssetPlanDrawer(port: AssetPort, slug: String, id: String) -> Element {
    erpx_assets_product_ui::PlanRecord(port.0, slug, id)
}

#[component]
pub(super) fn AssetsPanel(port: AssetPort, slug: String) -> Element {
    let raw = assets_raw_route(&slug);
    let entry = assets_entry(&slug, raw.clone());
    let query = assets_register_query(&entry, raw.as_deref());
    rsx! {
        AssetsView { port, slug, entry, query }
    }
}

#[component]
pub(super) fn AssetsView(port: AssetPort, slug: String, entry: AssetsEntry, query: String) -> Element {
    let linked_screen = match &entry {
        AssetsEntry::Link(AssetsLink::Asset(_)) => AssetsScreen::Assets,
        AssetsEntry::Link(AssetsLink::WorkOrder(_)) => AssetsScreen::WorkOrders,
        AssetsEntry::Link(AssetsLink::Plan(_)) => AssetsScreen::Plans,
        AssetsEntry::Link(AssetsLink::FinancialAsset(_)) => AssetsScreen::FinancialAsset,
        AssetsEntry::Tab(tab) => *tab,
        AssetsEntry::Nav | AssetsEntry::Unavailable => AssetsScreen::Home,
    };
    let linked_drawer = match &entry {
        AssetsEntry::Link(link) if linked_screen != AssetsScreen::FinancialAsset => Some(link.clone()),
        _ => None,
    };
    let mut drawer = use_signal(|| linked_drawer.clone());
    let linked_finance = match &entry {
        AssetsEntry::Link(AssetsLink::FinancialAsset(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut asset_text = use_signal(String::new);
    let mut asset_pick = use_signal(|| None::<String>);
    let mut work_text = use_signal(String::new);
    let mut work_pick = use_signal(|| None::<String>);
    let mut plan_text = use_signal(String::new);
    let mut plan_pick = use_signal(|| None::<String>);
    let mut finance_text = use_signal(|| linked_finance.clone().unwrap_or_default());
    let mut finance_pick = use_signal(|| linked_finance.clone());
    let mut seen_slug = use_signal(|| slug.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let slug_changed = *seen_slug.read() != slug;
    let entry_changed = *seen_entry.read() != entry;
    if slug_changed || entry_changed {
        seen_slug.set(slug.clone());
        seen_entry.set(entry.clone());
        screen.set(linked_screen);
        drawer.set(linked_drawer);
        asset_text.set(String::new());
        asset_pick.set(None);
        work_text.set(String::new());
        work_pick.set(None);
        plan_text.set(String::new());
        plan_pick.set(None);
        finance_text.set(linked_finance.clone().unwrap_or_default());
        finance_pick.set(linked_finance.clone());
    }
    if entry == AssetsEntry::Unavailable {
        return rsx! {
            section { class: "fx-card", aria_label: "Assets record link unavailable",
                h2 { class: "fx-h2", "Record link unavailable" }
                p { class: "fx-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
            }
        };
    }
    let now = *screen.read();
    let asset_value = asset_text.read().clone();
    let work_value = work_text.read().clone();
    let plan_value = plan_text.read().clone();
    let finance_value = finance_text.read().clone();
    let asset = asset_pick.read().clone();
    let work = work_pick.read().clone();
    let plan = plan_pick.read().clone();
    let finance = finance_pick.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Assets",
            nav { class: "fx-tiles", aria_label: "Assets screens",
                button {
                    class: if now == AssetsScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Home { "true" } else { "false" },
                    aria_label: "Open assets home",
                    onclick: move |_| screen.set(AssetsScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AssetsScreen::Assets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Assets { "true" } else { "false" },
                    aria_label: "Open assets",
                    onclick: move |_| screen.set(AssetsScreen::Assets),
                    span { class: "fx-tile-label", "Assets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AssetsScreen::Asset { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Asset { "true" } else { "false" },
                    aria_label: "Open asset",
                    onclick: move |_| screen.set(AssetsScreen::Asset),
                    span { class: "fx-tile-label", "Asset" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AssetsScreen::WorkOrders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::WorkOrders { "true" } else { "false" },
                    aria_label: "Open work orders",
                    onclick: move |_| screen.set(AssetsScreen::WorkOrders),
                    span { class: "fx-tile-label", "Work orders" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AssetsScreen::WorkOrder { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::WorkOrder { "true" } else { "false" },
                    aria_label: "Open work order",
                    onclick: move |_| screen.set(AssetsScreen::WorkOrder),
                    span { class: "fx-tile-label", "Work order" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AssetsScreen::Plans { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Plans { "true" } else { "false" },
                    aria_label: "Open preventive plans",
                    onclick: move |_| screen.set(AssetsScreen::Plans),
                    span { class: "fx-tile-label", "Preventive plans" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AssetsScreen::Plan { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Plan { "true" } else { "false" },
                    aria_label: "Open preventive plan",
                    onclick: move |_| screen.set(AssetsScreen::Plan),
                    span { class: "fx-tile-label", "Preventive plan" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AssetsScreen::FinancialAssets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::FinancialAssets { "true" } else { "false" },
                    aria_label: "Open financial assets",
                    onclick: move |_| screen.set(AssetsScreen::FinancialAssets),
                    span { class: "fx-tile-label", "Financial assets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AssetsScreen::FinancialAsset { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::FinancialAsset { "true" } else { "false" },
                    aria_label: "Open financial asset",
                    onclick: move |_| screen.set(AssetsScreen::FinancialAsset),
                    span { class: "fx-tile-label", "Financial asset" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AssetsScreen::App { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::App { "true" } else { "false" },
                    aria_label: "Open assets app",
                    onclick: move |_| screen.set(AssetsScreen::App),
                    span { class: "fx-tile-label", "Assets app" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                AssetsScreen::Home => rsx! {
                    AssetsHomeView { port: port.clone(), slug: slug.clone() }
                },
                AssetsScreen::Assets => rsx! {
                    AssetListView { port: port.clone(), slug: slug.clone(), query: query.clone() }
                },
                AssetsScreen::Asset => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{asset_value}",
                            placeholder: "Asset ID",
                            aria_label: "Asset ID",
                            oninput: move |evt| asset_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: assets_id(&asset_value).is_none(),
                            onclick: move |_| asset_pick.set(assets_id(&asset_text.read())),
                            "Open asset"
                        }
                    }
                    if let Some(id) = &asset {
                        div { key: "{id}",
                            AssetRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an asset ID to open the asset." }
                    }
                },
                AssetsScreen::WorkOrders => rsx! {
                    WorkListView { port: port.clone(), slug: slug.clone() }
                },
                AssetsScreen::WorkOrder => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{work_value}",
                            placeholder: "Work ID",
                            aria_label: "Work ID",
                            oninput: move |evt| work_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: assets_id(&work_value).is_none(),
                            onclick: move |_| work_pick.set(assets_id(&work_text.read())),
                            "Open work order"
                        }
                    }
                    if let Some(id) = &work {
                        div { key: "{id}",
                            {erpx_assets_product_ui::WorkRecord(port.0.clone(), slug.clone(), id.clone())}
                        }
                    } else {
                        p { class: "fx-muted", "Enter a work ID to open the work order." }
                    }
                },
                AssetsScreen::Plans => rsx! {
                    PlanListView { port: port.clone(), slug: slug.clone() }
                },
                AssetsScreen::Plan => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{plan_value}",
                            placeholder: "Plan ID",
                            aria_label: "Plan ID",
                            oninput: move |evt| plan_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: assets_id(&plan_value).is_none(),
                            onclick: move |_| plan_pick.set(assets_id(&plan_text.read())),
                            "Open preventive plan"
                        }
                    }
                    if let Some(id) = &plan {
                        div { key: "{id}",
                            {erpx_assets_product_ui::PlanRecord(port.0.clone(), slug.clone(), id.clone())}
                        }
                    } else {
                        p { class: "fx-muted", "Enter a plan ID to open the preventive plan." }
                    }
                },
                AssetsScreen::FinancialAssets => rsx! {
                    FinancialListView { port: port.clone(), slug: slug.clone() }
                },
                AssetsScreen::FinancialAsset => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{finance_value}",
                            placeholder: "Financial asset ID",
                            aria_label: "Financial asset ID",
                            oninput: move |evt| finance_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: assets_id(&finance_value).is_none(),
                            onclick: move |_| finance_pick.set(assets_id(&finance_text.read())),
                            "Open financial asset"
                        }
                    }
                    if let Some(id) = &finance {
                        div { key: "{id}",
                            FinancialRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a financial asset ID to open the financial asset." }
                    }
                },
                AssetsScreen::App => rsx! {
                    AssetsAppView { port: port.clone(), slug: slug.clone() }
                },
            }
            if let Some(link) = drawer.read().clone() {
                div { class: "fx-backdrop", onclick: move |_| drawer.set(None) }
                aside {
                    class: "fx-drawer", role: "dialog", aria_modal: "true",
                    aria_label: "Asset records", tabindex: "-1",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            event.stop_propagation();
                            drawer.set(None);
                        }
                    },
                    div { class: "fx-drawer-head",
                        button {
                            r#type: "button", autofocus: true, aria_label: "Close asset drawer",
                            onclick: move |_| drawer.set(None), "Close"
                        }
                    }
                    div { class: "fx-drawer-body", key: "{slug}-{link:?}",
                        match link {
                            AssetsLink::Asset(id) => rsx! { AssetRecordView { port: port.clone(), slug: slug.clone(), id } },
                            AssetsLink::WorkOrder(id) => rsx! { AssetWorkDrawer { port: port.clone(), slug: slug.clone(), id } },
                            AssetsLink::Plan(id) => rsx! { AssetPlanDrawer { port: port.clone(), slug: slug.clone(), id } },
                            AssetsLink::FinancialAsset(_) => rsx! {},
                        }
                    }
                }
            }
        }
    }
}
