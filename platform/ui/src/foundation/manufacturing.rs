use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::{
    ManufacturingRecord, blocked_transport, client_transport, held_context, with_selector_header,
};

#[derive(Clone)]
pub(super) struct ManufacturingPort(pub(super) Arc<dyn erpx_manufacturing_product_ui::ManufacturingPort>);

impl PartialEq for ManufacturingPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_manufacturing_port(held: Option<erpx_client::Context>) -> ManufacturingPort {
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
    let mut http =
        erpx_manufacturing_product_ui::HttpManufacturingPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    ManufacturingPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MfgScreen {
    Home,
    Specs,
    Spec,
    Scenarios,
    Scenario,
    Orders,
    Order,
    OrderList,
    Resources,
    Settings,
    PostingSettings,
    PostingPreparation,
    ExistingPostingSetup,
    InitialStock,
    InitialStockRecord,
}

pub(super) fn mfg_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn mfg_id_trims_and_rejects_empty() {
    assert_eq!(mfg_id("  s1  "), Some("s1".to_owned()));
    assert_eq!(mfg_id(""), None);
    assert_eq!(mfg_id("   "), None);
}

#[component]
pub(super) fn MfgHomeView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ManufacturingHome(port.0, slug)
}

#[component]
pub(super) fn MfgSpecListView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::SpecList(port.0, slug)
}

#[component]
pub(super) fn MfgSpecRecordView(port: ManufacturingPort, slug: String, id: String) -> Element {
    erpx_manufacturing_product_ui::SpecRecord(port.0, slug, id)
}

#[component]
pub(super) fn MfgScenarioListView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ScenarioList(port.0, slug)
}

#[component]
pub(super) fn MfgScenarioRecordView(port: ManufacturingPort, slug: String, id: String) -> Element {
    erpx_manufacturing_product_ui::ScenarioRecord(port.0, slug, id)
}

#[component]
pub(super) fn MfgOrderPanelView(port: ManufacturingPort, id: String) -> Element {
    erpx_manufacturing_product_ui::OrderPanel(
        port.0,
        Some(id),
        None,
        false,
        erpx_manufacturing_product_ui::Access::none(),
    )
}

#[component]
pub(super) fn MfgOrderRecordView(port: ManufacturingPort, slug: String, id: String) -> Element {
    erpx_manufacturing_product_ui::OrderRecord(port.0, slug, id)
}

#[component]
pub(super) fn MfgOrderListView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::OrderList(port.0, slug)
}

#[component]
pub(super) fn MfgResourceListView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ResourceList(port.0, slug)
}

#[component]
pub(super) fn MfgSettingsView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ManufacturingSettings(port.0, slug)
}

#[component]
pub(super) fn MfgPostingSettingsView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::PostingSettings(port.0, slug)
}

#[component]
pub(super) fn MfgPostingPreparationView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::PostingPreparation(port.0, slug)
}

#[component]
pub(super) fn MfgExistingPostingSetupView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ExistingPostingSetup(port.0, slug)
}

#[component]
pub(super) fn MfgInitialStockSettingsView(
    port: ManufacturingPort,
    slug: String,
    selection: erpx_manufacturing_product_ui::InitialSelection,
) -> Element {
    erpx_manufacturing_product_ui::InitialStockSettings(port.0, slug, selection)
}

#[component]
pub(super) fn MfgInitialStockRecordView(port: ManufacturingPort, slug: String, id: String) -> Element {
    erpx_manufacturing_product_ui::InitialStockRecord(port.0, slug, id)
}

#[component]
pub(super) fn MfgRecommendationView(port: ManufacturingPort, slug: String, id: String) -> Element {
    erpx_manufacturing_product_ui::screens::RecommendationRecord(port.0, slug, id)
}

