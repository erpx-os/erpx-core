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

fn ready(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().count() <= 100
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
                            let query = text.read().trim().to_owned();
                            if ready(&query) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "ast-btn ast-btn-ghost",
                    type: "button",
                    disabled: !ready(&value),
                    onclick: move |_| {
                        let query = text.read().trim().to_owned();
                        if ready(&query) {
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
    let mut http = HttpAssetsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    let context = crate::select::context("ASSETS")
        .map(|context| context.with_module("assets").with_destination("assets"));
    if let Some(context) = context {
        http = http.with_context(context);
    }
    let port: Arc<dyn AssetsPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let asset_text = use_signal(String::new);
    let asset_id = use_signal(|| None::<String>);
    let work_text = use_signal(String::new);
    let work_id = use_signal(|| None::<String>);
    let plan_text = use_signal(String::new);
    let plan_id = use_signal(|| None::<String>);
    let financial_text = use_signal(String::new);
    let financial_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_asset = asset_id.read().clone();
    let open_work = work_id.read().clone();
    let open_plan = plan_id.read().clone();
    let open_financial = financial_id.read().clone();
    let view = Port(port.clone());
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
    use super::{Screen, ready};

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
    fn lookup_ready_needs_short_nonblank_text() {
        assert!(ready("asset-1"));
        assert!(ready("  asset-1  "));
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(!ready(&"x".repeat(101)));
    }
}
