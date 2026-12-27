use std::sync::Arc;

use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap,
    go, launch_path, pick_still_valid, role_query, roles_revoked, visible_options,
};
use crate::select::{Gate, gate, record_section_from_raw, record_section_query_ok};

use dioxus::prelude::*;
use erpx_manufacturing_product_ui::screens::{
    OrderRecordSection, RecommendationRecord, ScenarioRecordSection, SpecRecordSection, initial_stock_link,
};
use erpx_manufacturing_product_ui::{
    Access, ExistingPostingSetup, HttpManufacturingPort, InitialSelection, InitialStockRecord,
    InitialStockSettings, ManufacturingHome, ManufacturingPort, ManufacturingSettings, OrderList,
    OrderPanel, PostingPreparation, PostingSettings, ResourceList, ScenarioList, SpecList,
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
    RoleChoice,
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
            Screen::RoleChoice => "mfg-role-choice",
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
            Screen::RoleChoice => "Work role",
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
    Spec(String, &'static str),
    SpecPane(String, &'static str),
    Scenario(String, &'static str),
    ScenarioPane(String, &'static str),
    Recommendation(String),
    Order(String),
    OrderSection(String, &'static str),
    OrderPane(String, &'static str),
    PostingSettings,
    Planning,
    InitialStock(InitialSelection),
    InitialStockRecord(String),
    RoleChoice(RoleEntry),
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

fn scoped_production(parts: &[&str]) -> bool {
    let mut flat: Vec<String> = Vec::with_capacity(parts.len());
    for part in parts {
        let decoded = decode_id(part).unwrap_or_else(|| (*part).to_owned());
        flat.extend(decoded.split(['/', '\\']).map(str::to_owned));
    }
    flat.windows(2)
        .any(|pair| pair[0] == "production" && matches!(pair[1].as_str(), "manufacturing" | "planning"))
}

fn foreign_production(parts: &[&str], slug: &str) -> bool {
    if parts.get(2) == Some(&slug) {
        return false;
    }
    let mut flat: Vec<String> = Vec::with_capacity(parts.len());
    for part in parts {
        let decoded = decode_id(part).unwrap_or_else(|| (*part).to_owned());
        flat.extend(decoded.split(['/', '\\']).map(str::to_owned));
    }
    flat.iter().any(|seg| seg == "production")
}

fn scoped_posting_settings(parts: &[&str]) -> bool {
    let mut flat: Vec<String> = Vec::with_capacity(parts.len());
    for part in parts {
        let decoded = decode_id(part).unwrap_or_else(|| (*part).to_owned());
        flat.extend(decoded.split(['/', '\\']).map(str::to_owned));
    }
    let parts: Vec<&str> = flat.iter().map(String::as_str).collect();
    (parts.len() >= 4
        && parts[parts.len() - 4..] == ["production", "manufacturing", "settings", "posting"])
        || (parts.len() >= 3
            && parts[parts.len() - 3..] == ["production", "manufacturing", "settings"])
}

fn role_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    if role.next.split('/').nth(2) != Some(slug) {
        return Entry::Unavailable;
    }
    if entry_for(slug, Some(role.next.clone())) == Entry::Unavailable {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RoleChoice(role))
}

fn entry_for_holding(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.get(3) == Some(&"choose-work-role") {
        if parts.get(2) != Some(&slug) || parts.len() != 4 {
            return Entry::Unavailable;
        }
        let query = raw
            .split('#')
            .next()
            .unwrap_or_default()
            .split_once('?')
            .map(|(_, query)| query);
        return role_entry_for(slug, query);
    }
    if parts.get(3) == Some(&"launch") {
        return Entry::Unavailable;
    }
    let mut at = 3;
    let mut scoped = false;
    let mut branch_only = false;
    if parts.get(at) == Some(&"branches") {
        scoped = true;
        match parts.get(at + 1).and_then(|seg| link_id(seg)) {
            Some(_) => {
                at += 2;
                branch_only = true;
            }
            None => {
                return if scoped_posting_settings(&parts)
                    || scoped_production(&parts)
                    || foreign_production(&parts, slug)
                {
                    Entry::Unavailable
                } else {
                    Entry::Nav
                };
            }
        }
        if parts.get(at) == Some(&"departments") {
            match parts.get(at + 1).and_then(|seg| link_id(seg)) {
                Some(_) => {
                    at += 2;
                    branch_only = false;
                }
                None => {
                    return if scoped_posting_settings(&parts)
                        || scoped_production(&parts)
                        || foreign_production(&parts, slug)
                    {
                        Entry::Unavailable
                    } else {
                        Entry::Nav
                    };
                }
            }
        }
    } else if parts.get(at) == Some(&"departments") {
        scoped = true;
        match parts.get(at + 1).and_then(|seg| link_id(seg)) {
            Some(_) => at += 2,
            None => {
                return if scoped_posting_settings(&parts)
                    || scoped_production(&parts)
                    || foreign_production(&parts, slug)
                {
                    Entry::Unavailable
                } else {
                    Entry::Nav
                };
            }
        }
    }
    let pane = parts.get(at) == Some(&"@record") && parts.get(at + 1) == Some(&"production");
    let base = if pane {
        at + 1
    } else if parts.get(at) == Some(&"production") {
        at
    } else {
        return if scoped_posting_settings(&parts)
            || (scoped && scoped_production(&parts))
            || foreign_production(&parts, slug)
        {
            Entry::Unavailable
        } else {
            Entry::Nav
        };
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
                Some(id) if pane => Entry::Link(Link::ScenarioPane(id, "overview")),
                Some(id) => Entry::Link(Link::Scenario(id, "overview")),
                None => Entry::Unavailable,
            };
        }
        return Entry::Unavailable;
    }
    if parts.get(base + 1) != Some(&"manufacturing") {
        if parts[2] != slug {
            return Entry::Unavailable;
        }
        return Entry::Nav;
    }
    let rest = &parts[base + 2..];
    if rest.is_empty() {
        return if parts[2] == slug {
            Entry::Nav
        } else {
            Entry::Unavailable
        };
    }
    if (rest.len() == 1 && rest[0] == "settings" && !pane)
        || (rest.len() == 2 && rest[0] == "settings" && rest[1] == "posting")
    {
        return if parts[2] == slug && !scoped {
            Entry::Link(Link::PostingSettings)
        } else {
            Entry::Unavailable
        };
    }
    if rest.len() == 2 && rest[0] == "settings" && rest[1] == "initial-stock" {
        return if parts[2] == slug && (!scoped || branch_only) {
            match initial_stock_link(raw, decode_id) {
                Some(selection) => Entry::Link(Link::InitialStock(selection)),
                None => Entry::Unavailable,
            }
        } else {
            Entry::Unavailable
        };
    }
    if rest.len() == 3 && rest[0] == "settings" && rest[1] == "initial-stock" {
        return if parts[2] == slug && (!scoped || branch_only) {
            match link_id(rest[2]) {
                Some(id) if order_section_from_query(raw).is_ok() => {
                    Entry::Link(Link::InitialStockRecord(id))
                }
                _ => Entry::Unavailable,
            }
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
                Some(id) if pane => Entry::Link(Link::SpecPane(id, "overview")),
                Some(id) => Entry::Link(Link::Spec(id, "overview")),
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
                    if pane {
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
    if pane {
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

fn planning_product_query(query: Option<&str>) -> bool {
    let Some(query) = query else {
        return false;
    };
    let mut count = 0;
    let mut planning = false;
    for pair in query.split('&') {
        if pair == "product" {
            count += 1;
            planning = false;
        } else if let Some(value) = pair.strip_prefix("product=") {
            count += 1;
            planning = decode_id(value).as_deref() == Some("planning");
        }
    }
    count == 1 && planning
}

fn has_planning_product_pair(query: Option<&str>) -> bool {
    query.is_some_and(|query| {
        query.split('&').any(|pair| {
            pair.strip_prefix("product=")
                .and_then(decode_id)
                .as_deref()
                == Some("planning")
        })
    })
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let query = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query);
    if path == "/launch" || path == "/choose-work-role" {
        return role_entry_for(slug, query);
    }
    if path.starts_with("/launch/") || path.starts_with("/choose-work-role/") {
        return Entry::Unavailable;
    }
    if path.starts_with("/holdings/") {
        return entry_for_holding(path, slug, &raw);
    }
    if !path.starts_with("/manufacturing/") {
        if !slug.is_empty() && matches!(path, "" | "/" | "/product-entry" | "/dom" | "/dom/" | "/blitz" | "/blitz/" | "/dom/product-entry" | "/blitz/product-entry") {
            if planning_product_query(query) {
                return Entry::Link(Link::Planning);
            }
            if has_planning_product_pair(query) {
                return Entry::Unavailable;
            }
        }
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "manufacturing" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[2] == slug && parts[3] == "settings" {
        return Entry::Link(Link::PostingSettings);
    }
    if parts.len() == 4 && parts[2] == slug && parts[3] == "initial-stock" {
        return match initial_stock_link(&raw, decode_id) {
            Some(selection) => Entry::Link(Link::InitialStock(selection)),
            None => Entry::Unavailable,
        };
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
        "spec" => match order_section_from_query(&raw) {
            Ok(query_section) => Entry::Link(Link::Spec(id, query_section.unwrap_or("overview"))),
            Err(()) => Entry::Unavailable,
        },
        "initial-stock" => match order_section_from_query(&raw) {
            Ok(_) => Entry::Link(Link::InitialStockRecord(id)),
            Err(()) => Entry::Unavailable,
        },
        "scenario" => match order_section_from_query(&raw) {
            Ok(query_section) => {
                Entry::Link(Link::Scenario(id, query_section.unwrap_or("overview")))
            }
            Err(()) => Entry::Unavailable,
        },
        "recommendation" => match order_section_from_query(&raw) {
            Ok(_) => Entry::Link(Link::Recommendation(id)),
            Err(()) => Entry::Unavailable,
        },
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
        Entry::Link(Link::Spec(..) | Link::SpecPane(..)) => Screen::Spec,
        Entry::Link(Link::Scenario(..) | Link::ScenarioPane(..)) => Screen::Scenario,
        Entry::Link(Link::Recommendation(_)) => Screen::Recommendation,
        Entry::Link(Link::Order(_))
        | Entry::Link(Link::OrderSection(..))
        | Entry::Link(Link::OrderPane(..)) => Screen::Order,
        Entry::Link(Link::PostingSettings) => Screen::PostingSettings,
        Entry::Link(Link::Planning) => Screen::Scenarios,
        Entry::Link(Link::InitialStock(_)) => Screen::InitialStock,
        Entry::Link(Link::InitialStockRecord(_)) => Screen::InitialStockRecord,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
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
                Link::Spec(..) | Link::SpecPane(..) => Screen::Spec,
                Link::Scenario(..) | Link::ScenarioPane(..) => Screen::Scenario,
                Link::Recommendation(_) => Screen::Recommendation,
                Link::Order(_) | Link::OrderSection(_, _) | Link::OrderPane(_, _) => {
                    Screen::Order
                }
                Link::PostingSettings => Screen::PostingSettings,
                Link::Planning => Screen::Scenarios,
                Link::InitialStock(_) => Screen::InitialStock,
                Link::InitialStockRecord(_) => Screen::InitialStockRecord,
                Link::RoleChoice(_) => Screen::RoleChoice,
            },
            Some(link.clone()),
        )),
    }
}

fn detail_stamp(context: &erpx_client::Context, user: Option<&str>) -> String {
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
    let mut out = String::new();
    push(&mut out, context.company());
    push(&mut out, context.assignment());
    push(&mut out, &context.revision().to_string());
    push(&mut out, &context.assignment_version().to_string());
    push_opt(&mut out, context.branch());
    push_opt(&mut out, context.department());
    push_opt(&mut out, user);
    out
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
        if let Some(route) = synthesized_route(slug) {
            return Some(route);
        }
        crate::select::standalone_section_route(crate::select::Product::Manufacturing)
    }
}

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            match (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                (Some(high), Some(low)) => {
                    out.push(high * 16 + low);
                    index += 3;
                }
                _ => {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode_key(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                match (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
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
            found = Some(pct_decode(value));
        }
    }
    found
}

fn login_next(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return Some(raw.to_owned());
    }
    query_param(raw, "next").filter(|value| !value.is_empty())
}

fn login_expired(raw: Option<&str>) -> Option<bool> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return None;
    }
    (query_param(raw, "reason").as_deref() == Some("sign_in")).then_some(true)
}

fn pct_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn has_credential_param(value: &str) -> bool {
    let query = match value
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
    {
        Some((_, query)) => query,
        None => return false,
    };
    query.split('&').any(|pair| {
        let name = decode_key(pair.split('=').next().unwrap_or(pair));
        let name = name.trim();
        ["code", "state", "token", "session_token", "error", "_rsc"]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
    })
}

fn account_login_href(next: Option<String>) -> String {
    let origin = crate::select::ACCOUNT_ORIGIN;
    match next.filter(|value| {
        if !erpx_ui::valid_return_path(value) || has_credential_param(value) {
            return false;
        }
        let decoded = pct_decode(
            value
                .split('#')
                .next()
                .unwrap_or_default()
                .split('?')
                .next()
                .unwrap_or_default(),
        );
        decoded != "/login"
            && !matches!(
                decoded.split('/').nth(1),
                Some("sso" | "api" | "login" | "product-entry")
            )
    }) {
        Some(next) => format!("{origin}/login?next={}", pct_encode(&next)),
        None => format!("{origin}/login"),
    }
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
fn SpecView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    SpecRecordSection(port.0, slug, id, section)
}

#[component]
fn ScenariosView(port: Port, slug: String) -> Element {
    ScenarioList(port.0, slug)
}

#[component]
fn ScenarioView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    ScenarioRecordSection(port.0, slug, id, section)
}

#[component]
fn RecommendationView(port: Port, slug: String, id: String) -> Element {
    RecommendationRecord(port.0, slug, id)
}

#[component]
fn OrderView(port: Port, slug: String, id: String, section: Option<String>) -> Element {
    OrderRecordSection(port.0, slug, id, section)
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
fn InitialStockView(port: Port, slug: String, selection: InitialSelection) -> Element {
    InitialStockSettings(port.0, slug, selection)
}

#[component]
fn InitialStockRecordView(port: Port, slug: String, id: String) -> Element {
    InitialStockRecord(port.0, slug, id)
}

fn role_row_key(company: &str, option: &RoleOption) -> String {
    format!(
        "{company}\u{1f}{}\u{1f}{}\u{1f}{}",
        option.id, option.version, option.href
    )
}

#[component]
fn RoleChoiceView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let confirm_port = port.0.clone();
    let confirm_company = company.clone();
    let confirm_next = next.clone();
    let mut epoch = use_signal(|| 0u64);
    let mut pick = use_signal(|| None::<RoleOption>);
    let mut revision = use_signal(|| 0i64);
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let company_key = company.clone();
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            let held_pick = pick.read().clone();
            if held_pick.is_some() && !pick_still_valid(list, &company_key, held_pick.as_ref()) {
                pick.set(None);
            }
        }
    });
    let shown_options = match &got {
        Some(Ok(list)) => visible_options(list, &company),
        _ => Vec::new(),
    };
    let revoked = match &got {
        Some(Ok(list)) => roles_revoked(list, &company),
        _ => false,
    };
    let stamp = match &got {
        Some(Ok(list)) => list.revision,
        _ => 0,
    };
    let selected = pick.read().clone();
    let pick_valid = match &got {
        Some(Ok(list)) => pick_still_valid(list, &company, selected.as_ref()),
        _ => false,
    };
    rsx! {
        div { class: "mfg-root",
            section { class: "mfg-card", aria_label: "Choose a work role",
                h2 { class: "mfg-h2", "Choose a work role" }
                p { class: "mfg-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "mfg-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "mfg-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "mfg-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "mfg-muted", role: "alert", "{error}" }
                        button {
                            class: "mfg-btn mfg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "mfg-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}",
                                strong { "{option.label}" }
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
                                        revision.set(stamp);
                                        pick.set(Some(option.clone()));
                                        failure.set(String::new());
                                        done.set(None);
                                    },
                                    "Choose"
                                }
                            }
                        }
                    },
                }
                if let Some(option) = &selected {
                    strong { "{option.label}" }
                    if let Some(path) = done.read().clone() {
                        a { class: "mfg-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "mfg-btn",
                            type: "button",
                            onclick: move |_| {
                                let picked = match pick.read().clone() {
                                    Some(picked) => picked,
                                    None => return,
                                };
                                if !pick_valid {
                                    failure.set(CHANGED.to_owned());
                                    let next = *epoch.read();
                                    epoch.set(next.wrapping_add(1));
                                    pick.set(None);
                                    return;
                                }
                                failure.set(String::new());
                                match confirm_port.select(&picked.id, picked.version, *revision.read()) {
                                    Ok(_) => {
                                        let path = launch_path(&confirm_company, &confirm_next);
                                        go(&path);
                                        done.set(Some(path));
                                    }
                                    Err(RoleError::Conflict(_)) => {
                                        failure.set(CHANGED.to_owned());
                                        let next = *epoch.read();
                                        epoch.set(next.wrapping_add(1));
                                        pick.set(None);
                                    }
                                    Err(_) => failure.set(FAIL.to_owned()),
                                }
                            },
                            "Use this role"
                        }
                    }
                }
            }
        }
    }
}