#[component]
pub(super) fn ManufacturingPanel(port: ManufacturingPort, slug: String, record: Option<ManufacturingRecord>) -> Element {
    let mut screen = use_signal(|| MfgScreen::Home);
    let stock_selection = match &record {
        Some(ManufacturingRecord::InitialStock(selection)) => selection.clone(),
        _ => erpx_manufacturing_product_ui::InitialSelection::default(),
    };
    let stock_key = format!("{stock_selection:?}");
    let mut spec_text = use_signal(String::new);
    let mut spec_id = use_signal(|| None::<String>);
    let mut scenario_text = use_signal(String::new);
    let mut scenario_id = use_signal(|| None::<String>);
    let mut order_text = use_signal(String::new);
    let mut order_id = use_signal(|| None::<String>);
    let mut orders_text = use_signal(String::new);
    let mut orders_id = use_signal(|| None::<String>);
    let mut stock_text = use_signal(String::new);
    let mut stock_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let spec_value = spec_text.read().clone();
    let scenario_value = scenario_text.read().clone();
    let order_value = order_text.read().clone();
    let orders_value = orders_text.read().clone();
    let stock_value = stock_text.read().clone();
    let spec = spec_id.read().clone();
    let scenario = scenario_id.read().clone();
    let order = order_id.read().clone();
    let orders = orders_id.read().clone();
    let stock = stock_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Manufacturing",
            nav { class: "fx-tiles", aria_label: "Manufacturing screens",
                button {
                    class: if now == MfgScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Home { "true" } else { "false" },
                    aria_label: "Open manufacturing home",
                    onclick: move |_| screen.set(MfgScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::Specs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Specs { "true" } else { "false" },
                    aria_label: "Open specifications",
                    onclick: move |_| screen.set(MfgScreen::Specs),
                    span { class: "fx-tile-label", "Specifications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::Spec { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Spec { "true" } else { "false" },
                    aria_label: "Open specification",
                    onclick: move |_| screen.set(MfgScreen::Spec),
                    span { class: "fx-tile-label", "Specification" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::Scenarios { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Scenarios { "true" } else { "false" },
                    aria_label: "Open scenarios",
                    onclick: move |_| screen.set(MfgScreen::Scenarios),
                    span { class: "fx-tile-label", "Scenarios" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::Scenario { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Scenario { "true" } else { "false" },
                    aria_label: "Open scenario",
                    onclick: move |_| screen.set(MfgScreen::Scenario),
                    span { class: "fx-tile-label", "Scenario" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::Orders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Orders { "true" } else { "false" },
                    aria_label: "Open work orders",
                    onclick: move |_| screen.set(MfgScreen::Orders),
                    span { class: "fx-tile-label", "Work orders" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::Order { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Order { "true" } else { "false" },
                    aria_label: "Open work order",
                    onclick: move |_| screen.set(MfgScreen::Order),
                    span { class: "fx-tile-label", "Work order" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::OrderList { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::OrderList { "true" } else { "false" },
                    aria_label: "Open work order list",
                    onclick: move |_| screen.set(MfgScreen::OrderList),
                    span { class: "fx-tile-label", "Work order list" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::Resources { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Resources { "true" } else { "false" },
                    aria_label: "Open resources",
                    onclick: move |_| screen.set(MfgScreen::Resources),
                    span { class: "fx-tile-label", "Resources" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::Settings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Settings { "true" } else { "false" },
                    aria_label: "Open settings",
                    onclick: move |_| screen.set(MfgScreen::Settings),
                    span { class: "fx-tile-label", "Settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::PostingSettings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::PostingSettings { "true" } else { "false" },
                    aria_label: "Open posting settings",
                    onclick: move |_| screen.set(MfgScreen::PostingSettings),
                    span { class: "fx-tile-label", "Posting settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::PostingPreparation { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::PostingPreparation { "true" } else { "false" },
                    aria_label: "Open posting preparation",
                    onclick: move |_| screen.set(MfgScreen::PostingPreparation),
                    span { class: "fx-tile-label", "Posting preparation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::ExistingPostingSetup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::ExistingPostingSetup { "true" } else { "false" },
                    aria_label: "Open existing posting setup",
                    onclick: move |_| screen.set(MfgScreen::ExistingPostingSetup),
                    span { class: "fx-tile-label", "Existing posting setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::InitialStock { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::InitialStock { "true" } else { "false" },
                    aria_label: "Open initial stock settings",
                    onclick: move |_| screen.set(MfgScreen::InitialStock),
                    span { class: "fx-tile-label", "Initial stock settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == MfgScreen::InitialStockRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::InitialStockRecord { "true" } else { "false" },
                    aria_label: "Open initial stock count",
                    onclick: move |_| screen.set(MfgScreen::InitialStockRecord),
                    span { class: "fx-tile-label", "Initial stock count" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                MfgScreen::Home => rsx! {
                    MfgHomeView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Specs => rsx! {
                    MfgSpecListView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Spec => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{spec_value}",
                            placeholder: "Specification id",
                            aria_label: "Specification id",
                            oninput: move |evt| spec_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&spec_value).is_none(),
                            onclick: move |_| spec_id.set(mfg_id(&spec_text.read())),
                            "Open specification"
                        }
                    }
                    if let Some(id) = &spec {
                        div { key: "{id}",
                            MfgSpecRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a specification id to open the specification." }
                    }
                },
                MfgScreen::Scenarios => rsx! {
                    MfgScenarioListView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Scenario => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{scenario_value}",
                            placeholder: "Scenario id",
                            aria_label: "Scenario id",
                            oninput: move |evt| scenario_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&scenario_value).is_none(),
                            onclick: move |_| scenario_id.set(mfg_id(&scenario_text.read())),
                            "Open scenario"
                        }
                    }
                    if let Some(id) = &scenario {
                        div { key: "{id}",
                            MfgScenarioRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a scenario id to open the scenario." }
                    }
                },
                MfgScreen::Orders => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{orders_value}",
                            placeholder: "Work order id",
                            aria_label: "Work order id",
                            oninput: move |evt| orders_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&orders_value).is_none(),
                            onclick: move |_| orders_id.set(mfg_id(&orders_text.read())),
                            "Open work orders"
                        }
                    }
                    if let Some(id) = &orders {
                        div { key: "{id}",
                            MfgOrderPanelView { port: port.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a work order id to open the work orders." }
                    }
                },
                MfgScreen::Order => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{order_value}",
                            placeholder: "Work order id",
                            aria_label: "Work order id",
                            oninput: move |evt| order_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&order_value).is_none(),
                            onclick: move |_| order_id.set(mfg_id(&order_text.read())),
                            "Open work order"
                        }
                    }
                    if let Some(id) = &order {
                        div { key: "{id}",
                            MfgOrderRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a work order id to open the work order." }
                    }
                },
                MfgScreen::OrderList => rsx! {
                    MfgOrderListView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Resources => rsx! {
                    MfgResourceListView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Settings => rsx! {
                    MfgSettingsView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::PostingSettings => rsx! {
                    MfgPostingSettingsView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::PostingPreparation => rsx! {
                    MfgPostingPreparationView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::ExistingPostingSetup => rsx! {
                    MfgExistingPostingSetupView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::InitialStock => rsx! {
                    div { key: "manufacturing-stock-{slug}-{stock_key}",
                        MfgInitialStockSettingsView { port: port.clone(), slug: slug.clone(), selection: stock_selection.clone() }
                    }
                },
                MfgScreen::InitialStockRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stock_value}",
                            placeholder: "Initial stock id",
                            aria_label: "Initial stock id",
                            oninput: move |evt| stock_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&stock_value).is_none(),
                            onclick: move |_| stock_id.set(mfg_id(&stock_text.read())),
                            "Open initial stock count"
                        }
                    }
                    if let Some(id) = &stock {
                        div { key: "{id}",
                            MfgInitialStockRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an initial stock id to open the initial stock count." }
                    }
                },
            }
            match &record {
                Some(ManufacturingRecord::Spec(id)) if !(now == MfgScreen::Spec && spec.as_ref() == Some(id)) => rsx! {
                    div { key: "manufacturing-record-spec-{slug}-{id}",
                        MfgSpecRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(ManufacturingRecord::Scenario(id)) if !(now == MfgScreen::Scenario && scenario.as_ref() == Some(id)) => rsx! {
                    div { key: "manufacturing-record-scenario-{slug}-{id}",
                        MfgScenarioRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(ManufacturingRecord::Recommendation(id)) => rsx! {
                    div { key: "manufacturing-record-recommendation-{slug}-{id}",
                        MfgRecommendationView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(ManufacturingRecord::Order(id)) if !(now == MfgScreen::Order && order.as_ref() == Some(id)) => rsx! {
                    div { key: "manufacturing-record-order-{slug}-{id}",
                        MfgOrderRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(ManufacturingRecord::PostingSettings) if now != MfgScreen::PostingSettings => rsx! {
                    MfgPostingSettingsView { port: port.clone(), slug: slug.clone() }
                },
                Some(ManufacturingRecord::Planning) if now != MfgScreen::Scenarios => rsx! {
                    MfgScenarioListView { port: port.clone(), slug: slug.clone() }
                },
                Some(ManufacturingRecord::Home) if now != MfgScreen::Home => rsx! {
                    MfgHomeView { port: port.clone(), slug: slug.clone() }
                },
                Some(ManufacturingRecord::InitialStock(selection)) if now != MfgScreen::InitialStock => rsx! {
                    div { key: "manufacturing-record-initial-stock-{slug}-{stock_key}",
                        MfgInitialStockSettingsView { port: port.clone(), slug: slug.clone(), selection: selection.clone() }
                    }
                },
                Some(ManufacturingRecord::InitialStockRecord(id)) if !(now == MfgScreen::InitialStockRecord && stock.as_ref() == Some(id)) => rsx! {
                    div { key: "manufacturing-record-initial-stock-{slug}-{id}",
                        MfgInitialStockRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                _ => rsx! {},
            }
        }
    }
}
