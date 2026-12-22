use std::sync::Arc;

use crate::select::{Gate, gate, record_section_query_ok};
use dioxus::prelude::*;
use erpx_assets_product_ui::{
    AssetListInitial, AssetRecord, AssetsHome, AssetsPort, FinancialList, FinancialRecord,
    HttpAssetsPort, PlanList, PlanRecord, WorkList, WorkRecord, record_sections,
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

fn pct_decode_once(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = char::from(*bytes.get(index + 1)?).to_digit(16)?;
            let low = char::from(*bytes.get(index + 2)?).to_digit(16)?;
            out.push((high * 16 + low) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn pct_decode(text: &str) -> Option<String> {
    let decoded = pct_decode_once(text)?;
    let out = decoded.as_bytes();
    let suspect = |byte: u8| {
        byte <= 0x20 || byte == 0x7f || matches!(byte, b'/' | b'\\' | b'?' | b'#')
    };
    let mut scan = 0;
    while scan + 2 < out.len() {
        if out[scan] == b'%' {
            let byte = char::from(out[scan + 1])
                .to_digit(16)
                .zip(char::from(out[scan + 2]).to_digit(16))
                .map(|(high, low)| (high * 16 + low) as u8);
            if let Some(byte) = byte {
                let chained = byte == b'%'
                    && scan + 4 < out.len()
                    && char::from(out[scan + 3])
                        .to_digit(16)
                        .zip(char::from(out[scan + 4]).to_digit(16))
                        .is_some_and(|(high, low)| suspect((high * 16 + low) as u8));
                if suspect(byte) || chained {
                    return None;
                }
            }
        }
        scan += 1;
    }
    Some(decoded)
}

fn section_query_ok(kind: &str, raw: &str) -> bool {
    let allowed = record_sections(kind);
    record_section_query_ok(raw, &allowed)
}

fn decode_key(value: &str) -> String {
    pct_decode(&value.replace('+', " ")).unwrap_or_default()
}

fn query_param(raw: &str, key: &str) -> Option<String> {
    let query = raw.split('#').next()?.split_once('?')?.1;
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if decode_key(name) == key {
            if found.is_some() {
                return None;
            }
            found = Some(pct_decode(value)?);
        }
    }
    found
}

fn maintenance_product_route(slug: &str, raw: Option<&str>) -> Option<String> {
    if slug.is_empty()
        || slug.len() > 128
        || !slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
    {
        return None;
    }
    let raw = raw?;
    if query_param(raw, "product").as_deref() != Some("maintenance") {
        return None;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let bare = matches!(
        path,
        "" | "/" | "/dom" | "/dom/" | "/blitz" | "/blitz/" | "/product-entry"
            | "/dom/product-entry" | "/blitz/product-entry"
    ) || path == format!("/assets/{slug}")
        || path == format!("/assets/{slug}/product-entry");
    if !bare {
        return None;
    }
    Some(format!("/holdings/{slug}/services/assets/maintenance"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Asset(String),
    Work(String),
    Plan(String),
    FinancialAsset(String),
    Register(String),
    WorkList,
    PlanList,
    FinancialList,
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
        return entry_for_register(path, slug, &raw);
    }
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
        "asset" if section_query_ok("asset", &raw) => Entry::Link(Link::Asset(id.to_owned())),
        "work" if section_query_ok("maintenance", &raw) => {
            Entry::Link(Link::Work(id.to_owned()))
        }
        "plan" if section_query_ok("maintenance_plan", &raw) => {
            Entry::Link(Link::Plan(id.to_owned()))
        }
        "financial-asset" => Entry::Link(Link::FinancialAsset(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn entry_for_register(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 5 || parts[1] != "holdings" || parts[3] != "services" || parts[4] != "assets" {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() == 5 {
        return Entry::Nav;
    }
    let (make, kind): (fn(String) -> Link, Option<&str>) = match parts[5] {
        "register" => (Link::Register, Some("asset")),
        "maintenance" => (Link::Work, Some("maintenance")),
        "plans" => (Link::Plan, Some("maintenance_plan")),
        "accounting" => (Link::FinancialAsset, None),
        _ => return Entry::Unavailable,
    };
    if parts.len() == 6 {
        return Entry::Link(match parts[5] {
            "register" => Link::Register(String::new()),
            "maintenance" => Link::WorkList,
            "plans" => Link::PlanList,
            _ => Link::FinancialList,
        });
    }
    if parts.len() > 8 {
        return Entry::Unavailable;
    }
    let id = parts[6];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == 8 {
        let valid = kind.is_some_and(|kind| record_sections(kind).contains(&parts[7]));
        if !valid {
            return Entry::Unavailable;
        }
    }
    if kind.is_some_and(|kind| !section_query_ok(kind, raw)) {
        return Entry::Unavailable;
    }
    Entry::Link(make(id.to_owned()))
}

fn register_query_for(entry: &Entry, raw: Option<&str>) -> String {
    if !matches!(entry, Entry::Link(Link::Register(_))) {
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

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Asset(_) => Screen::Asset,
                Link::Work(_) => Screen::WorkItem,
                Link::Plan(_) => Screen::Plan,
                Link::FinancialAsset(_) => Screen::FinancialAsset,
                Link::WorkList => Screen::Work,
                Link::PlanList => Screen::Plans,
                Link::FinancialList => Screen::Financial,
                Link::Register(id) => {
                    if id.is_empty() {
                        Screen::Assets
                    } else {
                        Screen::Asset
                    }
                }
            },
            Some(link.clone()),
        )),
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
        if let Some(route) = synthesized_route(slug) {
            return Some(route);
        }
        crate::select::standalone_section_route(crate::select::Product::Assets)
    }
}

fn stamp(context: erpx_client::Context) -> erpx_client::Context {
    context.with_module("assets").with_destination("assets")
}

#[derive(Clone, Debug, PartialEq)]
struct PortKey {
    scope: String,
    base: String,
    headers: Vec<(String, String)>,
}

fn port_key(scope: &str, base: &str, headers: &[(String, String)]) -> PortKey {
    PortKey {
        scope: scope.to_owned(),
        base: base.to_owned(),
        headers: headers.to_vec(),
    }
}

fn scope_key(
    slug: &str,
    base: &str,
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
    fn push_digest(out: &mut String, value: &str) {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in value.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        out.push_str(&format!("{hash:016x};"));
    }
    let mut out = String::new();
    push(&mut out, slug);
    push(&mut out, base);
    push(&mut out, context.company());
    push(&mut out, context.assignment());
    push(&mut out, &context.revision().to_string());
    push(&mut out, &context.assignment_version().to_string());
    push_opt(&mut out, context.branch());
    push_opt(&mut out, context.department());
    push_opt(&mut out, context.module());
    push_opt(&mut out, context.destination());
    match context.proof() {
        Some(proof) => push_digest(&mut out, proof),
        None => out.push_str("-;"),
    }
    push_opt(&mut out, user);
    out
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
        crate::select::setting("ERPX_ASSETS_REGISTER_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/holdings/{slug}/services/assets/register/{id}"));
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
fn AssetsView(port: Port, slug: String, query: String) -> Element {
    AssetListInitial(port.0, slug, query)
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
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("ASSETS");
    let fallback = crate::select::context("ASSETS");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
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
    let scope = scope_key(&stand.slug, &stand.base, &context, held_user.as_deref());
    let key = port_key(&scope, &stand.base, &stand.headers);
    let mut port_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn AssetsPort>>)
    });
    let current = port_memo.read().clone();
    if current.0 != key || current.1.is_none() {
        let mut http = HttpAssetsPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(stamp(context));
        if let Some(user_id) = held_user.clone() {
            http = http.with_context_user(user_id);
        }
        let built: Arc<dyn AssetsPort> = Arc::new(http);
        port_memo.set((key.clone(), Some(built)));
    }
    let port = port_memo.read().clone().1.expect("memoized assets port");
    let raw_route_value = raw_route(&stand.slug);
    let entry = entry_for(
        &stand.slug,
        maintenance_product_route(&stand.slug, raw_route_value.as_deref()).or(raw_route_value),
    );
    let slug = stand.slug;
    let register_query = register_query_for(&entry, raw_route(&slug).as_deref());
    let linked_screen = match &entry {
        Entry::Link(Link::Asset(_)) => Screen::Asset,
        Entry::Link(Link::Work(_)) => Screen::WorkItem,
        Entry::Link(Link::Plan(_)) => Screen::Plan,
        Entry::Link(Link::FinancialAsset(_)) => Screen::FinancialAsset,
        Entry::Link(Link::Register(id)) if id.is_empty() => Screen::Assets,
        Entry::Link(Link::Register(_)) => Screen::Asset,
        Entry::Link(Link::WorkList) => Screen::Work,
        Entry::Link(Link::PlanList) => Screen::Plans,
        Entry::Link(Link::FinancialList) => Screen::Financial,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_asset = match &entry {
        Entry::Link(Link::Asset(id)) => Some(id.clone()),
        Entry::Link(Link::Register(id)) if !id.is_empty() => Some(id.clone()),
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
    let mut asset_text = use_signal(|| linked_asset.clone().unwrap_or_default());
    let mut asset_id = use_signal(|| linked_asset.clone());
    let mut work_text = use_signal(|| linked_work.clone().unwrap_or_default());
    let mut work_id = use_signal(|| linked_work.clone());
    let mut plan_text = use_signal(|| linked_plan.clone().unwrap_or_default());
    let mut plan_id = use_signal(|| linked_plan.clone());
    let mut financial_text = use_signal(|| linked_financial.clone().unwrap_or_default());
    let mut financial_id = use_signal(|| linked_financial.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let mut seen_scope = use_signal(|| scope.clone());
    let effect_entry = entry.clone();
    let effect_scope = scope.clone();
    let effect_screen = linked_screen;
    let effect_asset = linked_asset.clone();
    let effect_work = linked_work.clone();
    let effect_plan = linked_plan.clone();
    let effect_financial = linked_financial.clone();
    use_effect(move || {
        let prev_scope = seen_scope.read().clone();
        if prev_scope != effect_scope {
            seen_scope.set(effect_scope.clone());
            seen_entry.set(effect_entry.clone());
            screen.set(effect_screen);
            asset_text.set(effect_asset.clone().unwrap_or_default());
            asset_id.set(effect_asset.clone());
            work_text.set(effect_work.clone().unwrap_or_default());
            work_id.set(effect_work.clone());
            plan_text.set(effect_plan.clone().unwrap_or_default());
            plan_id.set(effect_plan.clone());
            financial_text.set(effect_financial.clone().unwrap_or_default());
            financial_id.set(effect_financial.clone());
            return;
        }
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(Link::Asset(id)) => {
                        asset_text.set(id.clone());
                        asset_id.set(Some(id));
                    }
                    Some(Link::Work(id)) => {
                        work_text.set(id.clone());
                        work_id.set(Some(id));
                    }
                    Some(Link::Plan(id)) => {
                        plan_text.set(id.clone());
                        plan_id.set(Some(id));
                    }
                    Some(Link::FinancialAsset(id)) => {
                        financial_text.set(id.clone());
                        financial_id.set(Some(id));
                    }
                    Some(Link::Register(id)) => {
                        if !id.is_empty() {
                            asset_text.set(id.clone());
                            asset_id.set(Some(id));
                        }
                    }
                    Some(Link::WorkList | Link::PlanList | Link::FinancialList) => {}
                    None => {}
                }
            }
        }
    });
    let active = *screen.read();
    let open_asset = asset_id.read().clone();
    let open_work = work_id.read().clone();
    let open_plan = plan_id.read().clone();
    let open_financial = financial_id.read().clone();
    let view = Port(port.clone());
    let scope_stale = seen_scope.read().clone() != scope;
    if scope_stale {
        return rsx! {
            div { class: "ast-root",
                section { class: "ast-card", aria_label: "Assets workspace changed",
                    h2 { class: "ast-h2", "Opening Assets" }
                    p { class: "ast-muted", "Opening Assets in the selected workspace." }
                }
            }
        };
    }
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
            div { key: "{scope}-{Screen::Home.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Assets => rsx! {
            div { key: "{scope}-{Screen::Assets.key()}",
                AssetsView { port: view.clone(), slug: slug.clone(), query: register_query.clone() }
            }
        },
        Screen::Asset => rsx! {
            { lookup("Asset", "Open asset", asset_text, asset_id) }
            if let Some(id) = &open_asset {
                div { key: "ast-asset-{scope}-{id}",
                    AssetView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Work => rsx! {
            div { key: "{scope}-{Screen::Work.key()}",
                WorkView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::WorkItem => rsx! {
            { lookup("Work record", "Open work", work_text, work_id) }
            if let Some(id) = &open_work {
                div { key: "ast-work-item-{scope}-{id}",
                    WorkItemView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Plans => rsx! {
            div { key: "{scope}-{Screen::Plans.key()}",
                PlansView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Plan => rsx! {
            { lookup("Preventive plan", "Open plan", plan_text, plan_id) }
            if let Some(id) = &open_plan {
                div { key: "ast-plan-{scope}-{id}",
                    PlanView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Financial => rsx! {
            div { key: "{scope}-{Screen::Financial.key()}",
                FinancialView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::FinancialAsset => rsx! {
            { lookup("Financial asset", "Open financial asset", financial_text, financial_id) }
            if let Some(id) = &open_financial {
                div { key: "ast-financial-asset-{scope}-{id}",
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
    use super::{
        Entry, Gate, Link, Screen, clean_id, entry_for, follow, gate, id_ok,
        maintenance_product_route, port_key, register_query_for, scope_key,
        section_query_ok, stamp,
    };

    #[test]
    fn maintenance_section_opens_work_list_and_denies_foreign_or_unknown() {
        let route = maintenance_product_route("acme", Some("/?product=maintenance"));
        assert_eq!(
            route.as_deref(),
            Some("/holdings/acme/services/assets/maintenance")
        );
        let entry = entry_for("acme", route.clone());
        assert_eq!(entry, Entry::Link(Link::WorkList));
        assert_eq!(
            follow(&Entry::Nav, &entry),
            Some((Screen::Work, Some(Link::WorkList)))
        );
        assert_eq!(maintenance_product_route("acme", Some("/?product=assets")), None);
        assert_eq!(entry_for("acme", Some("/?product=assets".to_owned())), Entry::Nav);
        for raw in [
            "/?product=Maintenance",
            "/?product=maintenances",
            "/?product=maintenance&product=assets",
            "/?product",
            "/?product=",
            "/?company=evil&role=admin",
        ] {
            assert_eq!(maintenance_product_route("acme", Some(raw)), None, "{raw:?}");
        }
        assert_eq!(maintenance_product_route("", Some("/?product=maintenance")), None);
        assert_eq!(
            entry_for("other", route.clone()),
            Entry::Unavailable
        );
        let foreign = "/holdings/other/services/assets/maintenance?product=maintenance";
        assert_eq!(maintenance_product_route("acme", Some(foreign)), None);
        assert_eq!(
            entry_for("acme", Some(foreign.to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            maintenance_product_route(
                "acme",
                Some("/holdings/acme/services/assets/maintenance?product=maintenance")
            ),
            None
        );
        for raw in [
            "/nowhere?product=maintenance",
            "/holdings?product=maintenance",
            "/assets/other?product=maintenance",
        ] {
            assert_eq!(maintenance_product_route("acme", Some(raw)), None, "{raw:?}");
        }
        for raw in [
            "/assets/acme?product=maintenance",
            "/assets/acme/product-entry?product=maintenance",
            "/product-entry?product=maintenance",
        ] {
            assert_eq!(
                maintenance_product_route("acme", Some(raw)).as_deref(),
                Some("/holdings/acme/services/assets/maintenance"),
                "{raw:?}"
            );
        }
    }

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
    fn register_links_open_the_physical_register_and_back_returns_to_it() {
        let list = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/register".to_owned()),
        );
        assert_eq!(list, Entry::Link(Link::Register(String::new())));
        let record = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/register/ast-1".to_owned()),
        );
        assert_eq!(record, Entry::Link(Link::Register("ast-1".to_owned())));
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/ast-1/overview?x=1".to_owned())
            ),
            record
        );
        assert_eq!(
            follow(&Entry::Nav, &list),
            Some((Screen::Assets, Some(Link::Register(String::new()))))
        );
        assert_eq!(
            follow(&list, &record),
            Some((Screen::Asset, Some(Link::Register("ast-1".to_owned()))))
        );
        assert_eq!(
            follow(&record, &list),
            Some((Screen::Assets, Some(Link::Register(String::new()))))
        );
        assert_eq!(follow(&record, &record), None);
        let root = entry_for("acme", Some("/assets/acme".to_owned()));
        assert_eq!(follow(&record, &root), Some((Screen::Home, None)));
    }

    #[test]
    fn register_query_for_carries_list_filters_and_ignores_other_entries() {
        let list = Entry::Link(Link::Register(String::new()));
        assert_eq!(
            register_query_for(
                &list,
                Some("/holdings/acme/services/assets/register?q=pump&unit=dept-1#x")
            ),
            "q=pump&unit=dept-1"
        );
        assert_eq!(register_query_for(&Entry::Nav, Some("/x?q=pump")), "");
        assert_eq!(register_query_for(&list, None), "");
        assert_eq!(
            register_query_for(&list, Some("/holdings/acme/services/assets/register")),
            ""
        );
    }

    #[test]
    fn register_links_fail_closed_across_workspaces_and_on_malformed_paths() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/services/assets/register".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/services/assets/register/ast-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/has space".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/ast-1/bogus".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/ast-1/overview/extra".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/services/assets/register/{}",
                    "x".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/services/assets".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/home".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/other/home".to_owned())),
            Entry::Nav
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/services/assets/register/ast-1".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &foreign), None);
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/services/assets/register/ast-9".to_owned())
            ),
            Entry::Link(Link::Register("ast-9".to_owned()))
        );
    }

    #[test]
    fn canonical_holdings_links_open_typed_records_and_lists() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/accounting/fin-1".to_owned())
            ),
            Entry::Link(Link::FinancialAsset("fin-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/maintenance/work-1".to_owned())
            ),
            Entry::Link(Link::Work("work-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/maintenance/work-1/overview".to_owned())
            ),
            Entry::Link(Link::Work("work-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/plans/plan-1/overview?x=1".to_owned())
            ),
            Entry::Link(Link::Plan("plan-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/accounting".to_owned())
            ),
            Entry::Link(Link::FinancialList)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/maintenance".to_owned())
            ),
            Entry::Link(Link::WorkList)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/services/assets/plans".to_owned())),
            Entry::Link(Link::PlanList)
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::Link(Link::FinancialList)),
            Some((Screen::Financial, Some(Link::FinancialList)))
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::Link(Link::WorkList)),
            Some((Screen::Work, Some(Link::WorkList)))
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::Link(Link::PlanList)),
            Some((Screen::Plans, Some(Link::PlanList)))
        );
        for foreign in [
            "/holdings/other/services/assets",
            "/holdings/other/services/assets/accounting",
            "/holdings/other/services/assets/accounting/fin-1",
            "/holdings/other/services/assets/maintenance",
            "/holdings/other/services/assets/maintenance/work-1/overview",
            "/holdings/other/services/assets/plans/plan-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(foreign.to_owned())),
                Entry::Unavailable,
                "{foreign}"
            );
        }
        for malformed in [
            "/holdings/acme/services/assets/accounting/fin-1/overview",
            "/holdings/acme/services/assets/accounting/",
            "/holdings/acme/services/assets/maintenance/work-1/bogus",
            "/holdings/acme/services/assets/plans/plan-1/bogus",
            "/holdings/acme/services/assets/plans/plan-1/overview/extra",
            "/holdings/acme/services/assets/bogus",
            "/holdings/acme/services/assets/bogus/rec-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(malformed.to_owned())),
                Entry::Unavailable,
                "{malformed}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/services/assets".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("northstar", Some("/holdings/northstar/services/assets/plans/plan-9".to_owned())),
            Entry::Link(Link::Plan("plan-9".to_owned()))
        );
    }

    #[test]
    fn canonical_sectioned_links_validate_decoded_section_queries() {
        assert!(section_query_ok("asset", "/holdings/acme/services/assets/register/ast-1"));
        assert!(section_query_ok(
            "asset",
            "/holdings/acme/services/assets/register/ast-1?recordSection=overview"
        ));
        assert!(section_query_ok(
            "maintenance",
            "/holdings/acme/services/assets/maintenance/work-1?section=overview#top"
        ));
        assert!(section_query_ok(
            "asset",
            "/holdings/acme/services/assets/register/ast-1?%72ecordSection=overview"
        ));
        assert!(section_query_ok(
            "asset",
            "/holdings/acme/services/assets/register/ast-1?recordSection=%6Fverview"
        ));
        assert!(section_query_ok(
            "asset",
            "/holdings/acme/services/assets/register/ast-1?tab=parts"
        ));
        assert!(!section_query_ok(
            "asset",
            "/holdings/acme/services/assets/register/ast-1?%72ecordSection=history"
        ));
        assert!(!section_query_ok(
            "asset",
            "/holdings/acme/services/assets/register/ast-1?section=%68istory"
        ));
        assert!(!section_query_ok(
            "asset",
            "/holdings/acme/services/assets/register/ast-1?recordSection=%zz"
        ));
        let record = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/register/ast-1".to_owned()),
        );
        assert_eq!(record, Entry::Link(Link::Register("ast-1".to_owned())));
        for accepted in [
            "/holdings/acme/services/assets/register/ast-1?recordSection=overview",
            "/holdings/acme/services/assets/register/ast-1/overview?recordSection=overview",
            "/holdings/acme/services/assets/register/ast-1?%72ecordSection=overview",
            "/holdings/acme/services/assets/register/ast-1/overview?%72ecordSection=%6fverview",
            "/holdings/acme/services/assets/register/ast-1?tab=parts",
        ] {
            assert_eq!(
                entry_for("acme", Some(accepted.to_owned())),
                record,
                "{accepted}"
            );
        }
        for rejected in [
            "/holdings/acme/services/assets/register/ast-1?recordSection=history",
            "/holdings/acme/services/assets/register/ast-1/overview?recordSection=history",
            "/holdings/acme/services/assets/register/ast-1?%72ecordSection=history",
            "/holdings/acme/services/assets/register/ast-1/overview?%72ecordSection=history",
            "/holdings/acme/services/assets/register/ast-1?record%53ection=history",
            "/holdings/acme/services/assets/register/ast-1?%73ection=history",
            "/holdings/acme/services/assets/register/ast-1?section=%68istory",
            "/holdings/acme/services/assets/register/ast-1?%72ecordSection=%68istory",
            "/holdings/acme/services/assets/register/ast-1?recordSection=%zz",
            "/holdings/acme/services/assets/register/ast-1?recordSection=over+view",
            "/holdings/acme/services/assets/register/ast-1?recordSection",
            "/holdings/acme/services/assets/register/ast-1?recordSection=overview&recordSection=history",
            "/holdings/acme/services/assets/maintenance/work-1?section=history",
            "/holdings/acme/services/assets/maintenance/work-1/overview?%72ecordSection=history",
            "/holdings/acme/services/assets/plans/plan-1?recordSection=bogus",
            "/holdings/acme/services/assets/plans/plan-1/overview?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(rejected.to_owned())),
                Entry::Unavailable,
                "{rejected}"
            );
        }
    }

    #[test]
    fn section_links_reject_repeated_section_keys_even_when_encoded_or_agreeing() {
        for raw in [
            "/holdings/acme/services/assets/register/ast-1?recordSection=overview&recordSection=overview",
            "/holdings/acme/services/assets/register/ast-1?section=overview&recordSection=overview",
            "/holdings/acme/services/assets/register/ast-1?section=overview&%73ection=overview",
            "/holdings/acme/services/assets/register/ast-1/overview?recordSection=overview&record%53ection=overview",
        ] {
            assert!(!section_query_ok("asset", raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(section_query_ok(
            "asset",
            "/holdings/acme/services/assets/register/ast-1?section=overview"
        ));
        for raw in [
            "/holdings/acme/services/assets/maintenance/work-1?recordSection=overview&section=overview",
            "/holdings/acme/services/assets/plans/plan-1?%72ecordSection=overview&section=overview",
            "/assets/acme/asset/asset-1?recordSection=overview&recordSection=overview",
            "/assets/acme/work/work-1?section=overview&recordSection=overview",
            "/assets/acme/plan/plan-1?section=overview&%73ection=overview",
            "/assets/acme/asset/asset-1?recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/assets/acme/asset/asset-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Asset("asset-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/assets/acme/work/work-1?%72ecordSection=%6fverview".to_owned())
            ),
            Entry::Link(Link::Work("work-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/assets/acme/financial-asset/financial-1?tab=parts".to_owned())
            ),
            Entry::Link(Link::FinancialAsset("financial-1".to_owned()))
        );
    }

    #[test]
    fn same_window_navigation_follows_the_new_entry_and_keeps_manual_picks() {
        let first = entry_for("acme", Some("/assets/acme/asset/asset-1".to_owned()));
        let second = entry_for("acme", Some("/assets/acme/work/work-2".to_owned()));
        assert_eq!(
            follow(&first, &second),
            Some((Screen::WorkItem, Some(Link::Work("work-2".to_owned()))))
        );
        let next_asset = entry_for("acme", Some("/assets/acme/asset/asset-2".to_owned()));
        assert_eq!(
            follow(&first, &next_asset),
            Some((Screen::Asset, Some(Link::Asset("asset-2".to_owned()))))
        );
        let root = entry_for("acme", Some("/assets/acme".to_owned()));
        assert_eq!(follow(&second, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/assets/other/asset/asset-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Asset, Some(Link::Asset("asset-1".to_owned()))))
        );
    }

    #[test]
    fn second_window_opens_its_own_record_links_and_rejects_the_first_windows() {
        assert_eq!(
            entry_for("northstar", Some("/assets/northstar/asset/asset-9".to_owned())),
            Entry::Link(Link::Asset("asset-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/assets/northstar/financial-asset/financial-9".to_owned())
            ),
            Entry::Link(Link::FinancialAsset("financial-9".to_owned()))
        );
        assert_eq!(
            entry_for("northstar", Some("/assets/northstar".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("northstar", Some("/assets/acme/asset/asset-1".to_owned())),
            Entry::Unavailable
        );
        let live = erpx_client::Context::new(
            "co-northstar",
            "as-northstar-3",
            9,
            5,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let fallback = erpx_client::Context::new(
            "co-northstar",
            "as-northstar-3",
            9,
            5,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let resolved =
            crate::select::resolve_context(Some(live), Some(fallback), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(resolved) else {
            panic!("second window agreeing stamps must open the gate");
        };
        let stamped = stamp(open);
        assert_eq!(stamped.company(), "co-northstar");
        assert_eq!(stamped.assignment(), "as-northstar-3");
        assert_eq!(stamped.module(), Some("assets"));
        assert_eq!(stamped.destination(), Some("assets"));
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
    fn denied_context_never_opens_the_gate_for_asset_mutations() {
        let live = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let fallback = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let stale_branch = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("east".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let denied = crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), true)
            .ok()
            .flatten();
        assert_eq!(gate(denied), Gate::SignInRequired);
        let denied_fallback =
            crate::select::resolve_context(None, Some(fallback.clone()), true)
                .ok()
                .flatten();
        assert_eq!(gate(denied_fallback), Gate::SignInRequired);
        let contested =
            crate::select::resolve_context(Some(live.clone()), Some(stale_branch), false)
                .ok()
                .flatten();
        assert_eq!(gate(contested), Gate::SignInRequired);
        let agreed =
            crate::select::resolve_context(Some(live.clone()), Some(fallback), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(agreed) else {
            panic!("agreeing live and fallback stamps must open the gate");
        };
        assert_eq!(stamp(open).branch(), Some("main"));
    }

    #[test]
    fn changed_context_stamps_fail_closed() {
        let live = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let changed = [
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
                "as-other",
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
        ];
        for fallback in changed {
            let resolved =
                crate::select::resolve_context(Some(live.clone()), Some(fallback), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(resolved), Gate::SignInRequired);
        }
        let agreed = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let resolved = crate::select::resolve_context(Some(live), Some(agreed), false)
            .ok()
            .flatten();
        let Gate::Open(open) = gate(resolved) else {
            panic!("unchanged live and fallback stamps must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn back_forward_uses_the_shared_route_tick_unconditionally_before_the_gate() {
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(
            mount.matches("crate::select::use_route_tick()").count(),
            1
        );
        let tick = mount
            .find("crate::select::use_route_tick()")
            .expect("shared tick");
        let gate_at = mount.find("Gate::Open").expect("gate");
        assert!(tick < gate_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("use_signal(|| 0u64)"));
        assert!(!source[..start + end].contains("watch_popstate"));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_assets_fetch() {
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpAssetsPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        let resolved = mount.find("resolve_context").expect("resolved context");
        assert!(boot < resolved && resolved < gate_at);
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains("crate::select::use_bound_context(&stand)"));
        assert!(!mount.contains("live_context(&stand.base"));
        assert!(mount.contains(".with_context(stamp(context))"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }

    #[test]
    fn scope_change_rebinds_child_state_without_secret_keys() {
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(mount.matches("crate::select::use_bound_context(&stand)").count(), 1);
        assert!(mount.contains("let mut seen_scope = use_signal(|| scope.clone());"));
        assert!(mount.contains("let scope_stale = seen_scope.read().clone() != scope;"));
        assert!(mount.contains("ast-asset-{scope}-{id}"));
        assert!(mount.contains("ast-work-item-{scope}-{id}"));
        assert!(mount.contains("ast-plan-{scope}-{id}"));
        assert!(mount.contains("ast-financial-asset-{scope}-{id}"));
        let tick = mount.find("crate::select::use_route_tick()").expect("tick");
        let bound = mount.find("crate::select::use_bound_context(&stand)").expect("bound");
        let gate_at = mount.find("Gate::Open").expect("gate");
        assert!(tick < bound && bound < gate_at);
        assert!(mount.contains(
            "let scope = scope_key(&stand.slug, &stand.base, &context, held_user.as_deref());"
        ));
        let helper_at = source.find("fn scope_key(").expect("scope helper");
        let helper_rest = &source[helper_at..];
        let helper_end = helper_rest.find("fn synthesized_route").expect("helper end");
        let helper_text = &helper_rest[..helper_end];
        assert!(helper_text.contains("context.proof()"));
        assert!(helper_text.contains("push_digest(&mut out, proof)"));
        assert!(!helper_text.contains("headers"));
        assert!(!helper_text.contains("cookie"));
    }

    #[test]
    fn port_key_stable_until_scope_actor_slug_or_header_changes() {
        let headers = vec![("authorization".to_owned(), "Bearer a".to_owned())];
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        let scope = scope_key("acme", "http://127.0.0.1:3100", &context, Some("u-1"));
        let base = port_key(&scope, "http://127.0.0.1:3100", &headers);
        assert_eq!(
            base,
            port_key(
                &scope_key("acme", "http://127.0.0.1:3100", &context, Some("u-1")),
                "http://127.0.0.1:3100",
                &headers
            )
        );
        assert_ne!(
            base,
            port_key(
                &scope_key("acme", "http://127.0.0.1:3100", &context, Some("u-2")),
                "http://127.0.0.1:3100",
                &headers
            )
        );
        assert_ne!(
            base,
            port_key(
                &scope_key("northstar", "http://127.0.0.1:3100", &context, Some("u-1")),
                "http://127.0.0.1:3100",
                &headers
            )
        );
        let other =
            erpx_client::Context::new("co-other", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        assert_ne!(
            base,
            port_key(
                &scope_key("acme", "http://127.0.0.1:3100", &other, Some("u-1")),
                "http://127.0.0.1:3100",
                &headers
            )
        );
        assert_ne!(
            base,
            port_key(
                &scope,
                "http://127.0.0.1:3100",
                &[("authorization".to_owned(), "Bearer b".to_owned())]
            )
        );
        assert_ne!(
            base,
            port_key(
                &scope_key("acme", "http://127.0.0.1:3101", &context, Some("u-1")),
                "http://127.0.0.1:3101",
                &headers
            )
        );
    }

    #[test]
    fn scope_key_is_collision_free_across_field_boundaries() {
        let left =
            erpx_client::Context::new("co|as", "7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        let right =
            erpx_client::Context::new("co", "as|7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        assert_ne!(
            scope_key("acme", "http://127.0.0.1:3100", &left, Some("u-1")),
            scope_key("acme", "http://127.0.0.1:3100", &right, Some("u-1"))
        );
        assert_ne!(
            scope_key("a|b", "c", &left, Some("u-1")),
            scope_key("a", "b|c", &left, Some("u-1"))
        );
        assert_ne!(
            scope_key("acme", "http://127.0.0.1:3100", &left, None),
            scope_key("acme", "http://127.0.0.1:3100", &left, Some(""))
        );
        let bare = erpx_client::Context::new("co|as", "7", 4, 2, None, None).expect("context");
        assert_ne!(
            scope_key("acme", "http://127.0.0.1:3100", &bare, Some("u-1")),
            scope_key("acme", "http://127.0.0.1:3100", &left, Some("u-1"))
        );
    }

    #[test]
    fn scope_key_covers_proof_without_exposing_it() {
        let plain =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), Some("ops".to_owned()))
                .expect("context");
        let proof_a = plain.clone().with_proof("proof-a");
        let proof_b = plain.clone().with_proof("proof-b");
        let key_a = scope_key("acme", "http://127.0.0.1:3100", &proof_a, Some("u-1"));
        assert_eq!(
            key_a,
            scope_key("acme", "http://127.0.0.1:3100", &proof_a, Some("u-1"))
        );
        assert!(!key_a.contains("proof-a"));
        assert_ne!(
            key_a,
            scope_key("acme", "http://127.0.0.1:3100", &proof_b, Some("u-1"))
        );
        assert_ne!(
            key_a,
            scope_key("acme", "http://127.0.0.1:3100", &plain, Some("u-1"))
        );
        assert_ne!(
            port_key(&key_a, "http://127.0.0.1:3100", &[]),
            port_key(
                &scope_key("acme", "http://127.0.0.1:3100", &proof_b, Some("u-1")),
                "http://127.0.0.1:3100",
                &[]
            )
        );
    }

    #[test]
    fn standalone_port_identity_is_memoized_until_key_changes() {
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(mount.matches("let mut port_memo = use_signal").count(), 1);
        assert!(mount.contains("let key = port_key(&scope, &stand.base, &stand.headers);"));
        assert!(mount.contains("if current.0 != key || current.1.is_none() {"));
        assert!(mount.contains("port_memo.set((key.clone(), Some(built)));"));
        assert!(mount.contains(".expect(\"memoized assets port\")"));
        assert!(!mount.contains("let port: Arc<dyn AssetsPort> = Arc::new(http);"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let memo_at = mount.find("let mut port_memo = use_signal").expect("memo");
        let built_at = mount.find("Arc::new(http)").expect("built port");
        assert!(gate_at < memo_at && memo_at < built_at);
    }

    #[test]
    fn standalone_section_route_opens_maintenance_list_behind_existing_gates() {
        let raw = crate::select::section_route(crate::select::Product::Assets, "maintenance");
        assert_eq!(raw.as_deref(), Some("/?product=maintenance"));
        let routed = super::maintenance_product_route("acme", raw.as_deref());
        assert_eq!(
            routed.as_deref(),
            Some("/holdings/acme/services/assets/maintenance")
        );
        let entry = super::entry_for("acme", routed);
        assert_eq!(entry, super::Entry::Link(super::Link::WorkList));
        assert_eq!(
            super::follow(&super::Entry::Nav, &entry),
            Some((super::Screen::Work, Some(super::Link::WorkList)))
        );
        assert_eq!(super::maintenance_product_route("", raw.as_deref()), None);
        assert_eq!(
            crate::select::section_route(crate::select::Product::Assets, "assets"),
            None
        );
        let source = include_str!("assets.rs");
        assert!(source.contains("standalone_section_route(crate::select::Product::Assets)"));
    }
}
