use std::sync::Arc;

use crate::select::{Gate, gate, record_section_from_raw, record_section_query_ok};

use dioxus::prelude::*;
use erpx_manufacturing_product_ui::screens::RecommendationRecord;
use erpx_manufacturing_product_ui::{
    Access, ExistingPostingSetup, HttpManufacturingPort, InitialStockRecord, InitialStockSettings,
    ManufacturingHome, ManufacturingPort, ManufacturingSettings, OrderList, OrderPanel,
    OrderRecord, PostingPreparation, PostingSettings, ResourceList, ScenarioList, ScenarioRecord,
    SpecList, SpecRecord,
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
    Recommendation,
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
    fn all() -> [Screen; 16] {
        [
            Screen::Home,
            Screen::Specs,
            Screen::Spec,
            Screen::Scenarios,
            Screen::Scenario,
            Screen::Recommendation,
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
            Screen::Recommendation => "mfg-recommendation",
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
            Screen::Recommendation => "Recommendation",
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
        && text != "."
        && text != ".."
        && !text.contains('/')
        && !text.contains('\\')
        && !text.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_id(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex_value)?;
            let low = bytes.get(index + 2).copied().and_then(hex_value)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn link_id(raw: &str) -> Option<String> {
    let decoded = decode_id(raw)?;
    (decoded.trim() == decoded && id_ok(&decoded)).then_some(decoded)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Spec(String),
    Scenario(String),
    Recommendation(String),
    Order(String),
    OrderSection(String, &'static str),
    OrderPane(String, &'static str),
    PostingSettings,
    Planning,
}

fn order_section(section: &str) -> Option<&'static str> {
    (section == "overview").then_some("overview")
}

fn order_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn order_section_from_query(raw: &str) -> Result<Option<&'static str>, ()> {
    record_section_from_raw(raw, &["overview"])
        .map(|query| query.as_deref().and_then(order_section))
}

fn record_id(rest: &[&str], kind: &str, raw: &str) -> Option<String> {
    if rest.len() != 3 && rest.len() != 4 {
        return None;
    }
    if rest[1] != kind {
        return None;
    }
    let id = link_id(rest[2])?;
    if rest.len() == 4 {
        order_section(rest[3])?;
        order_query_ok(raw).then_some(id)
    } else {
        match order_section_from_query(raw) {
            Ok(_) => Some(id),
            Err(()) => None,
        }
    }
}

fn entry_for_holding(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let base = if parts.get(3) == Some(&"@record") && parts.get(4) == Some(&"production") {
        4
    } else if parts.get(3) == Some(&"production") {
        3
    } else {
        return Entry::Nav;
    };
    if parts.get(base + 1) == Some(&"planning") {
        if parts.len() == base + 2 {
            return if parts[2] == slug {
                Entry::Link(Link::Planning)
            } else {
                Entry::Unavailable
            };
        }
        let tail = &parts[base + 2..];
        if tail.first() == Some(&"records") && parts[2] == slug {
            return match record_id(tail, "planning_scenario", raw) {
                Some(id) => Entry::Link(Link::Scenario(id)),
                None => Entry::Unavailable,
            };
        }
        return Entry::Unavailable;
    }
    if parts.get(base + 1) != Some(&"manufacturing") {
        return Entry::Nav;
    }
    let rest = &parts[base + 2..];
    if rest.is_empty() {
        return Entry::Nav;
    }
    if (rest.len() == 1 && rest[0] == "settings" && base == 3)
        || (rest.len() == 2 && rest[0] == "settings" && rest[1] == "posting")
    {
        return if parts[2] == slug {
            Entry::Link(Link::PostingSettings)
        } else {
            Entry::Unavailable
        };
    }
    if rest[0] == "settings" {
        return Entry::Unavailable;
    }
    if rest[0] == "records" {
        return if parts[2] == slug {
            match record_id(rest, "manufacturing_spec", raw) {
                Some(id) => Entry::Link(Link::Spec(id)),
                None => Entry::Unavailable,
            }
        } else {
            Entry::Unavailable
        };
    }
    if rest.len() < 2 {
        return match order_section_from_query(raw) {
            Ok(query_section) => {
                let section = query_section.unwrap_or("overview");
                if parts[2] != slug {
                    Entry::Unavailable
                } else if let Some(id) = link_id(rest[0]) {
                    if base == 4 {
                        Entry::Link(Link::OrderPane(id, section))
                    } else {
                        Entry::Link(Link::OrderSection(id, section))
                    }
                } else {
                    Entry::Unavailable
                }
            }
            Err(()) => Entry::Unavailable,
        };
    }
    if rest.len() > 2 || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(id) = link_id(rest[0]) else {
        return Entry::Unavailable;
    };
    let Some(section) = order_section(rest[1]) else {
        return Entry::Unavailable;
    };
    if !order_query_ok(raw) {
        return Entry::Unavailable;
    }
    if base == 4 {
        Entry::Link(Link::OrderPane(id, section))
    } else {
        Entry::Link(Link::OrderSection(id, section))
    }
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
    if path.starts_with("/holdings/") {
        return entry_for_holding(path, slug, &raw);
    }
    if !path.starts_with("/manufacturing/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "manufacturing" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[2] == slug && parts[3] == "settings" {
        return Entry::Link(Link::PostingSettings);
    }
    if parts.len() == 5 && parts[2] == slug && parts[3] == "settings" && parts[4] == "posting" {
        return Entry::Link(Link::PostingSettings);
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "manufacturing"
        && parts[2] == slug
        && parts[3] == "order"
    {
        let Some(id) = link_id(parts[4]) else {
            return Entry::Unavailable;
        };
        return match order_section(parts[5]) {
            Some(section) if order_query_ok(&raw) => {
                Entry::Link(Link::OrderSection(id, section))
            }
            _ => Entry::Unavailable,
        };
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "manufacturing" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(id) = link_id(parts[4]) else {
        return Entry::Unavailable;
    };
    match parts[3] {
        "spec" => Entry::Link(Link::Spec(id)),
        "scenario" => Entry::Link(Link::Scenario(id)),
        "recommendation" => Entry::Link(Link::Recommendation(id)),
        "order" => match order_section_from_query(&raw) {
            Ok(Some(section)) => Entry::Link(Link::OrderSection(id, section)),
            Ok(None) => Entry::Link(Link::Order(id)),
            Err(()) => Entry::Unavailable,
        },
        _ => Entry::Unavailable,
    }
}

fn entry_screen(entry: &Entry) -> Screen {
    match entry {
        Entry::Link(Link::Spec(_)) => Screen::Spec,
        Entry::Link(Link::Scenario(_)) => Screen::Scenario,
        Entry::Link(Link::Recommendation(_)) => Screen::Recommendation,
        Entry::Link(Link::Order(_))
        | Entry::Link(Link::OrderSection(..))
        | Entry::Link(Link::OrderPane(..)) => Screen::Order,
        Entry::Link(Link::PostingSettings) => Screen::PostingSettings,
        Entry::Link(Link::Planning) => Screen::Scenarios,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    }
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Spec(_) => Screen::Spec,
                Link::Scenario(_) => Screen::Scenario,
                Link::Recommendation(_) => Screen::Recommendation,
                Link::Order(_) | Link::OrderSection(_, _) | Link::OrderPane(_, _) => {
                    Screen::Order
                }
                Link::PostingSettings => Screen::PostingSettings,
                Link::Planning => Screen::Scenarios,
            },
            Some(link.clone()),
        )),
    }
}

fn detail_stamp(context: &erpx_client::Context, user: Option<&str>) -> String {
    format!(
        "{}-{}-{}-{}-{}-{}-{}",
        context.company(),
        context.assignment(),
        context.revision(),
        context.assignment_version(),
        context.branch().unwrap_or_default(),
        context.department().unwrap_or_default(),
        user.unwrap_or_default()
    )
}

fn port_key(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    fn push_opt(out: &mut String, value: Option<&str>) {
        match value {
            Some(value) => push(out, value),
            None => out.push_str("-;"),
        }
    }
    let mut out = format!("{}\u{1f}", detail_stamp(context, user));
    push(&mut out, base);
    push(&mut out, slug);
    out.push_str(&headers.len().to_string());
    out.push(':');
    for (name, value) in headers {
        push(&mut out, name);
        push(&mut out, value);
    }
    out.push(';');
    push(&mut out, context.company());
    push(&mut out, context.assignment());
    push(&mut out, &context.revision().to_string());
    push(&mut out, &context.assignment_version().to_string());
    push_opt(&mut out, context.branch());
    push_opt(&mut out, context.department());
    push_opt(&mut out, context.module());
    push_opt(&mut out, context.destination());
    push_opt(&mut out, context.proof());
    out
}

#[cfg(target_arch = "wasm32")]
fn location_path() -> Option<String> {
    let location = web_sys::window()?.location();
    Some(format!(
        "{}{}{}",
        location.pathname().ok()?,
        location.search().unwrap_or_default(),
        location.hash().unwrap_or_default()
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn location_path() -> Option<String> {
    None
}

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        location_path()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_MANUFACTURING_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn return_to() -> Option<String> {
    location_path()
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_MANUFACTURING_SPEC_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/manufacturing/{slug}/spec/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_MANUFACTURING_SCENARIO_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/manufacturing/{slug}/scenario/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_MANUFACTURING_RECOMMENDATION_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/manufacturing/{slug}/recommendation/{id}"));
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
fn RecommendationView(port: Port, slug: String, id: String) -> Element {
    RecommendationRecord(port.0, slug, id)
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
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("MANUFACTURING");
    let fallback = crate::select::context("MANUFACTURING");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let Gate::Open(context) = gate(held_context) else {
        let front =
            crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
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
    let stamp = detail_stamp(&context, held_user.as_deref());
    let key = port_key(&stand.base, &stand.slug, &stand.headers, &context, held_user.as_deref());
    let mut port_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn ManufacturingPort>>)
    });
    let current = port_memo.read().clone();
    if current.0 != key || current.1.is_none() {
        let mut http = HttpManufacturingPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context);
        if let Some(user_id) = held_user.clone() {
            http = http.with_context_user(user_id);
        }
        let built: Arc<dyn ManufacturingPort> = Arc::new(http);
        port_memo.set((key.clone(), Some(built)));
    }
    let port: Arc<dyn ManufacturingPort> = port_memo
        .read()
        .clone()
        .1
        .expect("memoized manufacturing port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = entry_screen(&entry);
    let linked_spec = match &entry {
        Entry::Link(Link::Spec(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_scenario = match &entry {
        Entry::Link(Link::Scenario(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_recommendation = match &entry {
        Entry::Link(Link::Recommendation(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_order = match &entry {
        Entry::Link(Link::Order(id) | Link::OrderSection(id, _) | Link::OrderPane(id, _)) => {
            Some(id.clone())
        }
        _ => None,
    };
    let linked_order_section = match &entry {
        Entry::Link(Link::OrderSection(_, section) | Link::OrderPane(_, section)) => {
            Some(*section)
        }
        _ => None,
    };
    let linked_order_pane = match &entry {
        Entry::Link(Link::OrderPane(id, _)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut spec_text = use_signal(|| linked_spec.clone().unwrap_or_default());
    let mut spec_id = use_signal(|| linked_spec.clone());
    let mut scenario_text = use_signal(|| linked_scenario.clone().unwrap_or_default());
    let mut scenario_id = use_signal(|| linked_scenario.clone());
    let mut recommendation_text = use_signal(|| linked_recommendation.clone().unwrap_or_default());
    let mut recommendation_id = use_signal(|| linked_recommendation.clone());
    let mut order_text = use_signal(|| linked_order.clone().unwrap_or_default());
    let mut order_id = use_signal(|| linked_order.clone());
    let mut order_section_hold = use_signal(|| linked_order_section);
    let mut order_pane = use_signal(|| linked_order_pane.clone());
    let stock_text = use_signal(String::new);
    let stock_id = use_signal(|| None::<String>);
    let mut seen_entry = use_signal(|| entry.clone());
    let effect_entry = entry.clone();
    let effect_tick = route_tick;
    use_effect(move || {
        let _tracked_tick = effect_tick;
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(Link::Spec(id)) => {
                        spec_text.set(id.clone());
                        spec_id.set(Some(id));
                    }
                    Some(Link::Scenario(id)) => {
                        scenario_text.set(id.clone());
                        scenario_id.set(Some(id));
                    }
                    Some(Link::Recommendation(id)) => {
                        recommendation_text.set(id.clone());
                        recommendation_id.set(Some(id));
                    }
                    Some(Link::Order(id)) => {
                        order_text.set(id.clone());
                        order_id.set(Some(id));
                        order_section_hold.set(None);
                        order_pane.set(None);
                    }
                    Some(Link::OrderSection(id, section)) => {
                        order_text.set(id.clone());
                        order_id.set(Some(id));
                        order_section_hold.set(Some(section));
                        order_pane.set(None);
                    }
                    Some(Link::OrderPane(id, section)) => {
                        order_text.set(id.clone());
                        order_id.set(Some(id.clone()));
                        order_section_hold.set(Some(section));
                        order_pane.set(Some(id));
                    }
                    Some(Link::PostingSettings) => {
                        order_section_hold.set(None);
                        order_pane.set(None);
                    }
                    Some(Link::Planning) => {
                        order_section_hold.set(None);
                        order_pane.set(None);
                    }
                    None => {
                        order_section_hold.set(None);
                        order_pane.set(None);
                    }
                }
            }
        }
    });
    let active = *screen.read();
    let open_spec = spec_id.read().clone();
    let open_scenario = scenario_id.read().clone();
    let open_recommendation = recommendation_id.read().clone();
    let open_order = order_id.read().clone();
    let open_stock = stock_id.read().clone();
    let open_order_section = order_section_hold.read().clone();
    let open_pane = order_pane.read().clone();
    let pane_open = open_pane.is_some() && open_pane == open_order;
    let pane_return = match &entry {
        Entry::Link(Link::OrderPane(_, _)) => {
            let list = format!("/holdings/{slug}/production/manufacturing");
            erpx_ui::safe_nav_href(&list).then_some(list)
        }
        _ => None,
    };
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
            div { key: "{active.key()}-{stamp}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Specs => rsx! {
            div { key: "{active.key()}-{stamp}",
                SpecsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Spec => rsx! {
            { lookup("Specification", "Open specification", spec_text, spec_id) }
            if let Some(id) = &open_spec {
                div { key: "mfg-spec-{id}-{stamp}",
                    SpecView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Scenarios => rsx! {
            div { key: "{active.key()}-{stamp}",
                ScenariosView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Scenario => rsx! {
            { lookup("Scenario", "Open scenario", scenario_text, scenario_id) }
            if let Some(id) = &open_scenario {
                div { key: "mfg-scenario-{id}-{stamp}",
                    ScenarioView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Recommendation => rsx! {
            { lookup("Recommendation", "Open recommendation", recommendation_text, recommendation_id) }
            if let Some(id) = &open_recommendation {
                div { key: "mfg-recommendation-{id}-{stamp}",
                    RecommendationView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Order => rsx! {
            if pane_open {
                div { key: "mfg-order-pane-list-{stamp}",
                    OrderListView { port: view.clone(), slug: slug.clone() }
                }
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| {
                        order_pane.set(None);
                        screen.set(Screen::OrderList);
                    },
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Work order",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            order_pane.set(None);
                            screen.set(Screen::OrderList);
                        }
                    },
                    div { class: "fx-drawer-head",
                        h2 { class: "fx-h2", "Work order" }
                        button {
                            class: "fx-close",
                            r#type: "button",
                            aria_label: "Close work order",
                            onclick: move |_| {
                                order_pane.set(None);
                                screen.set(Screen::OrderList);
                            },
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        if let Some(id) = &open_order {
                            div { key: "mfg-order-pane-{id}-{open_order_section.unwrap_or_default()}-{stamp}",
                                OrderView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        if let Some(href) = &pane_return {
                            a {
                                class: "fx-btn fx-btn-ghost",
                                href: "{href}",
                                "Back to work orders"
                            }
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                order_pane.set(None);
                                screen.set(Screen::OrderList);
                            },
                            "Close"
                        }
                    }
                }
            }
            if !pane_open {
                { lookup("Work order", "Open work order", order_text, order_id) }
                if let Some(id) = &open_order {
                    div { key: "mfg-order-{id}-{open_order_section.unwrap_or_default()}-{stamp}",
                        OrderView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            }
        },
        Screen::Orders => rsx! {
            div { key: "{active.key()}-{stamp}",
                OrdersView { port: view.clone() }
            }
        },
        Screen::OrderList => rsx! {
            div { key: "{active.key()}-{stamp}",
                OrderListView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Resources => rsx! {
            div { key: "{active.key()}-{stamp}",
                ResourcesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settings => rsx! {
            div { key: "{active.key()}-{stamp}",
                SettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PostingSettings => rsx! {
            div { key: "{active.key()}-{stamp}",
                PostingSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PostingPreparation => rsx! {
            div { key: "{active.key()}-{stamp}",
                PostingPreparationView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ExistingPostingSetup => rsx! {
            div { key: "{active.key()}-{stamp}",
                ExistingPostingSetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::InitialStock => rsx! {
            div { key: "{active.key()}-{stamp}",
                InitialStockView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::InitialStockRecord => rsx! {
            { lookup("Initial stock count", "Open initial stock count", stock_text, stock_id) }
            if let Some(id) = &open_stock {
                div { key: "mfg-initial-stock-record-{id}-{stamp}",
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
    use super::{
        Entry, Gate, Link, Screen, clean_id, detail_stamp, entry_for, entry_screen, follow, gate,
        id_ok, order_section, port_key,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 16);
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
            entry_for("acme", Some("/manufacturing/acme/bogus/record1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/manufacturing//acme/spec/spec1".to_owned())),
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
    fn same_window_navigation_follows_the_new_entry_and_keeps_manual_picks() {
        let first = entry_for("acme", Some("/manufacturing/acme/spec/spec1".to_owned()));
        let second = entry_for(
            "acme",
            Some("/manufacturing/acme/order/ord1?tab=lines".to_owned()),
        );
        assert_eq!(
            follow(&first, &second),
            Some((Screen::Order, Some(Link::Order("ord1".to_owned()))))
        );
        let next_spec = entry_for("acme", Some("/manufacturing/acme/spec/spec2".to_owned()));
        assert_eq!(
            follow(&first, &next_spec),
            Some((Screen::Spec, Some(Link::Spec("spec2".to_owned()))))
        );
        let next_scenario =
            entry_for("acme", Some("/manufacturing/acme/scenario/scen1".to_owned()));
        assert_eq!(
            follow(&second, &next_scenario),
            Some((Screen::Scenario, Some(Link::Scenario("scen1".to_owned()))))
        );
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(follow(&second, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/manufacturing/other/order/ord1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        let malformed =
            entry_for("acme", Some("/manufacturing/acme/order/has space".to_owned()));
        assert_eq!(malformed, Entry::Unavailable);
        assert_eq!(follow(&first, &malformed), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Spec, Some(Link::Spec("spec1".to_owned()))))
        );
    }

    #[test]
    fn recommendation_link_opens_typed_record_back_returns_home_and_foreign_workspace_fails_closed() {
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        let linked = entry_for(
            "acme",
            Some("/manufacturing/acme/recommendation/rec1".to_owned()),
        );
        assert_eq!(linked, Entry::Link(Link::Recommendation("rec1".to_owned())));
        assert_eq!(
            follow(&root, &linked),
            Some((
                Screen::Recommendation,
                Some(Link::Recommendation("rec1".to_owned()))
            ))
        );
        assert_eq!(follow(&linked, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&linked, &linked), None);
        let foreign = entry_for(
            "acme",
            Some("/manufacturing/other/recommendation/rec1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&linked, &foreign), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/recommendation/has space".to_owned())
            ),
            Entry::Unavailable
        );
        let next = entry_for(
            "acme",
            Some("/manufacturing/acme/recommendation/rec2?tab=review".to_owned()),
        );
        assert_eq!(
            follow(&linked, &next),
            Some((
                Screen::Recommendation,
                Some(Link::Recommendation("rec2".to_owned()))
            ))
        );
    }

    #[test]
    fn order_section_accepts_only_overview() {
        assert_eq!(order_section("overview"), Some("overview"));
        assert_eq!(order_section(""), None);
        assert_eq!(order_section("history"), None);
        assert_eq!(order_section("Overview"), None);
        assert_eq!(order_section(" overview"), None);
        assert_eq!(order_section("overview "), None);
    }

    #[test]
    fn order_section_and_pane_links_open_overview_and_fail_closed_on_unknown_or_foreign() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/order/ord1/overview".to_owned())
            ),
            Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/production/manufacturing/ord1/overview".to_owned())
            ),
            Entry::Link(Link::OrderPane("ord1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/manufacturing/ord1/overview".to_owned())
            ),
            Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"))
        );
        for raw in [
            "/manufacturing/acme/order/ord1/history",
            "/manufacturing/acme/order/ord1/Overview",
            "/manufacturing/acme/spec/spec1/overview",
            "/manufacturing/other/order/ord1/overview",
            "/holdings/acme/@record/production/manufacturing/ord1/history",
            "/holdings/other/@record/production/manufacturing/ord1/overview",
            "/holdings/other/production/manufacturing/ord1/overview",
            "/holdings/acme/@record/production/manufacturing/ord1/overview/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/production/manufacturing".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/nowhere/production/manufacturing/ord1/overview".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn order_section_and_pane_transitions_keep_the_order_pick_and_return_home() {
        let plain = entry_for("acme", Some("/manufacturing/acme/order/ord1".to_owned()));
        let section =
            entry_for("acme", Some("/manufacturing/acme/order/ord1/overview".to_owned()));
        let pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/production/manufacturing/ord1/overview".to_owned()),
        );
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(
            follow(&plain, &section),
            Some((
                Screen::Order,
                Some(Link::OrderSection("ord1".to_owned(), "overview"))
            ))
        );
        assert_eq!(
            follow(&section, &pane),
            Some((
                Screen::Order,
                Some(Link::OrderPane("ord1".to_owned(), "overview"))
            ))
        );
        assert_eq!(follow(&pane, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&pane, &pane), None);
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/@record/production/manufacturing/ord1/overview".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&pane, &foreign), None);
        assert_eq!(
            follow(&foreign, &pane),
            Some((
                Screen::Order,
                Some(Link::OrderPane("ord1".to_owned(), "overview"))
            ))
        );
    }

    #[test]
    fn order_section_query_rejects_encoded_conflicts_and_repeated_keys() {
        let section = Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"));
        for raw in [
            "/manufacturing/acme/order/ord1/overview?recordSection=overview",
            "/manufacturing/acme/order/ord1/overview?%72ecordSection=%6fverview",
            "/manufacturing/acme/order/ord1/overview?section=overview&tab=lines",
            "/manufacturing/acme/order/ord1/overview?tab=lines",
            "/manufacturing/acme/order/ord1/overview?recordSection=overview#recordSection=history",
            "/holdings/acme/production/manufacturing/ord1/overview?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), section, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/production/manufacturing/ord1/overview?%72ecordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::OrderPane("ord1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/order/ord1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"))
        );
        for raw in [
            "/manufacturing/acme/order/ord1/overview?recordSection=history",
            "/manufacturing/acme/order/ord1/overview?%72ecordSection=history",
            "/manufacturing/acme/order/ord1/overview?record%53ection=history",
            "/manufacturing/acme/order/ord1/overview?section=%68istory",
            "/manufacturing/acme/order/ord1/overview?recordSection=Overview",
            "/manufacturing/acme/order/ord1/overview?recordSection=overview&recordSection=overview",
            "/manufacturing/acme/order/ord1/overview?recordSection=overview&%72ecordSection=overview",
            "/manufacturing/acme/order/ord1/overview?recordSection=overview&section=overview",
            "/manufacturing/acme/order/ord1/overview?section=overview&record%53ection=overview",
            "/manufacturing/acme/order/ord1/overview?recordSection=%zz",
            "/manufacturing/acme/order/ord1/overview?recordSection=over%2",
            "/manufacturing/acme/order/ord1/overview?recordSection=%ff",
            "/manufacturing/acme/order/ord1/overview?recordSection=over+view",
            "/manufacturing/acme/order/ord1/overview?recordSection",
            "/manufacturing/acme/order/ord1/overview?recordSection=",
            "/manufacturing/acme/order/ord1?recordSection=history",
            "/manufacturing/acme/order/ord1?recordSection=overview&recordSection=overview",
            "/manufacturing/acme/order/ord1?section=overview&recordSection=overview",
            "/manufacturing/acme/order/ord1?recordSection=%zz",
            "/holdings/acme/production/manufacturing/ord1/overview?recordSection=history",
            "/holdings/acme/@record/production/manufacturing/ord1/overview?section=%68istory",
            "/holdings/acme/@record/production/manufacturing/ord1/overview?recordSection=overview&%72ecordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holdings_plain_and_query_record_section_opens_order_and_pane_and_rejects_unsupported() {
        let section = Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"));
        let pane = Entry::Link(Link::OrderPane("ord1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/production/manufacturing/ord1?recordSection=overview",
            "/holdings/acme/production/manufacturing/ord1?%72ecordSection=%6fverview",
            "/holdings/acme/production/manufacturing/ord1?section=overview",
            "/holdings/acme/production/manufacturing/ord1?tab=lines&recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), section, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Order,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/@record/production/manufacturing/ord1?recordSection=overview",
            "/holdings/acme/@record/production/manufacturing/ord1?section=overview&tab=lines",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), pane, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/order/ord1/overview".to_owned())
            ),
            entry_for(
                "acme",
                Some("/manufacturing/acme/order/ord1?recordSection=overview".to_owned())
            )
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/production/manufacturing/ord1".to_owned())),
            section
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/manufacturing/ord1?tab=lines".to_owned())
            ),
            section
        );
        for raw in [
            "/holdings/acme/production/manufacturing/ord1?recordSection=history",
            "/holdings/acme/production/manufacturing/ord1?recordSection=Overview",
            "/holdings/acme/production/manufacturing/ord1?recordSection=overview&recordSection=overview",
            "/holdings/acme/production/manufacturing/ord1?section=overview&recordSection=overview",
            "/holdings/acme/production/manufacturing/ord1?recordSection=%zz",
            "/holdings/acme/production/manufacturing/ord1?recordSection",
            "/holdings/acme/@record/production/manufacturing/ord1?recordSection=history",
            "/holdings/other/production/manufacturing/ord1?recordSection=overview",
            "/holdings/other/@record/production/manufacturing/ord1?recordSection=overview",
            "/holdings/acme/production/manufacturing/has space?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        let query_section = entry_for(
            "acme",
            Some("/holdings/acme/production/manufacturing/ord1?recordSection=overview".to_owned()),
        );
        let query_pane = entry_for(
            "acme",
            Some("/holdings/acme/@record/production/manufacturing/ord1?recordSection=overview".to_owned()),
        );
        assert_eq!(
            follow(&root, &query_section),
            Some((
                Screen::Order,
                Some(Link::OrderSection("ord1".to_owned(), "overview"))
            ))
        );
        assert_eq!(
            follow(&query_section, &query_pane),
            Some((
                Screen::Order,
                Some(Link::OrderPane("ord1".to_owned(), "overview"))
            ))
        );
        assert_eq!(follow(&query_pane, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&query_section, &query_section), None);
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/production/manufacturing/ord1?recordSection=overview".to_owned()),
        );
        assert_eq!(follow(&query_section, &foreign), None);
        assert_eq!(entry_screen(&foreign), Screen::Home);
    }

    #[test]
    fn legacy_plain_manufacturing_id_defaults_to_overview_order() {
        let section = Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"));
        let pane = Entry::Link(Link::OrderPane("ord1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/production/manufacturing/ord1",
            "/holdings/acme/production/manufacturing/ord1?tab=lines",
            "/holdings/acme/production/manufacturing/ord1/overview",
            "/holdings/acme/production/manufacturing/ord1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), section, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Order,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/@record/production/manufacturing/ord1",
            "/holdings/acme/@record/production/manufacturing/ord1?tab=lines",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), pane, "{raw}");
        }
        for raw in [
            "/holdings/other/production/manufacturing/ord1",
            "/holdings/other/@record/production/manufacturing/ord1",
            "/holdings/acme/production/manufacturing/has space",
            "/holdings/acme/production/manufacturing/ord1?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        let plain =
            entry_for("acme", Some("/holdings/acme/production/manufacturing/ord1".to_owned()));
        assert_eq!(
            follow(&root, &plain),
            Some((
                Screen::Order,
                Some(Link::OrderSection("ord1".to_owned(), "overview"))
            ))
        );
        assert_eq!(follow(&plain, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&plain, &plain), None);
        let foreign =
            entry_for("acme", Some("/holdings/other/production/manufacturing/ord1".to_owned()));
        assert_eq!(follow(&plain, &foreign), None);
    }

    #[test]
    fn encoded_order_id_decodes_once_on_holdings_and_alias_links_and_fails_closed() {
        assert!(!id_ok("."));
        assert!(!id_ok(".."));
        assert!(!id_ok("a/b"));
        assert!(!id_ok("a\\b"));
        let section = Entry::Link(Link::OrderSection("ord:2026.01_1".to_owned(), "overview"));
        let pane = Entry::Link(Link::OrderPane("ord:2026.01_1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/production/manufacturing/ord%3A2026.01_1/overview",
            "/holdings/acme/production/manufacturing/ord%3A2026.01_1",
            "/holdings/acme/production/manufacturing/ord%3A2026.01_1?recordSection=overview",
            "/manufacturing/acme/order/ord%3A2026.01_1/overview",
            "/manufacturing/acme/order/ord%3A2026.01_1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), section, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Order,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/production/manufacturing/ord%3A2026.01_1/overview".to_owned())
            ),
            pane
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/production/manufacturing/ord%3a1".to_owned())
            ),
            Entry::Link(Link::OrderPane("ord:1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/manufacturing/%E0%B9%84%E0%B8%9F%E0%B8%A5%E0%B9%8C-1/overview".to_owned())
            ),
            Entry::Link(Link::OrderSection("ไฟล์-1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/order/%252F".to_owned())
            ),
            Entry::Link(Link::Order("%2F".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/order/ord%3A1".to_owned())
            ),
            Entry::Link(Link::Order("ord:1".to_owned()))
        );
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        let encoded = entry_for(
            "acme",
            Some("/holdings/acme/production/manufacturing/ord%3A2026.01_1/overview".to_owned()),
        );
        assert_eq!(follow(&root, &encoded), Some((Screen::Order, Some(Link::OrderSection("ord:2026.01_1".to_owned(), "overview")))));
        assert_eq!(follow(&encoded, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&encoded, &encoded), None);
        for raw in [
            "/holdings/acme/production/manufacturing/%/overview",
            "/holdings/acme/production/manufacturing/%2/overview",
            "/holdings/acme/production/manufacturing/%zz/overview",
            "/holdings/acme/production/manufacturing/ord%2/overview",
            "/holdings/acme/production/manufacturing/%C3/overview",
            "/holdings/acme/production/manufacturing/%C0%AF/overview",
            "/holdings/acme/production/manufacturing/%ED%A0%80/overview",
            "/holdings/acme/production/manufacturing/%2E/overview",
            "/holdings/acme/production/manufacturing/%2E%2E/overview",
            "/holdings/acme/production/manufacturing/%2e%2e/overview",
            "/holdings/acme/production/manufacturing/ord%2F1/overview",
            "/holdings/acme/production/manufacturing/ord%5C1/overview",
            "/holdings/acme/production/manufacturing/%20ord1/overview",
            "/holdings/acme/production/manufacturing/ord1%20/overview",
            "/holdings/acme/production/manufacturing/ord%0A1/overview",
            "/holdings/acme/production/manufacturing//overview",
            "/holdings/acme/production/manufacturing/ord1/%6fverview",
            "/holdings/acme/production/manufacturing/ord1/history",
            "/holdings/other/production/manufacturing/ord%3A1/overview",
            "/holdings/other/@record/production/manufacturing/ord%3A1/overview",
            "/manufacturing/other/order/ord%3A1/overview",
            "/manufacturing/acme/order/%2E%2E/overview",
            "/manufacturing/acme/order/ord%2F1/overview",
            "/holdings/acme/@record/production/manufacturing/ord%2F1/overview",
            "/holdings/acme/production/manufacturing/ord%3A1?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(follow(&encoded, &Entry::Unavailable), None);
    }

    #[test]
    fn order_section_and_pane_initial_deep_link_lands_on_order_screen() {
        for raw in [
            "/manufacturing/acme/order/ord1",
            "/manufacturing/acme/order/ord1/overview",
            "/holdings/acme/production/manufacturing/ord1/overview",
            "/holdings/acme/@record/production/manufacturing/ord1/overview",
        ] {
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Order,
                "{raw}"
            );
        }
        assert_eq!(
            entry_screen(&entry_for("acme", Some("/manufacturing/acme/spec/spec1".to_owned()))),
            Screen::Spec
        );
        assert_eq!(
            entry_screen(&entry_for(
                "acme",
                Some("/manufacturing/acme/scenario/scen1".to_owned())
            )),
            Screen::Scenario
        );
        assert_eq!(
            entry_screen(&entry_for(
                "acme",
                Some("/manufacturing/acme/recommendation/rec1".to_owned())
            )),
            Screen::Recommendation
        );
        assert_eq!(entry_screen(&Entry::Nav), Screen::Home);
        assert_eq!(entry_screen(&Entry::Unavailable), Screen::Home);
        assert_eq!(
            entry_screen(&entry_for(
                "acme",
                Some("/holdings/other/@record/production/manufacturing/ord1/overview".to_owned())
            )),
            Screen::Home
        );
    }

    #[test]
    fn order_pane_overlay_uses_shared_drawer_scoped_port_and_safe_return_path() {
        let source = include_str!("manufacturing.rs");
        let start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("Link::OrderPane(id, _)"));
        assert!(mount.contains("order_pane.set(Some(id))"));
        assert!(mount.contains("class: \"fx-backdrop\""));
        assert!(mount.contains("class: \"fx-drawer\""));
        assert!(mount.contains("role: \"dialog\""));
        assert!(mount.contains("aria_modal: \"true\""));
        assert!(mount.contains("NamedKey::Escape"));
        assert!(mount.contains("screen.set(Screen::OrderList)"));
        assert!(mount.contains("mfg-order-pane-{id}"));
        assert!(mount.contains("mfg-order-pane-list-{stamp}"));
        assert!(mount.contains("OrderListView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("erpx_ui::safe_nav_href(&list)"));
        assert!(mount.contains("/holdings/{slug}/production/manufacturing"));
        assert!(mount.contains("next: return_to()"));
        let pane_at = mount.find("mfg-order-pane-{id}").expect("pane record");
        let port_at = mount.find("HttpManufacturingPort::new").expect("scoped port");
        assert!(port_at < pane_at);
    }

    #[test]
    fn legacy_settings_and_posting_open_the_combined_posting_setup() {
        for raw in [
            "/holdings/acme/production/manufacturing/settings",
            "/holdings/acme/production/manufacturing/settings/posting",
            "/holdings/acme/@record/production/manufacturing/settings/posting",
            "/holdings/acme/production/manufacturing/settings/posting?tag=one&tag=two#profile",
            "/manufacturing/acme/settings",
            "/manufacturing/acme/settings/posting",
            "/manufacturing/acme/settings/posting?tab=lines",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::PostingSettings),
                "{raw}"
            );
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::PostingSettings,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        let posting = entry_for(
            "acme",
            Some("/holdings/acme/production/manufacturing/settings/posting".to_owned()),
        );
        assert_eq!(
            follow(&root, &posting),
            Some((
                Screen::PostingSettings,
                Some(Link::PostingSettings)
            ))
        );
        assert_eq!(follow(&posting, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&posting, &posting), None);
        let settings_only = entry_for(
            "acme",
            Some("/holdings/acme/production/manufacturing/settings".to_owned()),
        );
        assert_eq!(settings_only, posting);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/manufacturing/settings2/overview".to_owned())
            ),
            Entry::Link(Link::OrderSection("settings2".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/manufacturing/ord1/overview".to_owned())
            ),
            Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/production/manufacturing/ord1/overview".to_owned())
            ),
            Entry::Link(Link::OrderPane("ord1".to_owned(), "overview"))
        );
    }

    #[test]
    fn legacy_settings_links_fail_closed_on_foreign_or_malformed_holdings() {
        for raw in [
            "/holdings/other/production/manufacturing/settings",
            "/holdings/other/production/manufacturing/settings/posting",
            "/holdings/acme/@record/production/manufacturing/settings",
            "/holdings/acme/@record/production/manufacturing/settings?tab=lines",
            "/holdings/other/@record/production/manufacturing/settings",
            "/holdings/other/@record/production/manufacturing/settings/posting",
            "/holdings/ACME/production/manufacturing/settings/posting",
            "/holdings//production/manufacturing/settings/posting",
            "/holdings/acme/production/manufacturing/settings/posting/extra",
            "/holdings/acme/@record/production/manufacturing/settings/posting/extra",
            "/holdings/acme/production/manufacturing/settings/bogus",
            "/holdings/acme/production/manufacturing/settings/overview",
            "/holdings/acme/production/manufacturing/settings/",
            "/holdings/acme/production/manufacturing/settings//posting",
            "/holdings/acme/production/manufacturing/Settings/posting",
            "/holdings/acme/production/manufacturing/settings/Posting",
            "/manufacturing/other/settings",
            "/manufacturing/other/settings/posting",
            "/manufacturing/acme/settings/posting/extra",
            "/manufacturing/acme/settings/bogus",
            "/manufacturing/acme/settings/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let posting = entry_for(
            "acme",
            Some("/holdings/acme/production/manufacturing/settings/posting".to_owned()),
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/production/manufacturing/settings/posting".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&posting, &foreign), None);
        assert_eq!(
            follow(&foreign, &posting),
            Some((
                Screen::PostingSettings,
                Some(Link::PostingSettings)
            ))
        );
        assert_eq!(
            entry_screen(&foreign),
            Screen::Home
        );
    }

    #[test]
    fn bare_settings_link_opens_posting_setup_in_scope_and_rejects_unsupported_aliases() {
        let bare = Entry::Link(Link::PostingSettings);
        for raw in [
            "/holdings/acme/production/manufacturing/settings",
            "/holdings/acme/production/manufacturing/settings?tab=lines#top",
            "/manufacturing/acme/settings",
            "/manufacturing/acme/settings?tab=lines",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), bare, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::PostingSettings,
                "{raw}"
            );
            assert_ne!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Settings,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/production/manufacturing/settings".to_owned())),
            entry_for(
                "acme",
                Some("/holdings/acme/production/manufacturing/settings/posting".to_owned())
            )
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/production/manufacturing/settings/posting".to_owned())
            ),
            bare
        );
        for raw in [
            "/holdings/other/production/manufacturing/settings",
            "/holdings/ACME/production/manufacturing/settings",
            "/holdings/%61cme/production/manufacturing/settings",
            "/holdings//production/manufacturing/settings",
            "/holdings/acme/@record/production/manufacturing/settings",
            "/manufacturing/other/settings",
            "/manufacturing/ACME/settings",
            "/manufacturing/acme/settings/",
            "/manufacturing/acme/settings/bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        let linked =
            entry_for("acme", Some("/holdings/acme/production/manufacturing/settings".to_owned()));
        assert_eq!(
            follow(&root, &linked),
            Some((Screen::PostingSettings, Some(Link::PostingSettings)))
        );
        assert_eq!(follow(&linked, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&linked, &linked), None);
        let foreign =
            entry_for("acme", Some("/holdings/other/production/manufacturing/settings".to_owned()));
        assert_eq!(follow(&linked, &foreign), None);
        assert_eq!(
            follow(&foreign, &linked),
            Some((Screen::PostingSettings, Some(Link::PostingSettings)))
        );
    }

    #[test]
    fn planning_direct_link_opens_scenarios_and_preserves_order_detail() {
        for raw in [
            "/holdings/acme/production/planning",
            "/holdings/acme/@record/production/planning",
            "/holdings/acme/production/planning?tab=lines",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Planning),
                "{raw}"
            );
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Scenarios,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        let planning = entry_for(
            "acme",
            Some("/holdings/acme/production/planning".to_owned()),
        );
        assert_eq!(
            follow(&root, &planning),
            Some((Screen::Scenarios, Some(Link::Planning)))
        );
        assert_eq!(follow(&planning, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&planning, &planning), None);
        for raw in [
            "/holdings/other/production/planning",
            "/holdings/other/@record/production/planning",
            "/holdings//production/planning",
            "/holdings/acme/production/planning/",
            "/holdings/acme/production/planning/extra",
            "/holdings/acme/@record/production/planning/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/production/planning".to_owned()),
        );
        assert_eq!(follow(&planning, &foreign), None);
        assert_eq!(entry_screen(&foreign), Screen::Home);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/manufacturing/ord1/overview".to_owned())
            ),
            Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/production/manufacturing/ord1/overview".to_owned())
            ),
            Entry::Link(Link::OrderPane("ord1".to_owned(), "overview"))
        );
        let source = include_str!("manufacturing.rs");
        assert!(source.contains("fn ScenariosView(port: Port, slug: String)"));
        assert!(source.contains("ScenarioList(port.0, slug)"));
        let start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("Some(Link::Planning)"));
        assert!(mount.contains("ScenariosView { port: view.clone(), slug: slug.clone() }"));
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
        let start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let resolved = mount.find("resolve_context").expect("resolved context");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpManufacturingPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < resolved && resolved < gate_at && gate_at < port && port < view);
        assert!(mount.contains("crate::select::use_bound_context(&stand)"));
        assert!(!mount.contains("crate::select::live_context"));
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
    fn denied_manufacturing_session_never_falls_back_to_the_env_context() {
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let live =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let forbidden = Err(erpx_client::HttpError::Status {
            status: 403,
            code: "HTTP_ERROR".to_owned(),
            message: "denied".to_owned(),
        });
        let denied = crate::select::bootstrap_result_denied(&forbidden, None, false, false);
        assert!(denied);
        assert_eq!(
            crate::select::resolve_context(None, Some(fallback.clone()), denied),
            Err(())
        );
        assert_eq!(
            crate::select::resolve_context(Some(live), Some(fallback.clone()), denied),
            Err(())
        );
        let offline = Err(erpx_client::HttpError::Transport(
            "connection refused".to_owned(),
        ));
        let denied = crate::select::bootstrap_result_denied(&offline, None, false, false);
        assert!(!denied);
        assert_eq!(
            crate::select::resolve_context(None, Some(fallback.clone()), denied),
            Ok(Some(fallback))
        );
    }

    #[test]
    fn changed_live_context_or_denied_bootstrap_closes_the_manufacturing_gate() {
        let selected = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let changed = erpx_client::Context::new(
            "co-other",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let stale =
            crate::select::resolve_context(Some(changed), Some(selected.clone()), false)
                .ok()
                .flatten();
        assert_eq!(gate(stale), Gate::SignInRequired);
        let denied =
            crate::select::resolve_context(Some(selected.clone()), Some(selected.clone()), true)
                .ok()
                .flatten();
        assert_eq!(gate(denied), Gate::SignInRequired);
        let agreed =
            crate::select::resolve_context(Some(selected.clone()), Some(selected), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(agreed) else {
            panic!("agreeing live context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.branch(), Some("main"));
        assert_eq!(open.department(), Some("ops"));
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

    #[test]
    fn second_window_opens_its_own_route_and_rejects_the_first_windows_link_and_context() {
        assert_eq!(
            entry_for("northstar", Some("/manufacturing/northstar/spec/spec9".to_owned())),
            Entry::Link(Link::Spec("spec9".to_owned()))
        );
        assert_eq!(
            entry_for("northstar", Some("/manufacturing/acme/spec/spec9".to_owned())),
            Entry::Unavailable
        );
        let second =
            erpx_client::Context::new("co-northstar", "as-9", 7, 3, None, None).expect("context");
        let first_fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        assert_eq!(
            crate::select::resolve_context(Some(second.clone()), Some(first_fallback), false),
            Err(())
        );
        let Gate::Open(open) = gate(Some(second)) else {
            panic!("second window context must open its gate");
        };
        assert_eq!(open.company(), "co-northstar");
        assert_eq!(open.assignment(), "as-9");
        assert_eq!(open.revision(), 7);
        assert_eq!(open.assignment_version(), 3);
    }

    #[test]
    fn route_tick_is_unconditional_and_rechecks_entry_without_a_popstate_watcher() {
        let source = include_str!("manufacturing.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        let start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let tick = mount
            .find("crate::select::use_route_tick()")
            .expect("route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        assert!(tick < gate_at);
        assert!(mount.contains("let effect_tick = route_tick;"));
        assert!(mount.contains("let _tracked_tick = effect_tick;"));
    }

    #[test]
    fn route_tick_recheck_with_an_unchanged_entry_never_resets_the_open_record() {
        let spec = entry_for("acme", Some("/manufacturing/acme/spec/spec1".to_owned()));
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(follow(&spec, &spec), None);
        assert_eq!(follow(&root, &root), None);
        assert_eq!(
            follow(&root, &spec),
            Some((Screen::Spec, Some(Link::Spec("spec1".to_owned()))))
        );
        assert_eq!(follow(&spec, &root), Some((Screen::Home, None)));
        let foreign = entry_for("acme", Some("/manufacturing/other/spec/spec1".to_owned()));
        assert_eq!(follow(&spec, &foreign), None);
    }

    #[test]
    fn port_key_stable_until_identity_changes_and_stamp_excludes_private_headers() {
        let headers = vec![("cookie".to_owned(), "session=a".to_owned())];
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let first = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &headers, &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3101",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "north",
                &headers,
                &context,
                Some("u-1")
            )
        );
        let other = vec![("cookie".to_owned(), "session=b".to_owned())];
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &other, &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &headers, &context, Some("u-2"))
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, Some("ops".to_owned()))
                .expect("context"),
            context.clone().with_module("manufacturing"),
            context.clone().with_destination("manufacturing"),
            context.clone().with_proof("proof-1"),
        ] {
            assert_ne!(
                first,
                port_key(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
        let collide = erpx_client::Context::new(
            "co-acme-x",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let split = erpx_client::Context::new(
            "co-acme",
            "x-as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &collide,
                Some("u-1")
            ),
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &split,
                Some("u-1")
            )
        );
        assert_eq!(
            detail_stamp(&context, Some("u-1")),
            detail_stamp(&context, Some("u-1"))
        );
        assert_ne!(
            detail_stamp(&context, Some("u-1")),
            detail_stamp(&context, Some("u-2"))
        );
        assert_ne!(
            detail_stamp(&context, Some("u-1")),
            detail_stamp(&collide, Some("u-1"))
        );
        assert!(!detail_stamp(&context, Some("u-1")).contains("session"));
        let source = include_str!("manufacturing.rs");
        let stamp_at = source.find("fn detail_stamp").expect("stamp fn");
        let key_fn_at = source.find("fn port_key").expect("key fn");
        let stamp_body = &source[stamp_at..key_fn_at];
        assert!(!stamp_body.contains("headers"));
        assert!(!stamp_body.contains("proof"));
        assert!(!stamp_body.contains("cookie"));
        let start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains(
            "port_key(&stand.base, &stand.slug, &stand.headers, &context, held_user.as_deref())"
        ));
        assert_eq!(mount.matches("HttpManufacturingPort::new").count(), 1);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(mount.contains("current.0 != key || current.1.is_none()"));
        assert!(mount.contains("detail_stamp(&context, held_user.as_deref())"));
        assert!(mount.contains("{active.key()}-{stamp}"));
        assert!(mount.contains("mfg-spec-{id}-{stamp}"));
        assert!(!mount.contains("key: \"{active.key()}\","));
        let key_at = mount.find("let key = port_key").expect("port key");
        let memo_at = mount.find("port_memo").expect("memo");
        let port_at = mount.find("HttpManufacturingPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(key_at < memo_at && memo_at < port_at && port_at < view);
    }

    #[test]
    fn canonical_spec_and_scenario_record_links_open_typed_screens_and_fail_closed() {
        let spec = Entry::Link(Link::Spec("spec1".to_owned()));
        for raw in [
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1/overview",
            "/holdings/acme/@record/production/manufacturing/records/manufacturing_spec/spec1",
            "/holdings/acme/@record/production/manufacturing/records/manufacturing_spec/spec1/overview",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1?recordSection=overview",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1/overview?recordSection=overview",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1/overview?tab=lines",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), spec, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Spec,
                "{raw}"
            );
        }
        let scenario = Entry::Link(Link::Scenario("scn1".to_owned()));
        for raw in [
            "/holdings/acme/production/planning/records/planning_scenario/scn1",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview",
            "/holdings/acme/@record/production/planning/records/planning_scenario/scn1",
            "/holdings/acme/@record/production/planning/records/planning_scenario/scn1/overview",
            "/holdings/acme/production/planning/records/planning_scenario/scn1?recordSection=overview",
            "/holdings/acme/@record/production/planning/records/planning_scenario/scn1?section=overview&tab=lines",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), scenario, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Scenario,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/manufacturing/records/manufacturing_spec/spec%3A1/overview".to_owned())
            ),
            Entry::Link(Link::Spec("spec:1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/planning/records/planning_scenario/scn%3A1".to_owned())
            ),
            Entry::Link(Link::Scenario("scn:1".to_owned()))
        );
        for raw in [
            "/holdings/other/production/manufacturing/records/manufacturing_spec/spec1",
            "/holdings/other/@record/production/manufacturing/records/manufacturing_spec/spec1/overview",
            "/holdings/other/production/planning/records/planning_scenario/scn1",
            "/holdings/other/@record/production/planning/records/planning_scenario/scn1/overview",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1/history",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1/Overview",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/%6fverview",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview/extra",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1?recordSection=history",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?recordSection=history",
            "/holdings/acme/production/planning/records/planning_scenario/scn1?recordSection=overview&recordSection=overview",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1?recordSection=%zz",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/has space",
            "/holdings/acme/production/planning/records/planning_scenario/scn%2F1",
            "/holdings/acme/@record/production/manufacturing/records/manufacturing_spec/%2E%2E/overview",
            "/holdings/acme/production/manufacturing/records/manufacturing_order/ord1",
            "/holdings/acme/production/manufacturing/records/bogus/spec1",
            "/holdings/acme/production/planning/records/manufacturing_spec/spec1",
            "/holdings/acme/production/manufacturing/settings/initial-stock",
            "/holdings/acme/production/manufacturing/settings/initial-stock/stk1",
            "/holdings/acme/@record/production/manufacturing/settings/initial-stock/stk1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(
            follow(&root, &spec),
            Some((Screen::Spec, Some(Link::Spec("spec1".to_owned()))))
        );
        assert_eq!(
            follow(&spec, &scenario),
            Some((Screen::Scenario, Some(Link::Scenario("scn1".to_owned()))))
        );
        assert_eq!(follow(&scenario, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&spec, &spec), None);
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/production/manufacturing/records/manufacturing_spec/spec1".to_owned()),
        );
        assert_eq!(follow(&spec, &foreign), None);
        assert_eq!(entry_screen(&foreign), Screen::Home);
    }

    #[test]
    fn planning_scenario_record_section_link_agreeing_query_and_conflicts() {
        let scenario = Entry::Link(Link::Scenario("scn1".to_owned()));
        for raw in [
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?recordSection=overview",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?tab=lines",
            "/holdings/acme/@record/production/planning/records/planning_scenario/scn1/overview?recordSection=overview",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?%72ecordSection=%6fverview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), scenario, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Scenario,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?%72ecordSection=history",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?recordSection=overview&section=overview",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?recordSection=",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview/",
            "/holdings//production/planning/records/planning_scenario/scn1/overview",
            "/holdings/acme/production/planning/records/planning_scenario//overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let plain = entry_for(
            "acme",
            Some("/holdings/acme/production/planning/records/planning_scenario/scn1".to_owned()),
        );
        let sectioned = entry_for(
            "acme",
            Some(
                "/holdings/acme/production/planning/records/planning_scenario/scn1/overview"
                    .to_owned(),
            ),
        );
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(plain, sectioned);
        assert_eq!(follow(&plain, &sectioned), None);
        assert_eq!(
            follow(&root, &sectioned),
            Some((Screen::Scenario, Some(Link::Scenario("scn1".to_owned()))))
        );
        assert_eq!(follow(&sectioned, &root), Some((Screen::Home, None)));
        let foreign = entry_for(
            "acme",
            Some(
                "/holdings/other/production/planning/records/planning_scenario/scn1/overview"
                    .to_owned(),
            ),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&sectioned, &foreign), None);
    }
}
