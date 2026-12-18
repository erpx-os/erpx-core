use std::sync::Arc;

use dioxus::prelude::*;
use erpx_manufacturing_product_ui::{
    Access, HttpManufacturingPort, ManufacturingHome, ManufacturingPort, OrderPanel, OrderRecord,
    ScenarioList, ScenarioRecord, SpecList, SpecRecord,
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
}

impl Screen {
    fn all() -> [Screen; 7] {
        [
            Screen::Home,
            Screen::Specs,
            Screen::Spec,
            Screen::Scenarios,
            Screen::Scenario,
            Screen::Order,
            Screen::Orders,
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
        }
    }
}

fn ready(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= 180
        && !text.chars().any(|ch| ch.is_control() || ch.is_whitespace())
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
                            let query = text.read().trim().to_owned();
                            if ready(&query) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "mfg-btn mfg-btn-ghost",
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
fn OrdersView(port: Port, id: String) -> Element {
    OrderPanel(port.0, Some(id), None, false, Access::none())
}

#[component]
pub fn ManufacturingStandalone() -> Element {
    let stand = crate::select::stand("MANUFACTURING");
    let mut http = HttpManufacturingPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("MANUFACTURING") {
        http = http.with_context(context);
    }
    let port: Arc<dyn ManufacturingPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let spec_text = use_signal(String::new);
    let spec_id = use_signal(|| None::<String>);
    let scenario_text = use_signal(String::new);
    let scenario_id = use_signal(|| None::<String>);
    let order_text = use_signal(String::new);
    let order_id = use_signal(|| None::<String>);
    let orders_text = use_signal(String::new);
    let orders_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_spec = spec_id.read().clone();
    let open_scenario = scenario_id.read().clone();
    let open_order = order_id.read().clone();
    let open_orders = orders_id.read().clone();
    let view = Port(port.clone());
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
            { lookup("Work orders", "Open work orders", orders_text, orders_id) }
            if let Some(id) = &open_orders {
                div { key: "mfg-orders-{id}",
                    OrdersView { port: view.clone(), id: id.clone() }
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
    use super::{Screen, ready};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 7);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_ready_needs_short_nonblank_text() {
        assert!(ready("spec1"));
        assert!(ready("  spec1  "));
        assert!(ready(&"x".repeat(180)));
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(!ready(&"x".repeat(181)));
        assert!(!ready("spec 1"));
    }
}