fn sign_in_required(raw: Option<String>) -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    let next = login_next(raw.as_deref());
    let expired = login_expired(raw.as_deref());
    match front {
        Some(port) => rsx! {
            div { class: "mfg-root",
                erpx_ui::Login {
                    port: port,
                    next: next,
                    forgot_href: None,
                    verify_href: None,
                    session_expired: expired,
                }
            }
        },
        None => {
            let href = account_login_href(next);
            rsx! {
                div { class: "mfg-root",
                    section { class: "mfg-card", aria_label: "Manufacturing sign in required",
                        h2 { class: "mfg-h2", "Sign in required" }
                        p { class: "mfg-muted", "Sign in and choose a company workspace to open Manufacturing." }
                        a { class: "mfg-btn", href: "{href}", "Sign in to Account" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ManufacturingStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("MANUFACTURING");
    let fallback = crate::select::context("MANUFACTURING");
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required(raw);
    }
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let Gate::Open(context) = gate(held_context) else {
        return sign_in_required(raw);
    };
    let role_company = context.company().to_owned();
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
    let mut role_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn RolePort>>)
    });
    let role_current = role_memo.read().clone();
    if role_current.0 != key || role_current.1.is_none() {
        let role_http = HttpRolePort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            role_company.clone(),
            erpx_ui::live_transport(),
        );
        let built_role: Arc<dyn RolePort> = Arc::new(role_http);
        role_memo.set((key.clone(), Some(built_role)));
    }
    let role_port = role_memo.read().clone().1.expect("memoized role port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = entry_screen(&entry);
    let linked_spec = match &entry {
        Entry::Link(Link::Spec(id, _) | Link::SpecPane(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_spec_pane = match &entry {
        Entry::Link(Link::SpecPane(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_spec_section = match &entry {
        Entry::Link(Link::Spec(_, section) | Link::SpecPane(_, section)) => Some(*section),
        _ => None,
    };
    let linked_scenario = match &entry {
        Entry::Link(Link::Scenario(id, _) | Link::ScenarioPane(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_scenario_pane = match &entry {
        Entry::Link(Link::ScenarioPane(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_scenario_section = match &entry {
        Entry::Link(Link::Scenario(_, section) | Link::ScenarioPane(_, section)) => Some(*section),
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
    let linked_stock = match &entry {
        Entry::Link(Link::InitialStockRecord(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_stock_selection = match &entry {
        Entry::Link(Link::InitialStock(selection)) => Some(selection.clone()),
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
    let mut spec_pane = use_signal(|| linked_spec_pane.clone());
    let mut spec_section_hold = use_signal(|| linked_spec_section);
    let mut scenario_pane = use_signal(|| linked_scenario_pane.clone());
    let mut scenario_section_hold = use_signal(|| linked_scenario_section);
    let mut stock_text = use_signal(|| linked_stock.clone().unwrap_or_default());
    let mut stock_id = use_signal(|| linked_stock.clone());
    let mut stock_selection_hold = use_signal(|| linked_stock_selection.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let mut seen_stamp = use_signal(|| stamp.clone());
    if seen_stamp.read().clone() != stamp {
        seen_stamp.set(stamp.clone());
        seen_entry.set(entry.clone());
        screen.set(linked_screen);
        spec_text.set(linked_spec.clone().unwrap_or_default());
        spec_id.set(linked_spec.clone());
        spec_section_hold.set(linked_spec_section);
        spec_pane.set(linked_spec_pane.clone());
        scenario_text.set(linked_scenario.clone().unwrap_or_default());
        scenario_id.set(linked_scenario.clone());
        scenario_section_hold.set(linked_scenario_section);
        scenario_pane.set(linked_scenario_pane.clone());
        recommendation_text.set(linked_recommendation.clone().unwrap_or_default());
        recommendation_id.set(linked_recommendation.clone());
        order_text.set(linked_order.clone().unwrap_or_default());
        order_id.set(linked_order.clone());
        order_section_hold.set(linked_order_section);
        order_pane.set(linked_order_pane.clone());
        stock_text.set(linked_stock.clone().unwrap_or_default());
        stock_id.set(linked_stock.clone());
        stock_selection_hold.set(linked_stock_selection.clone());
    }
    let effect_entry = entry.clone();
    let effect_tick = route_tick;
    use_effect(move || {
        let _tracked_tick = effect_tick;
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                spec_section_hold.set(match &link {
                    Some(Link::Spec(_, section)) | Some(Link::SpecPane(_, section)) => {
                        Some(*section)
                    }
                    _ => None,
                });
                scenario_section_hold.set(match &link {
                    Some(Link::Scenario(_, section)) | Some(Link::ScenarioPane(_, section)) => {
                        Some(*section)
                    }
                    _ => None,
                });
                match link {
                    Some(Link::Spec(id, _)) => {
                        spec_text.set(id.clone());
                        spec_id.set(Some(id));
                        spec_pane.set(None);
                        scenario_pane.set(None);
                        order_pane.set(None);
                    }
                    Some(Link::SpecPane(id, _)) => {
                        spec_text.set(id.clone());
                        spec_id.set(Some(id.clone()));
                        spec_pane.set(Some(id));
                        scenario_pane.set(None);
                        order_pane.set(None);
                    }
                    Some(Link::Scenario(id, _)) => {
                        scenario_text.set(id.clone());
                        scenario_id.set(Some(id));
                        spec_pane.set(None);
                        scenario_pane.set(None);
                        order_pane.set(None);
                    }
                    Some(Link::ScenarioPane(id, _)) => {
                        scenario_text.set(id.clone());
                        scenario_id.set(Some(id.clone()));
                        spec_pane.set(None);
                        scenario_pane.set(Some(id));
                        order_pane.set(None);
                    }
                    Some(Link::Recommendation(id)) => {
                        recommendation_text.set(id.clone());
                        recommendation_id.set(Some(id));
                        spec_pane.set(None);
                        scenario_pane.set(None);
                        order_pane.set(None);
                    }
                    Some(Link::Order(id)) => {
                        order_text.set(id.clone());
                        order_id.set(Some(id));
                        order_section_hold.set(None);
                        order_pane.set(None);
                        spec_pane.set(None);
                        scenario_pane.set(None);
                    }
                    Some(Link::OrderSection(id, section)) => {
                        order_text.set(id.clone());
                        order_id.set(Some(id));
                        order_section_hold.set(Some(section));
                        order_pane.set(None);
                        spec_pane.set(None);
                        scenario_pane.set(None);
                    }
                    Some(Link::OrderPane(id, section)) => {
                        order_text.set(id.clone());
                        order_id.set(Some(id.clone()));
                        order_section_hold.set(Some(section));
                        order_pane.set(Some(id));
                        spec_pane.set(None);
                        scenario_pane.set(None);
                    }
                    Some(Link::PostingSettings) => {
                        order_section_hold.set(None);
                        order_pane.set(None);
                        spec_pane.set(None);
                        scenario_pane.set(None);
                    }
                    Some(Link::Planning) => {
                        order_section_hold.set(None);
                        order_pane.set(None);
                        spec_pane.set(None);
                        scenario_pane.set(None);
                    }
                    Some(Link::InitialStock(selection)) => {
                        stock_selection_hold.set(Some(selection));
                        order_section_hold.set(None);
                        order_pane.set(None);
                        spec_pane.set(None);
                        scenario_pane.set(None);
                    }
                    Some(Link::InitialStockRecord(id)) => {
                        stock_text.set(id.clone());
                        stock_id.set(Some(id));
                        order_section_hold.set(None);
                        order_pane.set(None);
                        spec_pane.set(None);
                        scenario_pane.set(None);
                    }
                    Some(Link::RoleChoice(_)) => {
                        order_section_hold.set(None);
                        order_pane.set(None);
                        spec_pane.set(None);
                        scenario_pane.set(None);
                    }
                    None => {
                        order_section_hold.set(None);
                        order_pane.set(None);
                        spec_pane.set(None);
                        scenario_pane.set(None);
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
    let open_stock_selection = stock_selection_hold.read().clone().unwrap_or_default();
    let stock_key = format!("{open_stock_selection:?}");
    let open_role = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let open_order_section = order_section_hold.read().clone();
    let open_pane = order_pane.read().clone();
    let pane_open = open_pane.is_some() && open_pane == open_order;
    let open_spec_pane = spec_pane.read().clone();
    let spec_pane_open = open_spec_pane.is_some() && open_spec_pane == open_spec;
    let open_spec_section = spec_section_hold.read().clone().map(str::to_owned);
    let open_scenario_pane = scenario_pane.read().clone();
    let scenario_pane_open = open_scenario_pane.is_some() && open_scenario_pane == open_scenario;
    let open_scenario_section = scenario_section_hold.read().clone().map(str::to_owned);
    let scenario_return = match &entry {
        Entry::Link(Link::ScenarioPane(..)) => {
            let list = format!("/holdings/{slug}/production/planning");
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
            if spec_pane_open {
                div { key: "mfg-spec-pane-list-{stamp}",
                    SpecsView { port: view.clone(), slug: slug.clone() }
                }
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| {
                        spec_pane.set(None);
                        screen.set(Screen::Specs);
                    },
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Specification",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            spec_pane.set(None);
                            screen.set(Screen::Specs);
                        }
                    },
                    div { class: "fx-drawer-head",
                        h2 { class: "fx-h2", "Specification" }
                        button {
                            class: "fx-close",
                            r#type: "button",
                            aria_label: "Close specification",
                            onclick: move |_| {
                                spec_pane.set(None);
                                screen.set(Screen::Specs);
                            },
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        if let Some(id) = &open_spec {
                            div { key: "mfg-spec-pane-{id}-{stamp}",
                                SpecView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_spec_section.clone() }
                            }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                spec_pane.set(None);
                                screen.set(Screen::Specs);
                            },
                            "Back to specifications"
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                spec_pane.set(None);
                                screen.set(Screen::Specs);
                            },
                            "Close"
                        }
                    }
                }
            }
            if !spec_pane_open {
                { lookup("Specification", "Open specification", spec_text, spec_id) }
                if let Some(id) = &open_spec {
                    div { key: "mfg-spec-{id}-{stamp}",
                        SpecView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_spec_section.clone() }
                    }
                }
            }
        },
        Screen::Scenarios => rsx! {
            div { key: "{active.key()}-{stamp}",
                ScenariosView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Scenario => rsx! {
            if scenario_pane_open {
                div { key: "mfg-scenario-pane-list-{stamp}",
                    ScenariosView { port: view.clone(), slug: slug.clone() }
                }
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| {
                        scenario_pane.set(None);
                        screen.set(Screen::Scenarios);
                    },
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Scenario",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            scenario_pane.set(None);
                            screen.set(Screen::Scenarios);
                        }
                    },
                    div { class: "fx-drawer-head",
                        h2 { class: "fx-h2", "Scenario" }
                        button {
                            class: "fx-close",
                            r#type: "button",
                            aria_label: "Close scenario",
                            onclick: move |_| {
                                scenario_pane.set(None);
                                screen.set(Screen::Scenarios);
                            },
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        if let Some(id) = &open_scenario {
                            div { key: "mfg-scenario-pane-{id}-{stamp}",
                                ScenarioView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_scenario_section.clone() }
                            }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        if let Some(href) = &scenario_return {
                            a {
                                class: "fx-btn fx-btn-ghost",
                                href: "{href}",
                                "Back to scenarios"
                            }
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                scenario_pane.set(None);
                                screen.set(Screen::Scenarios);
                            },
                            "Close"
                        }
                    }
                }
            }
            if !scenario_pane_open {
                { lookup("Scenario", "Open scenario", scenario_text, scenario_id) }
                if let Some(id) = &open_scenario {
                    div { key: "mfg-scenario-{id}-{stamp}",
                        ScenarioView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_scenario_section.clone() }
                    }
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
                                OrderView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_order_section.map(str::to_owned) }
                            }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                order_pane.set(None);
                                screen.set(Screen::OrderList);
                            },
                            "Back to work orders"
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
                        OrderView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_order_section.map(str::to_owned) }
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
            div { key: "{active.key()}-{stamp}-{stock_key}",
                InitialStockView { port: view.clone(), slug: slug.clone(), selection: open_stock_selection.clone() }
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
        Screen::RoleChoice => rsx! {
            match &open_role {
                Some(role) if role.company == role_company => rsx! {
                    div { key: "{stamp}-{Screen::RoleChoice.key()}-{role.company}-{role.next}-{role.changed}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}-{stamp}",
                        section { class: "mfg-card", aria_label: "Manufacturing work role link unavailable",
                            h2 { class: "mfg-h2", "Work role link unavailable" }
                            p { class: "mfg-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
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
                    onclick: move |_| {
                        spec_pane.set(None);
                        scenario_pane.set(None);
                        order_pane.set(None);
                        screen.set(tab);
                    },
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
        Entry, Gate, InitialSelection, Link, Screen, account_login_href, clean_id, detail_stamp, entry_for,
        entry_screen, follow, gate, id_ok, login_expired, login_next, login_path, order_section,
        port_key, role_row_key,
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
            Entry::Link(Link::Spec("spec1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/manufacturing/acme/scenario/scen1".to_owned())
            ),
            Entry::Link(Link::Scenario("scen1".to_owned(), "overview"))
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
            Some((Screen::Spec, Some(Link::Spec("spec2".to_owned(), "overview"))))
        );
        let next_scenario =
            entry_for("acme", Some("/manufacturing/acme/scenario/scen1".to_owned()));
        assert_eq!(
            follow(&second, &next_scenario),
            Some((Screen::Scenario, Some(Link::Scenario("scen1".to_owned(), "overview"))))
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
            Some((Screen::Spec, Some(Link::Spec("spec1".to_owned(), "overview"))))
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
        assert!(mount.contains("Back to work orders"));
        assert!(!mount.contains("let pane_return"));
        assert!(!mount.contains("let spec_return"));
        assert!(!mount.contains("\"/holdings/{slug}/production/manufacturing\""));
        assert!(mount.contains("return sign_in_required(raw);"));
        assert!(source.contains("next: next,"));
        let pane_at = mount.find("mfg-order-pane-{id}").expect("pane record");
        let port_at = mount.find("HttpManufacturingPort::new").expect("scoped port");
        assert!(port_at < pane_at);
    }

    #[test]
    fn spec_and_scenario_pane_overlay_uses_shared_drawer_and_preserves_list_context() {
        let spec_pane = Entry::Link(Link::SpecPane("spec1".to_owned(), "overview"));
        let scenario_pane = Entry::Link(Link::ScenarioPane("scn1".to_owned(), "overview"));
        for (raw, pane, screen) in [
            (
                "/holdings/acme/@record/production/manufacturing/records/manufacturing_spec/spec1/overview",
                &spec_pane,
                Screen::Spec,
            ),
            (
                "/holdings/acme/@record/production/planning/records/planning_scenario/scn1/overview",
                &scenario_pane,
                Screen::Scenario,
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), *pane, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                screen,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/production/manufacturing/records/manufacturing_spec/spec%3A1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::SpecPane("spec:1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/production/planning/records/planning_scenario/scn%3A1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::ScenarioPane("scn:1".to_owned(), "overview"))
        );
        for raw in [
            "/holdings/other/@record/production/manufacturing/records/manufacturing_spec/spec1/overview",
            "/holdings/other/@record/production/planning/records/planning_scenario/scn1/overview",
            "/holdings/acme/@record/production/manufacturing/records/manufacturing_spec/spec1/history",
            "/holdings/acme/@record/production/planning/records/planning_scenario/scn%2F1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(
            follow(&root, &spec_pane),
            Some((Screen::Spec, Some(Link::SpecPane("spec1".to_owned(), "overview"))))
        );
        assert_eq!(
            follow(&spec_pane, &scenario_pane),
            Some((
                Screen::Scenario,
                Some(Link::ScenarioPane("scn1".to_owned(), "overview"))
            ))
        );
        assert_eq!(follow(&scenario_pane, &root), Some((Screen::Home, None)));
        let source = include_str!("manufacturing.rs");
        let start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("Link::SpecPane(id, _)"));
        assert!(mount.contains("Link::ScenarioPane(id, _)"));
        assert!(mount.contains("spec_pane.set(Some(id))"));
        assert!(mount.contains("scenario_pane.set(Some(id))"));
        assert!(mount.contains("class: \"fx-backdrop\""));
        assert!(mount.contains("class: \"fx-drawer\""));
        assert!(mount.contains("aria_label: \"Specification\""));
        assert!(mount.contains("aria_label: \"Scenario\""));
        assert!(mount.contains("NamedKey::Escape"));
        assert!(mount.contains("screen.set(Screen::Specs)"));
        assert!(mount.contains("screen.set(Screen::Scenarios)"));
        assert!(mount.contains("mfg-spec-pane-{id}-{stamp}"));
        assert!(mount.contains("mfg-spec-pane-list-{stamp}"));
        assert!(mount.contains("mfg-scenario-pane-{id}-{stamp}"));
        assert!(mount.contains("mfg-scenario-pane-list-{stamp}"));
        assert!(mount.contains("SpecsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("ScenariosView { port: view.clone(), slug: slug.clone() }"));
        assert!(!mount.contains("\"/holdings/{slug}/production/manufacturing\""));
        assert!(mount.contains("\"/holdings/{slug}/production/planning\""));
        assert!(mount.contains("Back to specifications"));
        assert!(mount.contains("Back to scenarios"));
        let nav_at = mount.find("Manufacturing screens").expect("nav");
        let nav = &mount[nav_at..];
        assert!(nav.contains("spec_pane.set(None);"));
        assert!(nav.contains("scenario_pane.set(None);"));
        assert!(nav.contains("order_pane.set(None);"));
        assert!(nav.contains("screen.set(tab)"));
        let pane_at = mount.find("mfg-spec-pane-{id}").expect("spec pane record");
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
            "/holdings/other/branches/main/production%2Fmanufacturing/settings/posting",
            "/holdings/other/branches/main/production/manufacturing%2Fsettings/posting",
            "/holdings/other/branches/main/production/manufacturing/settings%2Fposting",
            "/holdings/other/branches/main/production%5Cmanufacturing/settings/posting",
            "/holdings/other%2Fproduction/manufacturing/settings/posting",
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
    fn posting_settings_fails_closed_on_branch_and_department_scope() {
        for raw in [
            "/holdings/acme/branches/main/production/manufacturing/settings/posting",
            "/holdings/acme/departments/ops/production/manufacturing/settings/posting",
            "/holdings/acme/branches/main/departments/ops/production/manufacturing/settings/posting",
            "/holdings/acme/branches/main/@record/production/manufacturing/settings/posting",
            "/holdings/acme/branches/main/departments/ops/@record/production/manufacturing/settings/posting",
            "/holdings/acme/branches/main/production/manufacturing/settings",
            "/holdings/acme/branches/main/departments/ops/production/manufacturing/settings/posting?tag=one#profile",
            "/holdings/other/branches/main/production/manufacturing/settings/posting",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Home,
                "{raw}"
            );
        }
        let posting = entry_for(
            "acme",
            Some("/holdings/acme/production/manufacturing/settings/posting".to_owned()),
        );
        assert_eq!(posting, Entry::Link(Link::PostingSettings));
        let scoped = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/production/manufacturing/settings/posting".to_owned()),
        );
        assert_eq!(follow(&posting, &scoped), None);
        assert_eq!(
            follow(&scoped, &posting),
            Some((
                Screen::PostingSettings,
                Some(Link::PostingSettings)
            ))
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
    fn standalone_planning_product_query_opens_scenarios_fail_closed() {
        for raw in [
            "/?product=planning",
            "?product=planning",
            "/product-entry?product=planning",
            "/dom?product=planning",
            "/blitz?product=planning",
            "/dom/product-entry?product=planning",
            "/blitz/product-entry?product=planning",
            "/?product=%70lanning",
            "/?company=evil&role=admin&product=planning",
            "/?product=planning&tab=lines",
            "/?product=planning#top",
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
        let planning = entry_for("acme", Some("/?product=planning".to_owned()));
        assert_eq!(
            follow(&root, &planning),
            Some((Screen::Scenarios, Some(Link::Planning)))
        );
        assert_eq!(follow(&planning, &root), Some((Screen::Home, None)));
        for raw in [
            "/?product=manufacturing",
            "/?product=bogus",
            "/?product=Planning",
            "/?product=PLANNING",
            "/?product=planning%20",
            "/?product=plan",
            "/?product=",
            "/?other=planning",
            "/",
            "/product-entry",
            "/manufacturing/acme?product=planning",
            "/holdings/other/production/planning",
        ] {
            assert_ne!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Planning),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/?product=bogus".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/other?product=planning".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/?product=planning&product=planning",
            "/?product=planning&product=manufacturing",
            "/?product&product=planning",
            "/?product=manufacturing&product=planning",
            "/product-entry?product=planning&product=planning",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("manufacturing.rs");
        let start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let scenarios_at = mount.find("ScenariosView").expect("scenarios");
        assert!(gate_at < scenarios_at);
        assert!(mount.contains("Some(Link::Planning)"));
        assert_eq!(
            entry_for("", Some("/?product=planning".to_owned())),
            Entry::Nav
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
    fn login_alias_is_exact_and_reaches_the_form_without_a_scope() {
        assert!(login_path(Some("/login")));
        assert!(login_path(Some("/login?reason=sign_in")));
        assert!(login_path(Some(
            "/login?next=%2Fmanufacturing%2Facme%2Forder%2Ford1#top"
        )));
        assert!(login_path(Some("/login?connection=not-a-directory")));
        for route in [
            "/login/",
            "/loginx",
            "/LOGIN",
            "/login/extra",
            "/manufacturing/acme/login",
            "/manufacturing/other/login",
            "/holdings/acme/production/manufacturing/login",
            "/holdings/other/production/manufacturing/login",
            "",
            "/",
        ] {
            assert!(!login_path(Some(route)), "{route}");
        }
        assert!(!login_path(None));
        assert_eq!(
            entry_for("acme", Some("/manufacturing/other/spec/spec1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/manufacturing/other/login".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/production/manufacturing/ord1".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn login_alias_unwraps_next_and_marks_session_expired() {
        let signed_in = "/login?reason=sign_in&next=%2Fmanufacturing%2Facme%2Forder%2Ford1";
        assert_eq!(
            login_next(Some(signed_in)).as_deref(),
            Some("/manufacturing/acme/order/ord1")
        );
        assert_eq!(login_expired(Some(signed_in)), Some(true));
        assert_eq!(
            login_next(Some("/login?next=%2Fmanufacturing%2Facme&reason=sign_in")).as_deref(),
            Some("/manufacturing/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fmanufacturing%2Facme#top")).as_deref(),
            Some("/manufacturing/acme")
        );
        assert_eq!(
            login_next(Some("/login?n%65xt=%2Fmanufacturing%2Facme")).as_deref(),
            Some("/manufacturing/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fmanufacturing%2Facme%23top")).as_deref(),
            Some("/manufacturing/acme#top")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fmanufacturing%2Facme%3Ftab%3Dlines")).as_deref(),
            Some("/manufacturing/acme?tab=lines")
        );
        assert_eq!(
            login_next(Some("/manufacturing/acme/order/ord1")).as_deref(),
            Some("/manufacturing/acme/order/ord1")
        );
        assert_eq!(
            login_expired(Some("/manufacturing/acme?reason=sign_in")),
            None
        );
        assert_eq!(login_next(Some("/login")), None);
        assert_eq!(login_next(Some("/login?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login?next=")), None);
        assert_eq!(login_next(Some("/login#next=%2Fmanufacturing%2Facme")), None);
        assert_eq!(
            login_next(Some("/login?next=%2Fmanufacturing%2Facme&next=%2Flogin")),
            None
        );
        assert_eq!(
            login_expired(Some(
                "/login?reason=sign_in&reason=other&next=%2Fmanufacturing%2Facme"
            )),
            None
        );
        assert_eq!(login_expired(Some("/login?reason=other")), None);
        assert_eq!(login_expired(Some("/login")), None);
        assert_eq!(login_next(None), None);
        assert_eq!(login_expired(None), None);
        let evil = login_next(Some("/login?next=https%3A%2F%2Fevil.example%2Flogin"))
            .expect("decoded next");
        assert_eq!(evil, "https://evil.example/login");
        assert!(!erpx_ui::valid_return_path(&evil));
        let blocked =
            login_next(Some("/login?next=%2Flogin%3Fnext%3D%252Fmanufacturing%252Facme"))
                .expect("decoded next");
        assert_eq!(blocked, "/login?next=%2Fmanufacturing%2Facme");
        assert_eq!(
            account_login_href(Some(blocked)),
            "https://account-dev-erpx.jesadakorn.com/login"
        );
    }

    #[test]
    fn account_login_href_carries_only_validated_manufacturing_returns() {
        let origin = crate::select::ACCOUNT_ORIGIN;
        assert_eq!(
            account_login_href(Some("/manufacturing/acme/order/ord1".to_owned())),
            format!("{origin}/login?next=/manufacturing/acme/order/ord1")
        );
        assert_eq!(
            account_login_href(Some("/manufacturing/acme/order/ord1?tab=lines".to_owned())),
            format!("{origin}/login?next=/manufacturing/acme/order/ord1%3Ftab%3Dlines")
        );
        assert_eq!(
            account_login_href(login_next(Some(
                "/login?next=%2Fmanufacturing%2Facme%2Forder%2Ford1"
            ))),
            format!("{origin}/login?next=/manufacturing/acme/order/ord1")
        );
        assert_eq!(
            account_login_href(Some(
                "/holdings/acme/production/manufacturing/ord1/overview".to_owned()
            )),
            format!(
                "{origin}/login?next=/holdings/acme/production/manufacturing/ord1/overview"
            )
        );
        for rejected in [
            None,
            Some(String::new()),
            Some("https://evil.example/login".to_owned()),
            Some("//evil.example/login".to_owned()),
            Some("/login".to_owned()),
            Some("/login?next=%2Fmanufacturing%2Facme".to_owned()),
            Some("/sso/authorize".to_owned()),
            Some("/api/auth/sign-in".to_owned()),
            Some("/product-entry".to_owned()),
            Some("/%6cogin".to_owned()),
            Some("/login%2fextra".to_owned()),
            Some("/%73so/authorize".to_owned()),
            Some("/manufacturing/acme/order/ord1?token=secret".to_owned()),
            Some("/manufacturing/acme/order/ord1?code=secret".to_owned()),
            Some("/manufacturing/acme/order/ord1?state=secret".to_owned()),
            Some("/manufacturing/acme/order/ord1?session_token=secret".to_owned()),
            Some("/manufacturing/acme/order/ord1?error=secret".to_owned()),
            Some("/manufacturing/acme/order/ord1?%74oken=secret".to_owned()),
            Some("/manufacturing/acme/order/ord1?Token=secret".to_owned()),
            Some("/has space".to_owned()),
            Some("relative/path".to_owned()),
        ] {
            assert_eq!(
                account_login_href(rejected.clone()),
                format!("{origin}/login"),
                "{rejected:?}"
            );
        }
        assert_eq!(
            account_login_href(Some("/".to_owned())),
            format!("{origin}/login?next=/")
        );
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
        assert!(source.contains("Sign in required"));
        let login_at = mount.find("login_path(raw.as_deref())").expect("login alias");
        assert!(login_at < gate_at && gate_at < port);
        assert!(mount.contains("return sign_in_required(raw);"));
        assert!(source.contains("fn sign_in_required(raw: Option<String>)"));
        let dropped = format!("return{}", "_to");
        assert!(!source.contains(&dropped));
        assert!(source.contains("erpx_ui::Login"));
        assert!(source.contains("live_front_access"));
        assert!(source.contains("account_origin()"));
        assert!(source.contains("next: next,"));
        assert!(source.contains("session_expired: expired,"));
        assert!(source.contains("login_next(raw.as_deref())"));
        assert!(source.contains("account_login_href(next)"));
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
            Entry::Link(Link::Spec("spec9".to_owned(), "overview"))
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
            Some((Screen::Spec, Some(Link::Spec("spec1".to_owned(), "overview"))))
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
        assert!(mount.contains("{Screen::RoleChoice.key()}-{stamp}"));
        assert!(!mount.contains("key: \"mfg-role-choice\","));
        let key_at = mount.find("let key = port_key").expect("port key");
        let memo_at = mount.find("port_memo").expect("memo");
        let port_at = mount.find("HttpManufacturingPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(key_at < memo_at && memo_at < port_at && port_at < view);
    }

    #[test]
    fn order_handoff_rebinds_on_branch_context_change() {
        let main_link = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/production/manufacturing/ord1".to_owned()),
        );
        let east_link = entry_for(
            "acme",
            Some("/holdings/acme/branches/east/production/manufacturing/ord1".to_owned()),
        );
        assert_eq!(main_link, east_link);
        assert_eq!(follow(&main_link, &east_link), None);
        assert_eq!(entry_screen(&main_link), Screen::Order);
        let main_branch = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let east_branch = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("east".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            detail_stamp(&main_branch, Some("u-1")),
            detail_stamp(&east_branch, Some("u-1"))
        );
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
            detail_stamp(&collide, Some("u-1")),
            detail_stamp(&split, Some("u-1"))
        );
        let branch_join = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main-ops".to_owned()),
            Some("x".to_owned()),
        )
        .expect("context");
        let branch_split = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops-x".to_owned()),
        )
        .expect("context");
        assert_ne!(
            detail_stamp(&branch_join, Some("u-1")),
            detail_stamp(&branch_split, Some("u-1"))
        );
        let user_join = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops-u".to_owned()),
        )
        .expect("context");
        assert_ne!(
            detail_stamp(&main_branch, Some("u-1")),
            detail_stamp(&user_join, Some("1"))
        );
        assert_ne!(
            detail_stamp(&main_branch, None),
            detail_stamp(&main_branch, Some(""))
        );
        let source = include_str!("manufacturing.rs");
        let start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let mut seen_stamp = use_signal(|| stamp.clone());"));
        assert!(mount.contains("seen_stamp.read().clone() != stamp"));
        assert!(mount.contains("order_id.set(linked_order.clone());"));
        assert!(mount.contains("order_pane.set(linked_order_pane.clone());"));
        assert!(mount.contains("order_section_hold.set(linked_order_section);"));
        let sync_at = mount.find("let mut seen_stamp").expect("stamp sync");
        let effect_at = mount.find("use_effect").expect("route effect");
        assert!(sync_at < effect_at);
    }

    #[test]
    fn canonical_spec_and_scenario_record_links_open_typed_screens_and_fail_closed() {
        let spec = Entry::Link(Link::Spec("spec1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1",
            "/holdings/acme/production/manufacturing/records/manufacturing_spec/spec1/overview",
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
        let spec_pane = Entry::Link(Link::SpecPane("spec1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/@record/production/manufacturing/records/manufacturing_spec/spec1",
            "/holdings/acme/@record/production/manufacturing/records/manufacturing_spec/spec1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), spec_pane, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Spec,
                "{raw}"
            );
        }
        let scenario = Entry::Link(Link::Scenario("scn1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/production/planning/records/planning_scenario/scn1",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview",
            "/holdings/acme/production/planning/records/planning_scenario/scn1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), scenario, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Scenario,
                "{raw}"
            );
        }
        let scenario_pane = Entry::Link(Link::ScenarioPane("scn1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/@record/production/planning/records/planning_scenario/scn1",
            "/holdings/acme/@record/production/planning/records/planning_scenario/scn1/overview",
            "/holdings/acme/@record/production/planning/records/planning_scenario/scn1?section=overview&tab=lines",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), scenario_pane, "{raw}");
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
            Entry::Link(Link::Spec("spec:1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/planning/records/planning_scenario/scn%3A1".to_owned())
            ),
            Entry::Link(Link::Scenario("scn:1".to_owned(), "overview"))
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
            Some((Screen::Spec, Some(Link::Spec("spec1".to_owned(), "overview"))))
        );
        assert_eq!(
            follow(&root, &spec_pane),
            Some((Screen::Spec, Some(Link::SpecPane("spec1".to_owned(), "overview"))))
        );
        assert_eq!(
            follow(&spec, &scenario),
            Some((Screen::Scenario, Some(Link::Scenario("scn1".to_owned(), "overview"))))
        );
        assert_eq!(
            follow(&scenario, &scenario_pane),
            Some((
                Screen::Scenario,
                Some(Link::ScenarioPane("scn1".to_owned(), "overview"))
            ))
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
        let scenario = Entry::Link(Link::Scenario("scn1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?recordSection=overview",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?tab=lines",
            "/holdings/acme/production/planning/records/planning_scenario/scn1/overview?%72ecordSection=%6fverview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), scenario, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Scenario,
                "{raw}"
            );
        }
        let pane = Entry::Link(Link::ScenarioPane("scn1".to_owned(), "overview"));
        let raw =
            "/holdings/acme/@record/production/planning/records/planning_scenario/scn1/overview?recordSection=overview";
        assert_eq!(entry_for("acme", Some(raw.to_owned())), pane, "{raw}");
        assert_eq!(
            entry_screen(&entry_for("acme", Some(raw.to_owned()))),
            Screen::Scenario,
            "{raw}"
        );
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
            Some((Screen::Scenario, Some(Link::Scenario("scn1".to_owned(), "overview"))))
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

    #[test]
    fn standalone_spec_section_gate_and_section_view_wiring() {
        let spec = Entry::Link(Link::Spec("spec1".to_owned(), "overview"));
        for raw in [
            "/manufacturing/acme/spec/spec1",
            "/manufacturing/acme/spec/spec1?recordSection=overview",
            "/manufacturing/acme/spec/spec1?section=overview&tab=lines",
            "/manufacturing/acme/spec/spec1?%72ecordSection=%6fverview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), spec, "{raw}");
            assert_eq!(entry_screen(&spec), Screen::Spec, "{raw}");
        }
        for raw in [
            "/manufacturing/acme/spec/spec1/history",
            "/manufacturing/acme/spec/spec1/overview",
            "/manufacturing/acme/spec/spec1?recordSection=history",
            "/manufacturing/acme/spec/spec1?section=history",
            "/manufacturing/acme/spec/spec1?recordSection=Overview",
            "/manufacturing/acme/spec/spec1?recordSection=overview&section=overview",
            "/manufacturing/acme/spec/spec1?recordSection=",
            "/manufacturing/acme/spec/spec1?recordSection=%zz",
            "/manufacturing/other/spec/spec1",
            "/manufacturing/other/spec/spec1?recordSection=overview",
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
            Some((Screen::Spec, Some(Link::Spec("spec1".to_owned(), "overview"))))
        );
        let foreign = entry_for(
            "acme",
            Some("/manufacturing/other/spec/spec1".to_owned()),
        );
        assert_eq!(follow(&spec, &foreign), None);
        let source = include_str!("manufacturing.rs");
        let view_start = source.find("fn SpecView").expect("spec view");
        let view_end =
            source[view_start..].find("fn ScenariosView").expect("next view") + view_start;
        let view = &source[view_start..view_end];
        assert!(view.contains("SpecRecordSection(port.0, slug, id, section)"));
        assert!(!view.contains("SpecRecord(port"));
        let mount_start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let mount_end =
            source[mount_start..].find("#[cfg(test)]").expect("tests") + mount_start;
        let mount = &source[mount_start..mount_end];
        assert!(mount.contains("spec_section_hold.set(match &link"));
        assert!(mount.contains("Link::Spec(_, section)"));
        assert_eq!(
            mount.matches("section: open_spec_section.clone()").count(),
            2
        );
    }

    #[test]
    fn standalone_planning_scenario_section_gate_and_section_view_wiring() {
        let scenario = Entry::Link(Link::Scenario("scn1".to_owned(), "overview"));
        for raw in [
            "/manufacturing/acme/scenario/scn1",
            "/manufacturing/acme/scenario/scn1?recordSection=overview",
            "/manufacturing/acme/scenario/scn1?section=overview&tab=lines",
            "/manufacturing/acme/scenario/scn1?%72ecordSection=%6fverview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), scenario, "{raw}");
            assert_eq!(entry_screen(&scenario), Screen::Scenario, "{raw}");
        }
        for raw in [
            "/manufacturing/acme/scenario/scn1/history",
            "/manufacturing/acme/scenario/scn1/overview",
            "/manufacturing/acme/scenario/scn1?recordSection=history",
            "/manufacturing/acme/scenario/scn1?section=history",
            "/manufacturing/acme/scenario/scn1?recordSection=Overview",
            "/manufacturing/acme/scenario/scn1?recordSection=overview&section=overview",
            "/manufacturing/acme/scenario/scn1?recordSection=",
            "/manufacturing/acme/scenario/scn1?recordSection=%zz",
            "/manufacturing/other/scenario/scn1",
            "/manufacturing/other/scenario/scn1?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(
            follow(&root, &scenario),
            Some((
                Screen::Scenario,
                Some(Link::Scenario("scn1".to_owned(), "overview"))
            ))
        );
        let foreign = entry_for(
            "acme",
            Some("/manufacturing/other/scenario/scn1".to_owned()),
        );
        assert_eq!(follow(&scenario, &foreign), None);
        let source = include_str!("manufacturing.rs");
        let view_start = source.find("fn ScenarioView").expect("scenario view");
        let view_end =
            source[view_start..].find("fn RecommendationView").expect("next view") + view_start;
        let view = &source[view_start..view_end];
        assert!(view.contains("ScenarioRecordSection(port.0, slug, id, section)"));
        assert!(!view.contains("ScenarioRecord(port"));
        let mount_start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let mount_end =
            source[mount_start..].find("#[cfg(test)]").expect("tests") + mount_start;
        let mount = &source[mount_start..mount_end];
        assert!(mount.contains("scenario_section_hold.set(match &link"));
        assert!(mount.contains("Link::Scenario(_, section)"));
        assert_eq!(
            mount.matches("section: open_scenario_section.clone()").count(),
            2
        );
    }

    #[test]
    fn initial_stock_links_open_typed_screens_and_fail_closed_on_foreign_or_malformed() {
        let list = Entry::Link(Link::InitialStock(InitialSelection::default()));
        for raw in [
            "/holdings/acme/production/manufacturing/settings/initial-stock",
            "/holdings/acme/@record/production/manufacturing/settings/initial-stock",
            "/holdings/acme/branches/main/production/manufacturing/settings/initial-stock",
            "/holdings/acme/branches/main/@record/production/manufacturing/settings/initial-stock",
            "/manufacturing/acme/initial-stock",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), list, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::InitialStock,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/production/manufacturing/settings/initial-stock?warehouseId=w1&productId=p1&countDate=2026-12-31".to_owned())),
            Entry::Link(Link::InitialStock(InitialSelection {
                warehouse_id: Some("w1".to_owned()),
                product_id: Some("p1".to_owned()),
                count_date: Some("2026-12-31".to_owned()),
            }))
        );
        let record = Entry::Link(Link::InitialStockRecord("stk1".to_owned()));
        for raw in [
            "/holdings/acme/production/manufacturing/settings/initial-stock/stk1",
            "/holdings/acme/@record/production/manufacturing/settings/initial-stock/stk1",
            "/holdings/acme/branches/main/production/manufacturing/settings/initial-stock/stk1",
            "/holdings/acme/branches/main/@record/production/manufacturing/settings/initial-stock/stk1",
            "/manufacturing/acme/initial-stock/stk1",
            "/manufacturing/acme/initial-stock/stk1?recordSection=overview",
            "/manufacturing/acme/initial-stock/stk1?tab=lines",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), record, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::InitialStockRecord,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/production/manufacturing/settings/initial-stock/stk%3A1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::InitialStockRecord("stk:1".to_owned()))
        );
        for raw in [
            "/holdings/other/production/manufacturing/settings/initial-stock",
            "/holdings/other/production/manufacturing/settings/initial-stock/stk1",
            "/holdings/other/@record/production/manufacturing/settings/initial-stock/stk1",
            "/holdings/ACME/production/manufacturing/settings/initial-stock/stk1",
            "/holdings//production/manufacturing/settings/initial-stock/stk1",
            "/holdings/acme/production/manufacturing/settings/initial-stock/stk1/overview",
            "/holdings/acme/production/manufacturing/settings/initial-stock/has space",
            "/holdings/acme/production/manufacturing/settings/initial-stock/stk%2F1",
            "/holdings/acme/production/manufacturing/settings/initial-stock/stk1?recordSection=history",
            "/holdings/acme/production/manufacturing/settings/initial-stock/",
            "/manufacturing/other/initial-stock/stk1",
            "/manufacturing/acme/initial-stock/stk1/extra",
            "/manufacturing/acme/initial-stock/stk1?recordSection=history",
            "/manufacturing/acme/initial-stock/stk1?recordSection=%zz",
            "/manufacturing/acme/initial-stock/stk1?recordSection=overview&recordSection=overview",
            "/holdings/acme/departments/ops/production/manufacturing/settings/initial-stock",
            "/holdings/acme/departments/ops/production/manufacturing/settings/initial-stock/stk1",
            "/holdings/acme/branches/main/departments/ops/production/manufacturing/settings/initial-stock",
            "/holdings/acme/branches/main/departments/ops/production/manufacturing/settings/initial-stock/stk1",
            "/holdings/acme/branches/main/production/manufacturing/settings/initial-stock/stk1?recordSection=history",
            "/holdings/acme/production/manufacturing/settings/initial-stock?warehouseId=w1&warehouseId=w2",
            "/holdings/acme/production/manufacturing/settings/initial-stock?warehouseId=",
            "/holdings/acme/production/manufacturing/settings/initial-stock?countDate=2026-02-30",
            "/manufacturing/acme/initial-stock?warehouseId=w1&warehouseId=w1",
            "/manufacturing/acme/initial-stock?warehouseId=w1&%77arehouseId=w2",
            "/manufacturing/acme/initial-stock?productId=bad%2Fitem",
            "/manufacturing/acme/initial-stock?countDate=2026-11-31",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(
            follow(&root, &list),
            Some((Screen::InitialStock, Some(Link::InitialStock(InitialSelection::default()))))
        );
        assert_eq!(
            follow(&list, &record),
            Some((
                Screen::InitialStockRecord,
                Some(Link::InitialStockRecord("stk1".to_owned()))
            ))
        );
        assert_eq!(follow(&record, &list), Some((Screen::InitialStock, Some(Link::InitialStock(InitialSelection::default())))));
        assert_eq!(follow(&record, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&record, &record), None);
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/production/manufacturing/settings/initial-stock/stk1".to_owned()),
        );
        assert_eq!(follow(&record, &foreign), None);
        assert_eq!(
            follow(&foreign, &record),
            Some((
                Screen::InitialStockRecord,
                Some(Link::InitialStockRecord("stk1".to_owned()))
            ))
        );
        assert_eq!(entry_screen(&foreign), Screen::Home);
    }

    #[test]
    fn production_index_opens_home_only_in_the_matching_workspace() {
        for raw in [
            "/holdings/acme/production",
            "/holdings/acme/production?tab=lines",
            "/holdings/acme/@record/production",
            "/holdings/acme/production/manufacturing",
            "/holdings/acme/@record/production/manufacturing",
            "/manufacturing/acme",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Home,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/production",
            "/holdings/other/@record/production",
            "/holdings/%61cme/production",
            "/holdings/other/production/manufacturing",
            "/holdings/other/@record/production/manufacturing",
            "/holdings/ACME/production",
            "/manufacturing/other",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw.to_owned()))),
                Screen::Home,
                "{raw}"
            );
        }
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/production/xyz".to_owned())
            ),
            Entry::Nav
        );
        let index = entry_for("acme", Some("/holdings/acme/production".to_owned()));
        let foreign = entry_for("acme", Some("/holdings/other/production".to_owned()));
        let order = entry_for(
            "acme",
            Some("/holdings/acme/production/manufacturing/ord1".to_owned()),
        );
        assert_eq!(follow(&index, &foreign), None);
        assert_eq!(follow(&foreign, &index), Some((Screen::Home, None)));
        assert_eq!(follow(&index, &index), None);
        assert_eq!(follow(&order, &foreign), None);
        assert_eq!(
            follow(&foreign, &order),
            Some((
                Screen::Order,
                Some(Link::OrderSection("ord1".to_owned(), "overview"))
            ))
        );
    }

    #[test]
    fn standalone_order_section_gate_and_section_view_wiring() {
        let section = Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"));
        for raw in [
            "/manufacturing/acme/order/ord1/overview",
            "/manufacturing/acme/order/ord1?recordSection=overview",
            "/holdings/acme/production/manufacturing/ord1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), section, "{raw}");
            assert_eq!(entry_screen(&section), Screen::Order, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some("/manufacturing/acme/order/ord1/history".to_owned())),
            Entry::Unavailable
        );
        let plain = entry_for("acme", Some("/manufacturing/acme/order/ord1".to_owned()));
        assert_eq!(
            follow(&plain, &section),
            Some((
                Screen::Order,
                Some(Link::OrderSection("ord1".to_owned(), "overview"))
            ))
        );
        let next = entry_for("acme", Some("/manufacturing/acme/order/ord2/overview".to_owned()));
        assert_eq!(
            follow(&section, &next),
            Some((
                Screen::Order,
                Some(Link::OrderSection("ord2".to_owned(), "overview"))
            ))
        );
        let source = include_str!("manufacturing.rs");
        let view_start = source.find("fn OrderView").expect("order view");
        let view_end =
            source[view_start..].find("fn OrdersView").expect("next view") + view_start;
        let view = &source[view_start..view_end];
        assert!(view.contains("OrderRecordSection(port.0, slug, id, section)"));
        assert!(!view.contains("OrderRecord(port"));
        let mount_start = source.find("pub fn ManufacturingStandalone").expect("mount");
        let mount_end =
            source[mount_start..].find("#[cfg(test)]").expect("tests") + mount_start;
        let mount = &source[mount_start..mount_end];
        assert_eq!(
            mount
                .matches("section: open_order_section.map(str::to_owned)")
                .count(),
            2
        );
        assert!(mount.contains(
            "mfg-order-{id}-{open_order_section.unwrap_or_default()}-{stamp}"
        ));
        assert!(mount.contains(
            "mfg-order-pane-{id}-{open_order_section.unwrap_or_default()}-{stamp}"
        ));
    }

    #[test]
    fn launch_and_work_role_links_validate_company_next_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fproduction%2Fmanufacturing%2Ford1%2Foverview";
        let role = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/production/manufacturing/ord1/overview".to_owned(),
            changed: false,
        }));
        for raw in [
            format!("/launch?companyId=co-acme&next={next}"),
            format!("/choose-work-role?companyId=co-acme&next={next}"),
            format!("/launch?companyId=co-acme&next={next}&extra=1#frag"),
        ] {
            assert_eq!(entry_for("acme", Some(raw.clone())), role, "{raw}");
            assert_eq!(
                entry_screen(&entry_for("acme", Some(raw))),
                Screen::RoleChoice
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/production/manufacturing/ord1/overview".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fproduction%2Fmanufacturing%2Ford1%2Foverview%3FrecordSection%3Doverview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/production/manufacturing/ord1/overview?recordSection=overview"
                    .to_owned(),
                changed: false,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch".to_owned())
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/home".to_owned(),
                changed: false,
            }))
        );
        for raw in ["/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%3Ftoken%3Dsecret"] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/home".to_owned(),
                    changed: false,
                })),
                "tainted next must drop to holding home: {raw}"
            );
        }
        for raw in [
            "/launch".to_owned(),
            "/launch?companyId=co-acme".to_owned(),
            "/launch?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/launch/extra?companyId=co-acme&next={next}"),
            format!("/launch/?companyId=co-acme&next={next}"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/launch?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=%2Fchoose-work-role".to_owned(),
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2F%zz".to_owned(),
            "/choose-work-role/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
            "/holdings/acme/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/manufacturing/acme/choose-work-role?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed launch link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/launch?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(
            follow(&root, &role),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/production/manufacturing/ord1/overview".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&role, &role), None);
        let second = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/home".to_owned(),
            changed: true,
        }));
        assert_eq!(
            follow(&role, &second),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/home".to_owned(),
                    changed: true,
                }))
            ))
        );
        let foreign = entry_for(
            "acme",
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&role, &foreign), None);
        assert_eq!(entry_screen(&foreign), Screen::Home);
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "mfg-role-choice");
        assert_eq!(Screen::RoleChoice.label(), "Work role");
        let option = crate::role_choice::RoleOption {
            id: "as-1".to_owned(),
            version: 2,
            label: "Owner".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        assert_ne!(
            role_row_key("co-acme", &option),
            role_row_key("co-other", &option)
        );
        let source = include_str!("manufacturing.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("role.next.split('/').nth(2) != Some(slug)"));
        assert!(production.contains("launch_path(&confirm_company, &confirm_next)"));
        assert!(production.contains("go(&path)"));
        let start = source
            .find("pub fn ManufacturingStandalone")
            .expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("HttpRolePort::new"));
        assert!(mount.contains("RoleChoiceView { port: RoleWrap(role_port.clone())"));
        assert!(mount.contains("role.company == role_company"));
        assert!(mount.contains("return sign_in_required(raw);"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_at = mount.find("role.company == role_company").expect("role gate");
        assert!(gate_at < role_at);
        let role_port_at = mount.find("HttpRolePort::new").expect("role port");
        assert!(gate_at < role_port_at);
    }

    #[test]
    fn scoped_holdings_launch_preserves_nested_order_detail_and_denies_unsupported() {
        let section = Entry::Link(Link::OrderSection("ord1".to_owned(), "overview"));
        let pane = Entry::Link(Link::OrderPane("ord1".to_owned(), "overview"));
        for raw in [
            "/holdings/acme/branches/main/production/manufacturing/ord1/overview",
            "/holdings/acme/departments/ops/production/manufacturing/ord1/overview",
            "/holdings/acme/branches/main/departments/ops/production/manufacturing/ord1/overview",
            "/holdings/acme/branches/main/production/manufacturing/ord1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), section, "{raw}");
        }
        for raw in [
            "/holdings/acme/branches/main/@record/production/manufacturing/ord1/overview",
            "/holdings/acme/departments/ops/@record/production/manufacturing/ord1?recordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), pane, "{raw}");
        }
        let next = "/holdings/acme/branches/main/production/manufacturing/ord1/overview";
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fproduction%2Fmanufacturing%2Ford1%2Foverview"
                        .to_owned(),
                )
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: next.to_owned(),
                changed: false,
            }))
        );
        assert_eq!(entry_for("acme", Some(next.to_owned())), section);
        for raw in [
            "/holdings/acme/branches/main/production/manufacturing/ord1/history",
            "/holdings/acme/branches/main/production/manufacturing/ord1/overview?recordSection=history",
            "/holdings/other/branches/main/production/manufacturing/ord1/overview",
            "/holdings/acme/branches//production/manufacturing/ord1/overview",
            "/holdings/acme/branches/ma%2Fy/production/manufacturing/ord1/overview",
            "/holdings/acme/branches/main/production/manufacturing/settings/posting",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fproduction%2Fmanufacturing%2Ford1%2Fhistory",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fproduction%2Fmanufacturing%2Fsettings%2Fposting",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        assert_eq!(
            follow(&root, &section),
            Some((
                Screen::Order,
                Some(Link::OrderSection("ord1".to_owned(), "overview"))
            ))
        );
        assert_eq!(follow(&section, &pane), Some((Screen::Order, Some(Link::OrderPane("ord1".to_owned(), "overview")))));
    }

    #[test]
    fn foreign_production_unknown_segment_fails_closed_and_recommendation_query_is_validated() {
        for raw in [
            "/holdings/other/production/xyz",
            "/holdings/other/@record/production/xyz",
            "/holdings/other/branches/main/production/xyz",
            "/holdings/other/production/manufacturingx",
            "/holdings//production/xyz",
            "/holdings/other/branches/%zz/production/xyz",
            "/holdings/other/branches//production/manufacturingx",
            "/holdings/other/departments/%zz/production/xyz",
            "/holdings/other/branches/main/departments/%zz/production/xyz",
            "/holdings/other/branches/%zz/production",
            "/holdings/other/branches/main/departments/%zz/production",
            "/holdings/other/departments/%zz/production",
            "/holdings/other/junk/production",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/production/xyz".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/production/xyz".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/holdings/acme/branches/%zz/production/xyz",
            "/holdings/acme/branches//production/manufacturingx",
            "/holdings/acme/departments/%zz/production/xyz",
            "/holdings/acme/branches/main/departments/%zz/production/xyz",
            "/holdings/acme/branches/%zz/production",
            "/holdings/acme/junk/production",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        let recommendation = Entry::Link(Link::Recommendation("rec1".to_owned()));
        for raw in [
            "/manufacturing/acme/recommendation/rec1",
            "/manufacturing/acme/recommendation/rec1?recordSection=overview",
            "/manufacturing/acme/recommendation/rec1?tab=review",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), recommendation, "{raw}");
        }
        for raw in [
            "/manufacturing/acme/recommendation/rec1?recordSection=history",
            "/manufacturing/acme/recommendation/rec1?recordSection=%zz",
            "/manufacturing/acme/recommendation/rec1?recordSection=overview&section=overview",
            "/manufacturing/acme/recommendation/rec1?recordSection=",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let root = entry_for("acme", Some("/manufacturing/acme".to_owned()));
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/production/xyz".to_owned()),
        );
        assert_eq!(follow(&root, &foreign), None);
        assert_eq!(follow(&foreign, &root), Some((Screen::Home, None)));
        assert_eq!(
            follow(&foreign, &recommendation),
            Some((
                Screen::Recommendation,
                Some(Link::Recommendation("rec1".to_owned()))
            ))
        );
    }

    #[test]
    fn standalone_section_route_opens_planning_behind_existing_gates() {
        let route =
            crate::select::section_route(crate::select::Product::Manufacturing, "planning");
        assert_eq!(route.as_deref(), Some("/?product=planning"));
        let entry = super::entry_for("acme", route.clone());
        assert_eq!(entry, super::Entry::Link(super::Link::Planning));
        assert_eq!(super::entry_screen(&entry), super::Screen::Scenarios);
        assert_eq!(super::entry_for("", route), super::Entry::Nav);
        assert_eq!(
            crate::select::section_route(crate::select::Product::Manufacturing, "manufacturing"),
            None
        );
        let source = include_str!("manufacturing.rs");
        assert!(
            source.contains("standalone_section_route(crate::select::Product::Manufacturing)")
        );
    }
}
