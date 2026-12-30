use std::sync::Arc;

use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap, go,
    landing_path, pick_still_valid, role_query, roles_revoked, select_and_store_validated,
    visible_options,
};
use crate::select::{Gate, gate, record_section_query_ok};
use dioxus::prelude::*;
use erpx_assets_product_ui::{
    AssetListInitial, AssetRecord, AssetsHome, AssetsPort, FinancialList, FinancialRecord,
    HttpAssetsPort, PlanList, PlanRecord, WorkRecord, record_sections,
};
use erpx_assets_product_ui::screens::WorkListStatus;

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
    RoleChoice,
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
            Screen::RoleChoice => "ast-role-choice",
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
            Screen::RoleChoice => "Work role",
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

fn segment_id(text: &str) -> Option<String> {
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

fn nav_ok(raw: &str) -> bool {
    pct_decode(raw).is_some_and(|decoded| {
        if !erpx_ui::valid_return_path(raw) {
            return false;
        }
        let end = decoded.find(['?', '#']).unwrap_or(decoded.len());
        let parts: Vec<&str> = decoded[..end].split('/').collect();
        let scope_at = |index: usize, name: &str| {
            parts.get(index) == Some(&name)
                && parts.get(index + 1).is_some_and(|id| !id.is_empty())
        };
        let slot = if parts.get(1) != Some(&"holdings") {
            None
        } else if parts.get(3) == Some(&"@record") {
            Some(3)
        } else if (scope_at(3, "branches") || scope_at(3, "departments"))
            && parts.get(5) == Some(&"@record")
        {
            Some(5)
        } else if scope_at(3, "branches")
            && scope_at(5, "departments")
            && parts.get(7) == Some(&"@record")
        {
            Some(7)
        } else {
            None
        };
        let checked = match slot {
            Some(at)
                if (parts.get(at + 1) == Some(&"services")
                    && parts.get(at + 2) == Some(&"assets"))
                    || matches!(parts.get(at + 1), Some(&"assets") | Some(&"maintenance")) =>
            {
                let mut copy = parts.clone();
                copy[at] = "record";
                format!("{}{}", copy.join("/"), &decoded[end..])
            }
            _ => decoded.clone(),
        };
        erpx_ui::safe_nav_href(&checked)
    })
}

fn section_query_ok(kind: &str, raw: &str) -> bool {
    let allowed = record_sections(kind);
    record_section_query_ok(raw, &allowed)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Asset(String),
    Work(String),
    Plan(String),
    FinancialAsset(String),
    Register(String),
    WorkList(String),
    PlanList,
    FinancialList,
    RoleChoice(RoleEntry),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Unavailable,
}

fn launch_path_ok(path: &str) -> bool {
    matches!(path, "/launch" | "/dom/launch" | "/blitz/launch")
}

fn launch_params(query: Option<&str>) -> Option<(String, String)> {
    let query = query?;
    let mut company: Option<String> = None;
    let mut next: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode_key(key);
        match key.as_str() {
            "companyId" => {
                if company.is_some() {
                    return None;
                }
                company = Some(pct_decode_once(&value.replace('+', " "))?);
            }
            "next" => {
                if next.is_some() {
                    return None;
                }
                next = Some(pct_decode_once(&value.replace('+', " "))?);
            }
            _ => {}
        }
    }
    match (company, next) {
        (Some(company), Some(next)) => Some((company, next)),
        _ => None,
    }
}

fn launch_company_ok(company: &str) -> bool {
    !company.is_empty()
        && company.len() <= 128
        && company.trim() == company
        && !company
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn launch_company(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    if !launch_path_ok(path) {
        return None;
    }
    let (company, _) = launch_params(query)?;
    launch_company_ok(&company).then_some(company)
}

fn link_company_ok(raw: Option<&str>, company: &str) -> bool {
    let Some(raw) = raw else {
        return true;
    };
    let Some(query) = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query)
    else {
        return true;
    };
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if !decode_key(key).eq_ignore_ascii_case("companyId") {
            continue;
        }
        if found.is_some() {
            return false;
        }
        let Some(value) = pct_decode(&value.replace('+', " ")) else {
            return false;
        };
        found = Some(value);
    }
    match found {
        None => true,
        Some(value) => launch_company_ok(&value) && value == company,
    }
}

fn launch_next_has_company(next: &str) -> bool {
    let Some(start) = next.find(['?', '#']) else {
        return false;
    };
    next[start..]
        .split(['?', '#', '&'])
        .filter_map(|pair| pair.split('=').next())
        .any(|key| decode_key(key).eq_ignore_ascii_case("companyId"))
}

fn launch_entry(slug: &str, query: Option<&str>) -> Entry {
    let Some((company, next)) = launch_params(query) else {
        return Entry::Unavailable;
    };
    if !launch_company_ok(&company)
        || next.chars().count() > 2000
        || !erpx_ui::valid_return_path(&next)
    {
        return Entry::Unavailable;
    }
    let head = next.split('#').next().unwrap_or_default();
    let npath = head.split('?').next().unwrap_or_default();
    let suffix = &head[npath.len()..];
    let parts: Vec<&str> = npath.split('/').collect();
    if parts.len() < 4
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts[2] != slug
        || slug.is_empty()
    {
        return Entry::Unavailable;
    }
    if parts[3..].iter().any(|segment| *segment == "launch") {
        return Entry::Unavailable;
    }
    let mut rest = &parts[3..];
    let mut scoped = false;
    for scope in ["branches", "departments"] {
        if rest.first() == Some(&scope) {
            if rest.len() < 2 || rest[1].is_empty() {
                return Entry::Unavailable;
            }
            scoped = true;
            rest = &rest[2..];
        }
    }
    if rest.is_empty() {
        return Entry::Unavailable;
    }
    let at = usize::from(rest.first() == Some(&"@record"));
    let dest = &rest[at..];
    let assets_dest = dest.len() >= 2 && dest[0] == "services" && dest[1] == "assets";
    let product_entry = dest.len() == 1 && dest[0] == "product-entry";
    let role_dest = !scoped && dest.len() == 1 && dest[0] == "choose-work-role";
    if launch_next_has_company(&next) && !role_dest {
        return Entry::Unavailable;
    }
    if !assets_dest && !product_entry && !role_dest {
        return Entry::Unavailable;
    }
    let normalized = format!("/holdings/{slug}/{}{suffix}", rest.join("/"));
    match entry_for(slug, Some(normalized)) {
        Entry::Nav if assets_dest || product_entry => Entry::Nav,
        Entry::Nav => Entry::Unavailable,
        other => other,
    }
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
    Entry::Link(Link::RoleChoice(role))
}

fn bare_path(raw: &str) -> &str {
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    for base in ["/dom", "/blitz"] {
        if let Some(rest) = path.strip_prefix(base) {
            if rest.starts_with('/') {
                return rest;
            }
        }
    }
    path
}

#[allow(dead_code)]
pub(crate) fn bare_maintenance_entry_path(raw: &str) -> bool {
    bare_path(raw) == "/assets/maintenance"
}

#[allow(dead_code)]
pub(crate) fn bare_blocked_work_entry_path(raw: &str) -> bool {
    bare_path(raw) == "/assets/maintenance/blocked"
}

#[allow(dead_code)]
pub(crate) fn bare_accounting_entry_path(raw: &str) -> bool {
    bare_path(raw) == "/assets/accounting"
}

#[allow(dead_code)]
pub(crate) fn bare_register_entry_path(raw: &str) -> bool {
    bare_path(raw) == "/assets/register"
}

#[allow(dead_code)]
pub(crate) fn bare_accounting_entry_id(raw: &str) -> Option<String> {
    let path = bare_path(raw);
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 4 || parts[0] != "" || parts[1] != "assets" || parts[2] != "accounting" {
        return None;
    }
    segment_id(parts[3])
}

fn detail_raw(raw: &str) -> Option<String> {
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let stripped = bare_path(path);
    if stripped == path {
        return None;
    }
    (stripped.starts_with("/holdings/") || stripped.starts_with("/assets/"))
        .then(|| format!("{stripped}{}", &raw[path.len()..]))
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let raw = detail_raw(&raw).unwrap_or(raw);
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let query = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query);
    if path == "/choose-work-role" {
        return role_entry_for(slug, query);
    }
    if path.starts_with("/choose-work-role/") {
        return Entry::Unavailable;
    }
    if matches!(
        path,
        "/product-entry" | "/dom/product-entry" | "/blitz/product-entry"
    ) {
        return Entry::Nav;
    }
    if path.starts_with("/product-entry/")
        || path.starts_with("/dom/product-entry/")
        || path.starts_with("/blitz/product-entry/")
    {
        return Entry::Unavailable;
    }
    if launch_path_ok(path) {
        return launch_entry(slug, query);
    }
    if path.starts_with("/launch/")
        || path.starts_with("/dom/launch/")
        || path.starts_with("/blitz/launch/")
    {
        return Entry::Unavailable;
    }
    if path.starts_with("/holdings/") {
        return entry_for_register(path, slug, &raw);
    }
    if bare_maintenance_entry_path(&raw) {
        if slug.is_empty() {
            return Entry::Unavailable;
        }
        let synthesized =
            format!("/holdings/{slug}/services/assets/maintenance{}", &raw[path.len()..]);
        return entry_for_register(
            &format!("/holdings/{slug}/services/assets/maintenance"),
            slug,
            &synthesized,
        );
    }
    if bare_blocked_work_entry_path(&raw) {
        if slug.is_empty() {
            return Entry::Unavailable;
        }
        let synthesized =
            format!("/holdings/{slug}/services/assets/maintenance/blocked{}", &raw[path.len()..]);
        return entry_for_register(
            &format!("/holdings/{slug}/services/assets/maintenance/blocked"),
            slug,
            &synthesized,
        );
    }
    if bare_accounting_entry_path(&raw) {
        if slug.is_empty() {
            return Entry::Unavailable;
        }
        let synthesized =
            format!("/holdings/{slug}/services/assets/accounting{}", &raw[path.len()..]);
        return entry_for_register(
            &format!("/holdings/{slug}/services/assets/accounting"),
            slug,
            &synthesized,
        );
    }
    if let Some(id) = bare_accounting_entry_id(&raw) {
        if slug.is_empty() {
            return Entry::Unavailable;
        }
        let synthesized = format!(
            "/holdings/{slug}/services/assets/accounting/{id}{}",
            &raw[path.len()..]
        );
        return entry_for_register(
            &format!("/holdings/{slug}/services/assets/accounting/{id}"),
            slug,
            &synthesized,
        );
    }
    if bare_register_entry_path(&raw) {
        if slug.is_empty() {
            return Entry::Unavailable;
        }
        let synthesized =
            format!("/holdings/{slug}/services/assets/register{}", &raw[path.len()..]);
        if !section_query_ok("asset", &synthesized) {
            return Entry::Unavailable;
        }
        return entry_for_register(
            &format!("/holdings/{slug}/services/assets/register"),
            slug,
            &synthesized,
        );
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() > 2 && parts[1] == "services" && parts[2] == "assets" {
        return Entry::Unavailable;
    }
    if !path.starts_with("/assets/") {
        return Entry::Nav;
    }
    if parts.len() == 3 && parts[1] == "assets" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[1] == "assets" && parts[3] == "product-entry" {
        return if !slug.is_empty() && parts[2] == slug {
            Entry::Nav
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() != 5
        || parts[0] != ""
        || parts[1] != "assets"
        || parts[2] != slug
        || slug.is_empty()
    {
        return Entry::Unavailable;
    }
    let Some(id) = segment_id(parts[4]) else {
        return Entry::Unavailable;
    };
    if !nav_ok(&raw) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "asset" if section_query_ok("asset", &raw) => Entry::Link(Link::Asset(id)),
        "work" if section_query_ok("maintenance", &raw) => Entry::Link(Link::Work(id)),
        "plan" if section_query_ok("maintenance_plan", &raw) => Entry::Link(Link::Plan(id)),
        "financial-asset" => Entry::Link(Link::FinancialAsset(id)),
        _ => Entry::Unavailable,
    }
}

fn entry_for_register(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 4 && parts[3] == "choose-work-role" {
        if slug.is_empty() || parts[2] != slug || parts.len() != 4 {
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
    if parts.len() >= 4 && parts[3] == "product-entry" {
        if slug.is_empty() || parts[2] != slug || parts.len() != 4 {
            return Entry::Unavailable;
        }
        return Entry::Nav;
    }
    let mut base = 3;
    let mut bad_scope = false;
    for scope in ["branches", "departments"] {
        if parts.get(base) == Some(&scope) {
            match parts.get(base + 1).and_then(|id| segment_id(id)) {
                Some(_) => base += 2,
                None => {
                    bad_scope = true;
                    break;
                }
            }
        }
    }
    let at = if parts.get(base) == Some(&"@record") {
        base + 1
    } else {
        base
    };
    if parts.get(at) == Some(&"choose-work-role") {
        return Entry::Unavailable;
    }
    let tail: Vec<&str> = if parts.get(at) == Some(&"services")
        && parts.get(at + 1) == Some(&"assets")
    {
        parts[at + 2..].to_vec()
    } else if parts
        .windows(2)
        .any(|window| window == ["services", "assets"])
    {
        return Entry::Unavailable;
    } else {
        match parts.get(at..).unwrap_or(&[]) {
            ["assets", rest @ ..] => {
                let mut tail = vec!["register"];
                tail.extend_from_slice(rest);
                tail
            }
            ["maintenance", "plans", rest @ ..] => {
                let mut tail = vec!["plans"];
                tail.extend_from_slice(rest);
                tail
            }
            ["maintenance", rest @ ..] => {
                let mut tail = vec!["maintenance"];
                tail.extend_from_slice(rest);
                tail
            }
            _ => return Entry::Nav,
        }
    };
    if bad_scope {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if at > base
        && !matches!(tail.len(), 2 | 3)
        && !(tail.len() == 1 && tail[0] == "accounting")
    {
        return Entry::Unavailable;
    }
    tail_entry(&tail, raw)
}

fn tail_entry(tail: &[&str], raw: &str) -> Entry {
    if !nav_ok(raw) {
        return Entry::Unavailable;
    }
    if tail.first() == Some(&"maintenance") && tail.get(1) == Some(&"blocked") {
        let status_ok = match query_param_state(raw, "status") {
            Param::Absent => true,
            Param::One(value) => value == "blocked",
            Param::Bad => false,
        };
        return if tail.len() == 2 && status_ok {
            Entry::Link(Link::WorkList("blocked".to_owned()))
        } else {
            Entry::Unavailable
        };
    }
    match tail.len() {
        0 => Entry::Nav,
        1 => match tail[0] {
            "register" => {
                if section_query_ok("asset", raw) {
                    Entry::Link(Link::Register(String::new()))
                } else {
                    Entry::Unavailable
                }
            }
            "maintenance" => Entry::Link(Link::WorkList(String::new())),
            "plans" => Entry::Link(Link::PlanList),
            "accounting" => Entry::Link(Link::FinancialList),
            _ => Entry::Unavailable,
        },
        2 => tail_record(tail[0], tail[1], None, raw),
        3 => tail_record(tail[0], tail[1], Some(tail[2]), raw),
        _ => Entry::Unavailable,
    }
}

fn tail_record(kind_name: &str, raw_id: &str, section: Option<&str>, raw: &str) -> Entry {
    let (make, kind): (fn(String) -> Link, Option<&str>) = match kind_name {
        "register" => (Link::Register, Some("asset")),
        "maintenance" => (Link::Work, Some("maintenance")),
        "plans" => (Link::Plan, Some("maintenance_plan")),
        "accounting" => (Link::FinancialAsset, None),
        _ => return Entry::Unavailable,
    };
    let Some(id) = segment_id(raw_id) else {
        return Entry::Unavailable;
    };
    if let Some(section) = section {
        let valid = kind.is_some_and(|kind| {
            section.is_empty() || record_sections(kind).contains(&section)
        });
        if !valid {
            return Entry::Unavailable;
        }
    }
    if kind.is_some_and(|kind| !section_query_ok(kind, raw)) {
        return Entry::Unavailable;
    }
    Entry::Link(make(id))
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
                Link::WorkList(_) => Screen::Work,
                Link::PlanList => Screen::Plans,
                Link::FinancialList => Screen::Financial,
                Link::RoleChoice(_) => Screen::RoleChoice,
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

const DRAWER_CLOSE_ID: &str = "ast-drawer-close";
const DRAWER_BACK_ID: &str = "ast-drawer-back";
const DRAWER_FOOT_ID: &str = "ast-drawer-foot-close";

fn pane_for(entry: &Entry) -> Option<Screen> {
    match entry {
        Entry::Link(Link::Asset(_)) => Some(Screen::Assets),
        Entry::Link(Link::Register(id)) if !id.is_empty() => Some(Screen::Assets),
        Entry::Link(Link::Work(_)) => Some(Screen::Work),
        Entry::Link(Link::Plan(_)) => Some(Screen::Plans),
        _ => None,
    }
}

fn trap_next(current: usize, count: usize, reverse: bool) -> usize {
    if count == 0 {
        return 0;
    }
    if reverse {
        if current == 0 || current >= count {
            count - 1
        } else {
            current - 1
        }
    } else if current + 1 >= count {
        0
    } else {
        current + 1
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_id(id: &str) {
    document::eval(&format!("document.getElementById({id:?})?.focus();"));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_id: &str) {}

#[cfg(target_arch = "wasm32")]
fn defer_focus(id: &'static str) {
    document::eval(&format!(
        "requestAnimationFrame(()=>requestAnimationFrame(()=>document.getElementById({id:?})?.focus()));"
    ));
}

#[cfg(not(target_arch = "wasm32"))]
fn defer_focus(_id: &'static str) {}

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

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

fn decode_key(value: &str) -> String {
    pct_decode(&value.replace('+', " ")).unwrap_or_default()
}

enum Param {
    Absent,
    One(String),
    Bad,
}

fn query_param_state(raw: &str, key: &str) -> Param {
    let Some(query) = raw.split('#').next().and_then(|raw| raw.split_once('?')).map(|(_, query)| query) else {
        return Param::Absent;
    };
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if decode_key(name) == key {
            if found.is_some() {
                return Param::Bad;
            }
            match pct_decode(value) {
                Some(value) => found = Some(value),
                None => return Param::Bad,
            }
        }
    }
    match found {
        Some(value) => Param::One(value),
        None => Param::Absent,
    }
}

fn query_param(raw: &str, key: &str) -> Option<String> {
    match query_param_state(raw, key) {
        Param::One(value) => Some(value),
        Param::Absent | Param::Bad => None,
    }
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
        let Some(decoded) = pct_decode(
            value
                .split('#')
                .next()
                .unwrap_or_default()
                .split('?')
                .next()
                .unwrap_or_default(),
        ) else {
            return false;
        };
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
        .or_else(|| crate::select::setting("ERPX_ASSETS_FINANCIAL_ID"))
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
fn WorkView(port: Port, slug: String, status: String) -> Element {
    WorkListStatus(port.0, slug, status)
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
    let selected = pick.read().clone();
    let pick_valid = match &got {
        Some(Ok(list)) => pick_still_valid(list, &company, selected.as_ref()),
        _ => false,
    };
    rsx! {
        div { class: "ast-root",
            section { class: "ast-card", aria_label: "Choose a work role",
                h2 { class: "ast-h2", "Choose a work role" }
                p { class: "ast-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "ast-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "ast-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "ast-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "ast-muted", role: "alert", "{error}" }
                        button {
                            class: "ast-btn ast-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "ast-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}",
                                strong { "{option.label}" }
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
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
                        a { class: "ast-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "ast-btn",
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
                                match select_and_store_validated(&*confirm_port, &confirm_company, &picked) {
                                    Ok(selected) => {
                                        let path = landing_path(
                                            &confirm_company,
                                            &confirm_next,
                                            &selected.href,
                                        );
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

fn role_recovery(slug: &str, raw: Option<&str>, user: Option<&str>) -> Option<RoleEntry> {
    if user.is_none() {
        return None;
    }
    let raw = raw?;
    let routed = maintenance_product_route(slug, Some(raw)).unwrap_or_else(|| raw.to_owned());
    match entry_for(slug, Some(routed)) {
        Entry::Link(Link::RoleChoice(role)) => Some(role),
        _ => None,
    }
}

fn sign_in_required(raw: Option<String>) -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    let next = login_next(raw.as_deref());
    let expired = login_expired(raw.as_deref());
    match front {
        Some(port) => rsx! {
            div { class: "ast-root",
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
                div { class: "ast-root",
                    section { class: "ast-card", aria_label: "Assets sign in required",
                        h2 { class: "ast-h2", "Sign in required" }
                        p { class: "ast-muted", "Sign in and choose a company workspace to open Assets." }
                        a { class: "ast-btn", href: "{href}", "Sign in to Account" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn AssetsStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("ASSETS");
    let fallback = crate::select::context("ASSETS");
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required(raw);
    }
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let Gate::Open(context) = gate(held_context) else {
        if !denied {
            if let Some(role) =
                role_recovery(&stand.slug, raw.as_deref(), held_user.as_deref())
            {
                let role_http = HttpRolePort::new(
                    stand.base.clone(),
                    stand.slug.clone(),
                    stand.headers.clone(),
                    role.company.clone(),
                    erpx_ui::live_transport(),
                );
                let built_role: Arc<dyn RolePort> = Arc::new(role_http);
                return rsx! {
                    div { key: "{Screen::RoleChoice.key()}-{role.company}-{role.next}-{role.changed}",
                        RoleChoiceView { port: RoleWrap(built_role), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                };
            }
        }
        return sign_in_required(raw);
    };
    let scope = scope_key(&stand.slug, &stand.base, &context, held_user.as_deref());
    let role_company = context.company().to_owned();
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
    let raw_route_value = raw_route(&stand.slug);
    let entry = entry_for(
        &stand.slug,
        maintenance_product_route(&stand.slug, raw_route_value.as_deref()).or(raw_route_value),
    );
    let entry = match launch_company(raw_route(&stand.slug).as_deref()) {
        Some(company) if company.as_str() != role_company.as_str() => Entry::Unavailable,
        _ => entry,
    };
    let entry = if entry != Entry::Unavailable
        && !link_company_ok(raw_route(&stand.slug).as_deref(), &role_company)
    {
        Entry::Unavailable
    } else {
        entry
    };
    let slug = stand.slug;
    let register_query = register_query_for(&entry, raw_route(&slug).as_deref());
    let linked_screen = match &entry {
        Entry::Link(Link::Asset(_)) => Screen::Asset,
        Entry::Link(Link::Work(_)) => Screen::WorkItem,
        Entry::Link(Link::Plan(_)) => Screen::Plan,
        Entry::Link(Link::FinancialAsset(_)) => Screen::FinancialAsset,
        Entry::Link(Link::Register(id)) if id.is_empty() => Screen::Assets,
        Entry::Link(Link::Register(_)) => Screen::Asset,
        Entry::Link(Link::WorkList(_)) => Screen::Work,
        Entry::Link(Link::PlanList) => Screen::Plans,
        Entry::Link(Link::FinancialList) => Screen::Financial,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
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
    let work_status = match &entry {
        Entry::Link(Link::WorkList(status)) => status.clone(),
        _ => String::new(),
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
    let mut drawer = use_signal(|| pane_for(&entry));
    let mut drawer_focus = use_signal(|| 0usize);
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
            let pane = pane_for(&effect_entry);
            drawer.set(pane);
            if pane.is_some() {
                drawer_focus.set(0);
                defer_focus(DRAWER_CLOSE_ID);
            }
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
            let pane = pane_for(&effect_entry);
            drawer.set(pane);
            if pane.is_some() {
                drawer_focus.set(0);
                defer_focus(DRAWER_CLOSE_ID);
            }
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
                    Some(Link::RoleChoice(_)) => {}
                    Some(Link::WorkList(_) | Link::PlanList | Link::FinancialList) => {}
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
    let open_role = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let open_drawer = *drawer.read();
    let asset_drawer = open_drawer == Some(Screen::Assets) && open_asset.is_some();
    let work_drawer = open_drawer == Some(Screen::Work) && open_work.is_some();
    let plan_drawer = open_drawer == Some(Screen::Plans) && open_plan.is_some();
    let drawer_return = match open_drawer {
        Some(Screen::Assets) => {
            let href = format!("/holdings/{slug}/services/assets/register");
            erpx_ui::safe_nav_href(&href).then_some(href)
        }
        Some(Screen::Work) => {
            let href = format!("/holdings/{slug}/services/assets/maintenance");
            erpx_ui::safe_nav_href(&href).then_some(href)
        }
        Some(Screen::Plans) => {
            let href = format!("/holdings/{slug}/services/assets/plans");
            erpx_ui::safe_nav_href(&href).then_some(href)
        }
        _ => None,
    };
    let back_on = drawer_return.is_some();
    let foot_index = if back_on { 2 } else { 1 };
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
            if asset_drawer {
                div { key: "{scope}-{Screen::Assets.key()}",
                    AssetsView { port: view.clone(), slug: slug.clone(), query: register_query.clone() }
                }
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| {
                        drawer.set(None);
                        screen.set(Screen::Assets);
                    },
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Asset",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            drawer.set(None);
                            screen.set(Screen::Assets);
                        }
                        if evt.key() == Key::Named(NamedKey::Tab) {
                            evt.prevent_default();
                            let mut targets = vec![DRAWER_CLOSE_ID];
                            if back_on {
                                targets.push(DRAWER_BACK_ID);
                            }
                            targets.push(DRAWER_FOOT_ID);
                            let next = trap_next(
                                *drawer_focus.read(),
                                targets.len(),
                                evt.modifiers().contains(Modifiers::SHIFT),
                            );
                            drawer_focus.set(next);
                            if let Some(id) = targets.get(next) {
                                focus_id(id);
                            }
                        }
                    },
                    div { class: "fx-drawer-head",
                        h2 { class: "fx-h2", "Asset" }
                        button {
                            class: "fx-close",
                            id: DRAWER_CLOSE_ID,
                            autofocus: true,
                            onfocus: move |_| drawer_focus.set(0),
                            r#type: "button",
                            aria_label: "Close asset",
                            onclick: move |_| {
                                drawer.set(None);
                                screen.set(Screen::Assets);
                            },
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        if let Some(id) = &open_asset {
                            div { key: "ast-asset-{scope}-{id}",
                                AssetView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        if let Some(href) = &drawer_return {
                            a {
                                class: "fx-btn fx-btn-ghost",
                                id: DRAWER_BACK_ID,
                                onfocus: move |_| drawer_focus.set(1),
                                href: "{href}",
                                "Back to register"
                            }
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            id: DRAWER_FOOT_ID,
                            onfocus: move |_| drawer_focus.set(foot_index),
                            r#type: "button",
                            onclick: move |_| {
                                drawer.set(None);
                                screen.set(Screen::Assets);
                            },
                            "Close"
                        }
                    }
                }
            }
            if !asset_drawer {
                { lookup("Asset", "Open asset", asset_text, asset_id) }
                if let Some(id) = &open_asset {
                    div { key: "ast-asset-{scope}-{id}",
                        AssetView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            }
        },
        Screen::Work => rsx! {
            div { key: "{scope}-{Screen::Work.key()}",
                WorkView { port: view.clone(), slug: slug.clone(), status: work_status.clone() }
            }
        },
        Screen::WorkItem => rsx! {
            if work_drawer {
                div { key: "{scope}-{Screen::Work.key()}",
                    WorkView { port: view.clone(), slug: slug.clone(), status: work_status.clone() }
                }
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| {
                        drawer.set(None);
                        screen.set(Screen::Work);
                    },
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Work record",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            drawer.set(None);
                            screen.set(Screen::Work);
                        }
                        if evt.key() == Key::Named(NamedKey::Tab) {
                            evt.prevent_default();
                            let mut targets = vec![DRAWER_CLOSE_ID];
                            if back_on {
                                targets.push(DRAWER_BACK_ID);
                            }
                            targets.push(DRAWER_FOOT_ID);
                            let next = trap_next(
                                *drawer_focus.read(),
                                targets.len(),
                                evt.modifiers().contains(Modifiers::SHIFT),
                            );
                            drawer_focus.set(next);
                            if let Some(id) = targets.get(next) {
                                focus_id(id);
                            }
                        }
                    },
                    div { class: "fx-drawer-head",
                        h2 { class: "fx-h2", "Work record" }
                        button {
                            class: "fx-close",
                            id: DRAWER_CLOSE_ID,
                            autofocus: true,
                            onfocus: move |_| drawer_focus.set(0),
                            r#type: "button",
                            aria_label: "Close work record",
                            onclick: move |_| {
                                drawer.set(None);
                                screen.set(Screen::Work);
                            },
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        if let Some(id) = &open_work {
                            div { key: "ast-work-item-{scope}-{id}",
                                WorkItemView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        if let Some(href) = &drawer_return {
                            a {
                                class: "fx-btn fx-btn-ghost",
                                id: DRAWER_BACK_ID,
                                onfocus: move |_| drawer_focus.set(1),
                                href: "{href}",
                                "Back to work records"
                            }
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            id: DRAWER_FOOT_ID,
                            onfocus: move |_| drawer_focus.set(foot_index),
                            r#type: "button",
                            onclick: move |_| {
                                drawer.set(None);
                                screen.set(Screen::Work);
                            },
                            "Close"
                        }
                    }
                }
            }
            if !work_drawer {
                { lookup("Work record", "Open work", work_text, work_id) }
                if let Some(id) = &open_work {
                    div { key: "ast-work-item-{scope}-{id}",
                        WorkItemView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            }
        },
        Screen::Plans => rsx! {
            div { key: "{scope}-{Screen::Plans.key()}",
                PlansView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Plan => rsx! {
            if plan_drawer {
                div { key: "{scope}-{Screen::Plans.key()}",
                    PlansView { port: view.clone(), slug: slug.clone() }
                }
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| {
                        drawer.set(None);
                        screen.set(Screen::Plans);
                    },
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Preventive plan",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            drawer.set(None);
                            screen.set(Screen::Plans);
                        }
                        if evt.key() == Key::Named(NamedKey::Tab) {
                            evt.prevent_default();
                            let mut targets = vec![DRAWER_CLOSE_ID];
                            if back_on {
                                targets.push(DRAWER_BACK_ID);
                            }
                            targets.push(DRAWER_FOOT_ID);
                            let next = trap_next(
                                *drawer_focus.read(),
                                targets.len(),
                                evt.modifiers().contains(Modifiers::SHIFT),
                            );
                            drawer_focus.set(next);
                            if let Some(id) = targets.get(next) {
                                focus_id(id);
                            }
                        }
                    },
                    div { class: "fx-drawer-head",
                        h2 { class: "fx-h2", "Preventive plan" }
                        button {
                            class: "fx-close",
                            id: DRAWER_CLOSE_ID,
                            autofocus: true,
                            onfocus: move |_| drawer_focus.set(0),
                            r#type: "button",
                            aria_label: "Close preventive plan",
                            onclick: move |_| {
                                drawer.set(None);
                                screen.set(Screen::Plans);
                            },
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        if let Some(id) = &open_plan {
                            div { key: "ast-plan-{scope}-{id}",
                                PlanView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                            }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        if let Some(href) = &drawer_return {
                            a {
                                class: "fx-btn fx-btn-ghost",
                                id: DRAWER_BACK_ID,
                                onfocus: move |_| drawer_focus.set(1),
                                href: "{href}",
                                "Back to plans"
                            }
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            id: DRAWER_FOOT_ID,
                            onfocus: move |_| drawer_focus.set(foot_index),
                            r#type: "button",
                            onclick: move |_| {
                                drawer.set(None);
                                screen.set(Screen::Plans);
                            },
                            "Close"
                        }
                    }
                }
            }
            if !plan_drawer {
                { lookup("Preventive plan", "Open plan", plan_text, plan_id) }
                if let Some(id) = &open_plan {
                    div { key: "ast-plan-{scope}-{id}",
                        PlanView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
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
        Screen::RoleChoice => rsx! {
            match &open_role {
                Some(role) if role.company == role_company => rsx! {
                    div { key: "{scope}-{Screen::RoleChoice.key()}-{role.company}-{role.next}-{role.changed}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        section { class: "ast-card", aria_label: "Assets work role link unavailable",
                            h2 { class: "ast-h2", "Work role link unavailable" }
                            p { class: "ast-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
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
                    onclick: move |_| {
                        drawer.set(None);
                        screen.set(tabbed);
                    },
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
        Entry, Gate, Link, Screen, account_login_href, bare_accounting_entry_id,
        bare_accounting_entry_path, bare_blocked_work_entry_path, bare_register_entry_path,
        bare_maintenance_entry_path, clean_id,
        entry_for, follow, gate, id_ok,
        launch_company, launch_params, link_company_ok, login_expired, login_next,
        maintenance_product_route, pane_for,
        pct_decode, pct_decode_once,
        port_key, register_query_for, role_recovery, role_row_key, scope_key,
        section_query_ok, segment_id, stamp, trap_next,
    };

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
    fn maintenance_section_opens_work_list_and_denies_foreign_or_unknown() {
        let route = maintenance_product_route("acme", Some("/?product=maintenance"));
        assert_eq!(
            route.as_deref(),
            Some("/holdings/acme/services/assets/maintenance")
        );
        let entry = entry_for("acme", route.clone());
        assert_eq!(entry, Entry::Link(Link::WorkList(String::new())));
        assert_eq!(
            follow(&Entry::Nav, &entry),
            Some((Screen::Work, Some(Link::WorkList(String::new()))))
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
    fn bare_maintenance_path_opens_work_list_only_for_the_holding_slug() {
        assert!(bare_maintenance_entry_path("/assets/maintenance"));
        assert!(bare_maintenance_entry_path("/assets/maintenance?companyId=co-acme"));
        assert!(!bare_maintenance_entry_path("/assets/maintenance/"));
        assert!(!bare_maintenance_entry_path("/assets/maintenance/work-1"));
        assert_eq!(
            entry_for("acme", Some("/assets/maintenance".to_owned())),
            Entry::Link(Link::WorkList(String::new()))
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/assets/maintenance".to_owned()))
            ),
            Some((Screen::Work, Some(Link::WorkList(String::new()))))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/assets/maintenance?companyId=co-acme".to_owned())
            ),
            Entry::Link(Link::WorkList(String::new()))
        );
        assert_eq!(
            entry_for("", Some("/assets/maintenance".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("ac/me", Some("/assets/maintenance".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/assets/maintenance/",
            "/assets/maintenance/work-1",
            "/assets/%6aintenance",
            "/assets/maintenancex",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw:?}"
            );
        }
    }

    #[test]
    fn blocked_work_entry_opens_work_list_in_scope_and_fails_closed_elsewhere() {
        assert!(bare_blocked_work_entry_path("/assets/maintenance/blocked"));
        assert!(bare_blocked_work_entry_path(
            "/assets/maintenance/blocked?companyId=co-acme"
        ));
        assert!(bare_blocked_work_entry_path("/dom/assets/maintenance/blocked"));
        assert!(!bare_blocked_work_entry_path("/assets/maintenance/blocked/"));
        assert!(!bare_blocked_work_entry_path("/assets/maintenance"));
        for raw in [
            "/assets/maintenance/blocked",
            "/assets/maintenance/blocked?status=blocked",
            "/assets/maintenance/blocked?companyId=co-acme",
            "/dom/assets/maintenance/blocked",
            "/blitz/assets/maintenance/blocked",
            "/holdings/acme/services/assets/maintenance/blocked",
            "/holdings/acme/services/assets/maintenance/blocked?status=blocked",
            "/holdings/acme/branches/main/services/assets/maintenance/blocked",
            "/holdings/acme/departments/ops/services/assets/maintenance/blocked",
            "/holdings/acme/branches/main/departments/ops/@record/services/assets/maintenance/blocked",
            "/holdings/acme/maintenance/blocked",
            "/holdings/acme/branches/main/maintenance/blocked",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::WorkList("blocked".to_owned())),
                "{raw:?}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/assets/maintenance/blocked".to_owned())
                )
            ),
            Some((Screen::Work, Some(Link::WorkList("blocked".to_owned()))))
        );
        for (slug, raw) in [
            ("", "/assets/maintenance/blocked"),
            ("ac/me", "/assets/maintenance/blocked"),
            (
                "acme",
                "/holdings/other/services/assets/maintenance/blocked",
            ),
            (
                "acme",
                "/holdings/other/maintenance/blocked",
            ),
            ("acme", "/assets/maintenance/blocked/"),
            ("acme", "/assets/maintenance/blockedx"),
            (
                "acme",
                "/holdings/acme/services/assets/maintenance/blocked/overview",
            ),
            (
                "acme",
                "/holdings/acme/services/assets/maintenance/blocked?status=open",
            ),
            (
                "acme",
                "/holdings/acme/services/assets/maintenance/blocked?status=open&status=blocked",
            ),
            (
                "acme",
                "/holdings/acme/services/assets/maintenance/blocked?status=blocked&status=blocked",
            ),
            (
                "acme",
                "/holdings/acme/services/assets/maintenance/blocked?status=%zz",
            ),
            (
                "acme",
                "/assets/maintenance/blocked?status=open&status=blocked",
            ),
            (
                "acme",
                "/assets/maintenance/blocked?status=%zz",
            ),
            (
                "acme",
                "/holdings/acme/branches/%2e%2e/services/assets/maintenance/blocked",
            ),
            (
                "acme",
                "/holdings/acme/services/assets/maintenance/blocked/extra/deep",
            ),
        ] {
            assert_eq!(
                entry_for(slug, Some(raw.to_owned())),
                Entry::Unavailable,
                "{slug:?} {raw:?}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/maintenance/%62locked".to_owned())
            ),
            Entry::Link(Link::Work("blocked".to_owned()))
        );
    }

    #[test]
    fn bare_accounting_path_opens_financial_list_only_for_the_holding_slug() {
        assert!(bare_accounting_entry_path("/assets/accounting"));
        assert!(bare_accounting_entry_path(
            "/assets/accounting?companyId=co-acme"
        ));
        assert!(!bare_accounting_entry_path("/assets/accounting/"));
        assert!(!bare_accounting_entry_path("/assets/accounting/fin-1"));
        assert_eq!(
            entry_for("acme", Some("/assets/accounting".to_owned())),
            Entry::Link(Link::FinancialList)
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/assets/accounting".to_owned()))
            ),
            Some((Screen::Financial, Some(Link::FinancialList)))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/assets/accounting?companyId=co-acme".to_owned())
            ),
            Entry::Link(Link::FinancialList)
        );
        assert_eq!(
            entry_for("", Some("/assets/accounting".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("ac/me", Some("/assets/accounting".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/assets/accounting/",
            "/assets/accountingx",
            "/assets/%61ccounting",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw:?}"
            );
        }
    }

    #[test]
    fn bare_register_path_opens_register_only_for_the_holding_slug() {
        assert!(bare_register_entry_path("/assets/register"));
        assert!(bare_register_entry_path(
            "/assets/register?companyId=co-acme"
        ));
        assert!(bare_register_entry_path("/dom/assets/register"));
        assert!(bare_register_entry_path("/blitz/assets/register"));
        assert!(!bare_register_entry_path("/assets/register/"));
        assert!(!bare_register_entry_path("/assets/register/ast-1"));
        assert!(!bare_register_entry_path("/assets/registerx"));
        assert!(!bare_register_entry_path("/assets/%72egister"));
        assert!(!bare_register_entry_path("/dom/blitz/assets/register"));
        assert!(!bare_register_entry_path("/domx/assets/register"));
        for raw in [
            "/assets/register",
            "/assets/register?companyId=co-acme",
            "/dom/assets/register",
            "/blitz/assets/register?companyId=co-acme",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Register(String::new())),
                "{raw:?}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/assets/register".to_owned()))
            ),
            Some((Screen::Assets, Some(Link::Register(String::new()))))
        );
        assert_eq!(
            entry_for("", Some("/assets/register".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("ac/me", Some("/assets/register".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/assets/register/",
            "/assets/register/ast-1",
            "/assets/registerx",
            "/assets/%72egister",
            "/dom/assets/register/ast-1",
            "/blitz/assets/register/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw:?}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/dom/blitz/assets/register".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/domx/assets/register".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn role_choice_confirm_lands_on_validated_selection_href_in_scope() {
        let source = include_str!("assets.rs");
        let view_at = source.find("fn RoleChoiceView").expect("role view");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let view = &source[view_at..tests_at];
        let select_at = view
            .find("select_and_store_validated(&*confirm_port, &confirm_company, &picked)")
            .expect("store validated");
        let landing_at = view.find("landing_path(").expect("landing");
        assert!(select_at < landing_at);
        assert!(view.contains("Ok(selected) => {"));
        assert!(!view.contains("Ok(_selected)"));
        assert!(view.contains("&selected.href"));
        assert_eq!(view.matches("landing_path(").count(), 1);
        let branch_home = "/holdings/acme/branches/bangkok/home";
        assert_eq!(
            crate::role_choice::landing_path(
                "co-acme",
                "/holdings/acme/services/assets/register",
                branch_home,
            ),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fhome"
        );
        assert_eq!(
            crate::role_choice::landing_path(
                "co-acme",
                "/holdings/acme/branches/bangkok/departments/operations/home",
                branch_home,
            ),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fdepartments%2Foperations%2Fhome"
        );
    }

    #[test]
    fn bare_accounting_detail_opens_financial_asset_only_for_the_holding_slug() {
        assert_eq!(
            bare_accounting_entry_id("/assets/accounting/fin-1"),
            Some("fin-1".to_owned())
        );
        assert_eq!(
            bare_accounting_entry_id("/assets/accounting/fin-1?companyId=co-acme"),
            Some("fin-1".to_owned())
        );
        for raw in [
            "/assets/accounting",
            "/assets/accounting/",
            "/assets/accounting/fin-1/overview",
            "/assets/accounting/fin-1/",
            "/assets/accountingx/fin-1",
            "/assets/%61ccounting/fin-1",
            "/assets/accounting/has space",
            "/assets/accounting/%2e%2e",
        ] {
            assert_eq!(bare_accounting_entry_id(raw), None, "{raw:?}");
        }
        assert_eq!(
            entry_for("acme", Some("/assets/accounting/fin-1".to_owned())),
            Entry::Link(Link::FinancialAsset("fin-1".to_owned()))
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/assets/accounting/fin-1".to_owned()))
            ),
            Some((
                Screen::FinancialAsset,
                Some(Link::FinancialAsset("fin-1".to_owned()))
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/assets/accounting/fin-1?companyId=co-acme".to_owned())
            ),
            Entry::Link(Link::FinancialAsset("fin-1".to_owned()))
        );
        assert_eq!(
            entry_for("", Some("/assets/accounting/fin-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("ac/me", Some("/assets/accounting/fin-1".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/assets/accounting/",
            "/assets/accounting/fin-1/",
            "/assets/accounting/fin-1/overview",
            "/assets/accounting/has space",
            "/assets/accounting/%2e%2e",
            "/assets/accountingx/fin-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw:?}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/assets/accounting/{}", "x".repeat(181)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn bare_assets_register_opens_register_list_only_for_the_holding_slug() {
        for raw in [
            "/assets/register",
            "/dom/assets/register",
            "/blitz/assets/register?x=1",
        ] {
            assert!(bare_register_entry_path(raw), "{raw:?}");
        }
        for raw in [
            "/assets/register/",
            "/assets/register/ast-1",
            "/assets/registerc",
            "/dom/dom/assets/register",
            "/blitz/dom/assets/register",
            "/assets/other",
        ] {
            assert!(!bare_register_entry_path(raw), "{raw:?}");
        }
        for raw in [
            "/assets/register",
            "/dom/assets/register",
            "/blitz/assets/register?q=pump",
            "/assets/register?recordSection=overview",
            "/assets/register?product=assets&q=pump",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Register(String::new())),
                "{raw:?}"
            );
        }
        assert_eq!(
            entry_for("", Some("/assets/register".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("ac/me", Some("/assets/register".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/assets/register/",
            "/assets/register/ast-1",
            "/assets/register/../maintenance",
            "/assets//register",
            "/assets/register?%zz",
            "/assets/register?q=%zz",
            "/assets/register?token=secret",
            "/assets/register?tab=a//b",
            "/assets/register?recordSection=bogus",
            "/assets/register?recordSection=overview&recordSection=overview",
            "/assets/register?recordSection=%zz",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw:?}"
            );
        }
        for raw in ["/dom/dom/assets/register", "/domx/assets/register"] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw:?}"
            );
        }
    }

    #[test]
    fn bare_assets_paths_resolve_under_dom_and_blitz_prefixes() {
        for raw in ["/dom/assets/maintenance", "/blitz/assets/maintenance"] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::WorkList(String::new())),
                "{raw:?}"
            );
        }
        for raw in [
            "/dom/assets/accounting",
            "/blitz/assets/accounting?companyId=co-acme",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::FinancialList),
                "{raw:?}"
            );
        }
        for raw in [
            "/dom/assets/accounting/fin-1",
            "/blitz/assets/accounting/fin-1?companyId=co-acme",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::FinancialAsset("fin-1".to_owned())),
                "{raw:?}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/domx/assets/maintenance".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn prefixed_detail_paths_open_typed_records_and_fail_closed_elsewhere() {
        for raw in [
            "/dom/assets/acme/asset/asset-1",
            "/blitz/assets/acme/asset/asset-1?recordSection=overview",
            "/dom/assets/acme/work/work-1",
            "/blitz/assets/acme/plan/plan-1",
            "/dom/assets/acme/financial-asset/financial-1",
        ] {
            let kind = raw.split('/').nth(4).unwrap_or_default();
            let id = raw
                .split(['?', '#'])
                .next()
                .unwrap_or_default()
                .split('/')
                .next_back()
                .unwrap_or_default()
                .to_owned();
            let expected = match kind {
                "asset" => Entry::Link(Link::Asset(id)),
                "work" => Entry::Link(Link::Work(id)),
                "plan" => Entry::Link(Link::Plan(id)),
                _ => Entry::Link(Link::FinancialAsset(id)),
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), expected, "{raw:?}");
        }
        for raw in [
            "/blitz/holdings/acme/services/assets/register/ast-1",
            "/dom/holdings/acme/services/assets/register/ast-1/overview?x=1",
            "/blitz/holdings/acme/branches/main/services/assets/register/ast-1",
            "/dom/holdings/acme/services/assets/maintenance/work-1",
            "/blitz/holdings/acme/services/assets/plans/plan-1",
            "/dom/holdings/acme/services/assets/accounting/fin-1",
        ] {
            assert!(
                matches!(entry_for("acme", Some(raw.to_owned())), Entry::Link(_)),
                "{raw:?}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/blitz/holdings/acme/services/assets/register/ast-1".to_owned())
            ),
            Entry::Link(Link::Register("ast-1".to_owned()))
        );
        for (slug, raw) in [
            ("acme", "/dom/assets/other/asset/asset-1"),
            ("acme", "/dom/assets/acme/bogus/record-1"),
            ("acme", "/dom/assets/acme/asset/"),
            (
                "acme",
                "/blitz/holdings/other/services/assets/register/ast-1",
            ),
            ("", "/dom/assets/acme/asset/asset-1"),
        ] {
            assert_eq!(
                entry_for(slug, Some(raw.to_owned())),
                Entry::Unavailable,
                "{slug:?} {raw:?}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/domx/assets/acme/asset/asset-1".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/blitz/dom/holdings/acme/services/assets/register/ast-1".to_owned())
            ),
            Entry::Nav
        );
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
        for raw in [
            "/holdings/acme/services/assets/register?recordSection=bogus",
            "/holdings/acme/services/assets/register?recordSection=overview&recordSection=overview",
            "/holdings/acme/services/assets/register?recordSection=%zz",
            "/holdings/acme/assets?recordSection=bogus",
            "/dom/holdings/acme/services/assets/register?recordSection=bogus",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw:?}"
            );
        }
        for raw in [
            "/holdings/acme/services/assets/register?recordSection=overview",
            "/holdings/acme/services/assets/register?status=active&q=pump",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Register(String::new())),
                "{raw:?}"
            );
        }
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
            Entry::Link(Link::WorkList(String::new()))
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
            follow(&Entry::Nav, &Entry::Link(Link::WorkList(String::new()))),
            Some((Screen::Work, Some(Link::WorkList(String::new()))))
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
    fn branch_and_department_scoped_links_open_the_same_typed_assets_views() {
        for (raw, want) in [
            (
                "/holdings/acme/branches/main/services/assets/accounting",
                Entry::Link(Link::FinancialList),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/services/assets/accounting/fin-1",
                Entry::Link(Link::FinancialAsset("fin-1".to_owned())),
            ),
            (
                "/holdings/acme/departments/ops/services/assets/maintenance",
                Entry::Link(Link::WorkList(String::new())),
            ),
            (
                "/holdings/acme/branches/main/services/assets/maintenance/work-1/overview",
                Entry::Link(Link::Work("work-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/services/assets/plans/plan-1",
                Entry::Link(Link::Plan("plan-1".to_owned())),
            ),
            (
                "/holdings/acme/departments/ops/services/assets/register",
                Entry::Link(Link::Register(String::new())),
            ),
            (
                "/holdings/acme/branches/main/@record/services/assets/register/ast-1",
                Entry::Link(Link::Register("ast-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/services/assets/maintenance/work-1/overview",
                Entry::Link(Link::Work("work-1".to_owned())),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/branches/main/services/assets/accounting".to_owned())
                )
            ),
            Some((Screen::Financial, Some(Link::FinancialList)))
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/departments/ops/services/assets/register".to_owned())
                )
            ),
            Some((Screen::Assets, Some(Link::Register(String::new()))))
        );
        for raw in [
            "/holdings/other/branches/main/services/assets/register",
            "/holdings/acme/branches//services/assets/register",
            "/holdings/acme/branches/%2e%2e/services/assets/maintenance/work-1",
            "/holdings/acme/branches/main%2Fevil/services/assets/plans/plan-1",
            "/holdings/acme/branches/main/departments//services/assets/accounting/fin-1",
            "/holdings/acme/branches/main/@record/services/assets/register",
            "/holdings/acme/branches/main/departments/ops/services/assets/maintenance/work-1/bogus",
            "/holdings/acme/departments/ops/branches/main/services/assets/register/ast-1/overview",
            "/holdings/acme/branches/main/branches/east/services/assets/register/ast-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let retained = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/register/ast-1".to_owned()),
        );
        assert_eq!(
            follow(
                &retained,
                &entry_for(
                    "acme",
                    Some(
                        "/holdings/acme/departments/ops/branches/main/services/assets/register/ast-1/overview"
                            .to_owned()
                    )
                )
            ),
            None
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main/home".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main/@record/finance/journals/jrn-1".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/branches/main/departments/ops/services/assets/plans/plan-9".to_owned())
            ),
            Entry::Link(Link::Plan("plan-9".to_owned()))
        );
    }

    #[test]
    fn shorthand_holdings_links_open_the_same_typed_assets_views() {
        for (raw, want) in [
            (
                "/holdings/acme/assets",
                Entry::Link(Link::Register(String::new())),
            ),
            (
                "/holdings/acme/assets/ast-1",
                Entry::Link(Link::Register("ast-1".to_owned())),
            ),
            (
                "/holdings/acme/assets/ast-1/overview",
                Entry::Link(Link::Register("ast-1".to_owned())),
            ),
            (
                "/holdings/acme/assets/ast-1?recordSection=overview",
                Entry::Link(Link::Register("ast-1".to_owned())),
            ),
            ("/holdings/acme/maintenance", Entry::Link(Link::WorkList(String::new()))),
            (
                "/holdings/acme/maintenance/work-1",
                Entry::Link(Link::Work("work-1".to_owned())),
            ),
            (
                "/holdings/acme/maintenance/plans",
                Entry::Link(Link::PlanList),
            ),
            (
                "/holdings/acme/maintenance/plans/plan-1/overview",
                Entry::Link(Link::Plan("plan-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/assets/ast-1",
                Entry::Link(Link::Register("ast-1".to_owned())),
            ),
            (
                "/holdings/acme/departments/ops/maintenance/work-1",
                Entry::Link(Link::Work("work-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/maintenance",
                Entry::Link(Link::WorkList(String::new())),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/maintenance/plans/plan-1",
                Entry::Link(Link::Plan("plan-1".to_owned())),
            ),
            (
                "/holdings/acme/@record/assets/ast-1/overview",
                Entry::Link(Link::Register("ast-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/@record/maintenance/work-1",
                Entry::Link(Link::Work("work-1".to_owned())),
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/maintenance/plans/plan-1/overview",
                Entry::Link(Link::Plan("plan-1".to_owned())),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/assets/ast-1".to_owned())
                )
            ),
            Some((Screen::Asset, Some(Link::Register("ast-1".to_owned()))))
        );
        for raw in [
            "/holdings/other/assets/ast-1",
            "/holdings/other/branches/main/maintenance/work-1",
            "/holdings/acme/assets/ast-1/bogus",
            "/holdings/acme/assets/ast-1/history",
            "/holdings/acme/maintenance/work-1/history",
            "/holdings/acme/maintenance/plans/plan-1/bogus",
            "/holdings/acme/assets/ast-1?recordSection=bogus",
            "/holdings/acme/maintenance/work-1?recordSection=overview&recordSection=overview",
            "/holdings/acme/@record/assets",
            "/holdings/acme/@record/maintenance",
            "/holdings/acme/@record/maintenance/plans",
            "/holdings/acme/branches/main/@record/assets",
            "/holdings/acme/assets/",
            "/holdings/acme/assets/has space",
            "/holdings/acme/assets/%2e%2e",
            "/holdings/acme/maintenance/work%2Fevil",
            "/holdings/acme/assets/ast-1/overview/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/finance/journals",
            "/holdings/acme/branches/main/finance/journals",
            "/holdings/acme/assetsx/ast-1",
            "/holdings/acme/maintenancex",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn record_slot_links_open_typed_records_in_matching_holding() {
        for (raw, want) in [
            (
                "/holdings/acme/@record/services/assets/register/ast-1",
                Entry::Link(Link::Register("ast-1".to_owned())),
            ),
            (
                "/holdings/acme/@record/services/assets/register/ast-1/overview",
                Entry::Link(Link::Register("ast-1".to_owned())),
            ),
            (
                "/holdings/acme/@record/services/assets/register/ast%3A1",
                Entry::Link(Link::Register("ast:1".to_owned())),
            ),
            (
                "/holdings/acme/@record/services/assets/register/ast-1?recordSection=overview",
                Entry::Link(Link::Register("ast-1".to_owned())),
            ),
            (
                "/holdings/acme/@record/services/assets/maintenance/work-1/overview",
                Entry::Link(Link::Work("work-1".to_owned())),
            ),
            (
                "/holdings/acme/@record/services/assets/plans/plan-1",
                Entry::Link(Link::Plan("plan-1".to_owned())),
            ),
            (
                "/holdings/acme/@record/services/assets/accounting/fin-1",
                Entry::Link(Link::FinancialAsset("fin-1".to_owned())),
            ),
            (
                "/holdings/acme/@record/services/assets/accounting",
                Entry::Link(Link::FinancialList),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/@record/services/assets/register/ast-1".to_owned())
                )
            ),
            Some((Screen::Asset, Some(Link::Register("ast-1".to_owned()))))
        );
        for raw in [
            "/holdings/other/@record/services/assets/register/ast-1",
            "/holdings/other/@record/services/assets/accounting/fin-1",
            "/holdings/acme/@record/services/assets/register/ast-1/bogus",
            "/holdings/acme/@record/services/assets/register/ast-1?recordSection=history",
            "/holdings/acme/@record/services/assets/accounting/fin-1/overview",
            "/holdings/acme/@record/services/assets/register",
            "/holdings/acme/@record/services/assets/maintenance",
            "/holdings/acme/@record/services/assets/plans",
            "/holdings/acme/@record/services/assets",
            "/holdings/acme/@record/services/assets/bogus/rec-1",
            "/holdings/acme/@record/services/assets/register/has space",
            "/holdings/acme/@record/services/assets/register/%2e%2e",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/finance/journals/jrn-1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/northstar/@record/services/assets/plans/plan-9".to_owned())
            ),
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
        assert_eq!(mount.matches("return sign_in_required(raw);").count(), 2);
        let gate_signin = mount
            .rfind("return sign_in_required(raw);")
            .expect("gate sign in view");
        assert!(gate_at < gate_signin && gate_signin < port);
        let helper_start = source
            .find("fn sign_in_required(raw: Option<String>)")
            .expect("helper");
        assert!(helper_start < start);
        let helper = &source[helper_start..start];
        assert!(helper.contains("Sign in required"));
        assert!(helper.contains("account_login_href(next)"));
        assert!(helper.contains("login_next(raw.as_deref())"));
        assert!(helper.contains("login_expired(raw.as_deref())"));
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
    fn encoded_links_open_typed_records_and_unscoped_links_fail_closed() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/ast%3A1%2E2".to_owned())
            ),
            Entry::Link(Link::Register("ast:1.2".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/%2E%2E%2E".to_owned())
            ),
            Entry::Link(Link::Register("...".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/maintenance/w%3A1".to_owned())
            ),
            Entry::Link(Link::Work("w:1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/plans/p%2E1".to_owned())
            ),
            Entry::Link(Link::Plan("p.1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/accounting/f%3A1".to_owned())
            ),
            Entry::Link(Link::FinancialAsset("f:1".to_owned()))
        );
        for raw in [
            "/services/assets/register/a1",
            "/services/assets/register",
            "/services/assets/maintenance",
            "/services/assets/accounting/f1",
            "/services/assets",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/services/assets/register/a1".to_owned()))
            ),
            None
        );
        assert_eq!(
            entry_for("acme", Some("/assets/acme/asset/ast%3A1".to_owned())),
            Entry::Link(Link::Asset("ast:1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/a1/".to_owned())
            ),
            Entry::Link(Link::Register("a1".to_owned()))
        );
        let encoded = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/register/ast%3A1%2E2".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &encoded),
            Some((Screen::Asset, Some(Link::Register("ast:1.2".to_owned()))))
        );
    }

    #[test]
    fn shell_denied_links_fail_closed_in_standalone() {
        for raw in [
            "/holdings/acme/services/assets/register/..",
            "/holdings/acme/services/assets/register/.",
            "/holdings/acme/services/assets/register/%2e%2e",
            "/holdings/acme/services/assets/maintenance/..",
            "/holdings/acme/services/assets/register/ast%253A1",
            "/holdings/acme/services/assets/register/a%2f1",
            "/holdings/acme/services/assets/register?%zz",
            "/holdings/acme/services/assets/accounting/fin-1?%zz",
            "/holdings/acme/services/assets/register/a1?tab=a//b",
            "/holdings/acme/services/assets/register/a1?token=secret",
            "/holdings/acme/services/assets/accounting/f1/",
            "/services/assets/register/a1?token=secret",
            "/assets/acme/asset/..",
            "/assets/acme/financial-asset/fin-1?%zz",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//services/assets/register/a1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/assets//asset/a1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/services/assets/maintenance".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/services/assets/maintenance/work-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/services/assets/register/..".to_owned())
                )
            ),
            None
        );
    }

    #[test]
    fn double_encoded_separators_and_controls_fail_closed() {
        assert_eq!(pct_decode("%2f").as_deref(), Some("/"));
        assert_eq!(pct_decode_once("%252f").as_deref(), Some("%2f"));
        assert_eq!(pct_decode_once("%25252f").as_deref(), Some("%252f"));
        assert_eq!(pct_decode("%252f"), None);
        assert_eq!(pct_decode("%255c"), None);
        assert_eq!(pct_decode("%2500"), None);
        assert_eq!(pct_decode("%250a"), None);
        assert_eq!(pct_decode("%257f"), None);
        assert_eq!(pct_decode("%25252f"), None);
        assert_eq!(pct_decode("a%253fb"), None);
        assert_eq!(segment_id("a%252fb"), None);
        assert_eq!(segment_id("a%255cb"), None);
        assert_eq!(segment_id("a%2500b"), None);
        assert_eq!(segment_id("a%2fb"), None);
        assert_eq!(segment_id("a%5cb"), None);
        assert_eq!(segment_id("ast%3A1").as_deref(), Some("ast:1"));
        for raw in [
            "/assets/acme/asset/a%252fb",
            "/assets/acme/work/a%255cb",
            "/assets/acme/plan/a%2500b",
            "/assets/acme/financial-asset/a%250ab",
            "/holdings/acme/services/assets/register/a%252fb",
            "/holdings/acme/services/assets/maintenance/a%255c1",
            "/holdings/acme/services/assets/plans/a%25252fb",
            "/holdings/acme/services/assets/accounting/a%257fb",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert_eq!(
                follow(&Entry::Nav, &entry_for("acme", Some(raw.to_owned()))),
                None,
                "{raw}"
            );
        }
        assert_eq!(
            login_next(Some("/login?next=/assets/acme/asset/a%252fb")),
            None
        );
        assert_eq!(
            account_login_href(login_next(Some(
                "/login?next=/assets/acme/asset/a%252fb"
            ))),
            format!("{}/login", crate::select::ACCOUNT_ORIGIN)
        );
    }

    #[test]
    fn record_entries_open_drawer_over_their_list_on_mount_and_transition() {
        let register_list = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/register".to_owned()),
        );
        let register_record = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/register/ast-1".to_owned()),
        );
        let work_list = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/maintenance".to_owned()),
        );
        let work_record = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/maintenance/work-1".to_owned()),
        );
        let plan_list = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/plans".to_owned()),
        );
        let plan_record = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/plans/plan-1/overview".to_owned()),
        );
        assert_eq!(pane_for(&register_record), Some(Screen::Assets));
        assert_eq!(
            pane_for(&Entry::Link(Link::Asset("ast-1".to_owned()))),
            Some(Screen::Assets)
        );
        assert_eq!(pane_for(&work_record), Some(Screen::Work));
        assert_eq!(pane_for(&plan_record), Some(Screen::Plans));
        assert_eq!(pane_for(&register_list), None);
        assert_eq!(pane_for(&work_list), None);
        assert_eq!(pane_for(&plan_list), None);
        assert_eq!(pane_for(&Entry::Nav), None);
        assert_eq!(pane_for(&Entry::Unavailable), None);
        assert_eq!(
            pane_for(&Entry::Link(Link::FinancialAsset("fin-1".to_owned()))),
            None
        );
        assert_eq!(pane_for(&Entry::Link(Link::FinancialList)), None);
    }

    #[test]
    fn trap_next_cycles_wraps_and_fails_safe_on_empty_targets() {
        assert_eq!(trap_next(0, 3, false), 1);
        assert_eq!(trap_next(1, 3, false), 2);
        assert_eq!(trap_next(2, 3, false), 0);
        assert_eq!(trap_next(2, 3, true), 1);
        assert_eq!(trap_next(1, 3, true), 0);
        assert_eq!(trap_next(0, 3, true), 2);
        assert_eq!(trap_next(0, 1, false), 0);
        assert_eq!(trap_next(0, 1, true), 0);
        assert_eq!(trap_next(0, 0, false), 0);
        assert_eq!(trap_next(0, 0, true), 0);
        assert_eq!(trap_next(9, 3, false), 0);
        assert_eq!(trap_next(9, 3, true), 2);
    }

    #[test]
    fn list_open_drawer_preserves_the_filtered_list_under_the_shared_drawer() {
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("fn pane_for(entry: &Entry) -> Option<Screen>"));
        assert!(mount.contains("let mut drawer = use_signal(|| pane_for(&entry));"));
        assert_eq!(mount.matches("let pane = pane_for(&effect_entry);").count(), 2);
        assert_eq!(mount.matches("drawer.set(pane);").count(), 2);
        assert!(mount.contains("drawer.set(None);"));
        assert_eq!(mount.matches("autofocus: true").count(), 3);
        assert_eq!(mount.matches("id: DRAWER_CLOSE_ID").count(), 3);
        assert_eq!(mount.matches("NamedKey::Tab").count(), 3);
        assert_eq!(mount.matches("evt.prevent_default()").count(), 3);
        assert_eq!(mount.matches("trap_next(").count(), 3);
        assert!(mount.contains("defer_focus(DRAWER_CLOSE_ID)"));
        let chips_at = mount.find("for tabbed in Screen::all()").expect("chips");
        let chips = &mount[chips_at..];
        assert!(chips.contains("drawer.set(None);"));
        assert!(chips.find("drawer.set(None);").expect("chip clears drawer") < chips.find("screen.set(tabbed)").expect("chip sets screen"));
        assert!(mount.contains("class: \"fx-backdrop\""));
        assert!(mount.contains("class: \"fx-drawer\""));
        assert!(mount.contains("role: \"dialog\""));
        assert!(mount.contains("aria_modal: \"true\""));
        assert!(mount.contains("NamedKey::Escape"));
        assert!(mount.contains("screen.set(Screen::Assets);"));
        assert!(mount.contains("screen.set(Screen::Work);"));
        assert!(mount.contains("screen.set(Screen::Plans);"));
        assert_eq!(mount.matches("AssetsView { port: view.clone(), slug: slug.clone(), query: register_query.clone() }").count(), 2);
        assert_eq!(mount.matches("WorkView { port: view.clone(), slug: slug.clone(), status: work_status.clone() }").count(), 2);
        assert_eq!(mount.matches("PlansView { port: view.clone(), slug: slug.clone() }").count(), 2);
        assert!(mount.contains("erpx_ui::safe_nav_href(&href).then_some(href)"));
        assert!(mount.contains("/holdings/{slug}/services/assets/register"));
        assert!(mount.contains("/holdings/{slug}/services/assets/maintenance"));
        assert!(mount.contains("/holdings/{slug}/services/assets/plans"));
        assert!(mount.contains("asset_drawer"));
        assert!(mount.contains("work_drawer"));
        assert!(mount.contains("plan_drawer"));
        assert!(!mount.contains("financial_drawer"));
        let unavailable_at = mount.find("entry == Entry::Unavailable").expect("unavailable");
        let drawer_at = mount.find("class: \"fx-drawer\"").expect("drawer");
        let port_at = mount.find("HttpAssetsPort::new").expect("scoped port");
        assert!(unavailable_at < drawer_at);
        assert!(port_at < drawer_at);
    }

    #[test]
    fn product_entry_alias_opens_home_in_scope_and_fails_closed_outside_it() {
        for raw in [
            "/product-entry",
            "/product-entry?product=assets",
            "/product-entry#top",
            "/dom/product-entry",
            "/blitz/product-entry",
            "/assets/acme/product-entry",
            "/holdings/acme/product-entry",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/assets/acme/product-entry".to_owned())),
            entry_for("acme", Some("/assets/acme".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/product-entry".to_owned())),
            entry_for("acme", Some("/".to_owned()))
        );
        let record = entry_for("acme", Some("/assets/acme/asset/asset-1".to_owned()));
        let product_entry = entry_for("acme", Some("/product-entry".to_owned()));
        assert_eq!(follow(&record, &product_entry), Some((Screen::Home, None)));
        assert_eq!(follow(&product_entry, &product_entry), None);
        for raw in [
            "/product-entry/",
            "/product-entry/extra",
            "/dom/product-entry/",
            "/dom/product-entry/extra",
            "/blitz/product-entry/",
            "/blitz/product-entry/extra",
            "/assets/other/product-entry",
            "/assets/acme/product-entry/",
            "/assets/acme/product-entry/extra",
            "/holdings/other/product-entry",
            "/holdings/acme/product-entry/",
            "/holdings/acme/product-entry/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/assets//product-entry".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//product-entry".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &record,
                &entry_for("acme", Some("/holdings/other/product-entry".to_owned()))
            ),
            None
        );
    }

    #[test]
    fn account_login_href_carries_only_validated_assets_returns() {
        let origin = crate::select::ACCOUNT_ORIGIN;
        assert_eq!(gate(None), Gate::SignInRequired);
        assert_eq!(
            account_login_href(Some("/assets/acme/asset/asset-1".to_owned())),
            format!("{origin}/login?next=/assets/acme/asset/asset-1")
        );
        assert_eq!(
            account_login_href(Some("/assets/acme/asset/asset-1?tab=parts".to_owned())),
            format!("{origin}/login?next=/assets/acme/asset/asset-1%3Ftab%3Dparts")
        );
        assert_eq!(
            account_login_href(login_next(Some(
                "/login?next=%2Fassets%2Facme%2Fasset%2Fasset-1"
            ))),
            format!("{origin}/login?next=/assets/acme/asset/asset-1")
        );
        assert_eq!(
            account_login_href(Some(
                "/holdings/acme/services/assets/register/ast-1/overview".to_owned()
            )),
            format!("{origin}/login?next=/holdings/acme/services/assets/register/ast-1/overview")
        );
        for rejected in [
            None,
            Some(String::new()),
            Some("https://evil.example/login".to_owned()),
            Some("//evil.example/login".to_owned()),
            Some("/login".to_owned()),
            Some("/login?next=%2Fassets%2Facme".to_owned()),
            Some("/sso/authorize".to_owned()),
            Some("/api/auth/sign-in".to_owned()),
            Some("/product-entry".to_owned()),
            Some("/%6cogin".to_owned()),
            Some("/login%2fextra".to_owned()),
            Some("/%73so/authorize".to_owned()),
            Some("/assets/acme/asset/asset-1?token=secret".to_owned()),
            Some("/assets/acme/asset/asset-1?code=secret".to_owned()),
            Some("/assets/acme/asset/asset-1?state=secret".to_owned()),
            Some("/assets/acme/asset/asset-1?session_token=secret".to_owned()),
            Some("/assets/acme/asset/asset-1?error=secret".to_owned()),
            Some("/assets/acme/asset/asset-1?%74oken=secret".to_owned()),
            Some("/assets/acme/asset/asset-1?Token=secret".to_owned()),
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
        assert_eq!(login_expired(Some("/login?reason=sign_in")), Some(true));
        assert_eq!(login_expired(Some("/login?reason=other")), None);
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("return sign_in_required(raw);"));
        assert!(source.contains("fn sign_in_required(raw: Option<String>)"));
        assert!(source.contains("account_login_href(next)"));
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister";
        let role = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/services/assets/register".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for(
                "acme",
                Some("/choose-work-role?companyId=co1&next=/holdings/acme/home".to_owned())
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co1".to_owned(),
                next: "/holdings/acme/home".to_owned(),
                changed: false,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            role.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/services/assets/register".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-northstar".to_owned(),
                next: "/holdings/northstar/home".to_owned(),
                changed: false,
            }))
        );
        for raw in [
            "/choose-work-role".to_owned(),
            "/choose-work-role?companyId=co-acme".to_owned(),
            "/choose-work-role?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/choose-work-role?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fchoose-work-role".to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
            format!("/assets/acme/choose-work-role?companyId=co-acme&next={next}"),
            format!("/holdings/acme/branches/main/choose-work-role?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed work role link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/choose-work-role?companyId=co-acme&next={next}&extra=1#frag"
                ))
            ),
            role.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(&Entry::Nav, &role),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/services/assets/register".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &role), None);
        assert_eq!(pane_for(&role), None);
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "ast-role-choice");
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
        let source = include_str!("assets.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("role.next.split('/').nth(2) != Some(slug)"));
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("role.company == role_company"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_at = mount.find("role.company == role_company").expect("role gate");
        assert!(gate_at < role_at);
    }

    #[test]
    fn authenticated_missing_company_recovers_to_scoped_role_choice() {
        let next = "%2Fholdings%2Facme%2Fservices%2Fassets%2Fmaintenance";
        assert_eq!(
            role_recovery(
                "acme",
                Some(&format!(
                    "/choose-work-role?companyId=co-acme&next={next}"
                )),
                Some("u-1"),
            ),
            Some(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/services/assets/maintenance".to_owned(),
                changed: false,
            })
        );
        assert_eq!(
            role_recovery(
                "acme",
                Some(&format!(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=access-changed"
                )),
                Some("u-1"),
            ),
            Some(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/services/assets/maintenance".to_owned(),
                changed: true,
            })
        );
        assert_eq!(
            role_recovery(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fservices%252Fassets%252Fmaintenance"),
                Some("u-1"),
            ),
            Some(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/services/assets/maintenance".to_owned(),
                changed: false,
            })
        );
        let choose_url = format!("/choose-work-role?companyId=co-acme&next={next}");
        for (raw, user) in [
            (choose_url.as_str(), None),
            ("/choose-work-role?next=%2Fholdings%2Facme%2Fhome", Some("u-1")),
            (
                "/choose-work-role?companyId=co-acme&next=%2Fchoose-work-role",
                Some("u-1"),
            ),
            (
                "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fservices%2Fassets%2Fmaintenance",
                Some("u-1"),
            ),
            ("/holdings/acme/services/assets/maintenance", Some("u-1")),
            ("/assets/maintenance", Some("u-1")),
            ("", Some("u-1")),
        ] {
            assert_eq!(role_recovery("acme", Some(raw), user), None, "{raw:?}");
        }
        assert_eq!(role_recovery("acme", None, Some("u-1")), None);
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let recovery_at = mount.find("role_recovery(&stand.slug").expect("recovery");
        let signin_at = mount
            .rfind("return sign_in_required(raw);")
            .expect("gate sign in view");
        assert!(recovery_at < signin_at);
        assert!(mount.contains("held_user.as_deref()"));
        assert_eq!(mount.matches("return sign_in_required(raw);").count(), 2);
    }

    #[test]
    fn role_choice_change_within_mount_remounts_instead_of_reusing_pick_state() {
        let first = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/services/assets/register".to_owned(),
            changed: false,
        }));
        let second_role = crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/home".to_owned(),
            changed: false,
        };
        let second = Entry::Link(Link::RoleChoice(second_role.clone()));
        assert_eq!(
            follow(&first, &second),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(second_role))
            ))
        );
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains(
            "key: \"{scope}-{Screen::RoleChoice.key()}-{role.company}-{role.next}-{role.changed}\""
        ));
    }

    #[test]
    fn shell_launch_opens_the_typed_assets_destination_in_scope() {
        let register = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1";
        assert_eq!(
            entry_for("acme", Some(register.to_owned())),
            Entry::Link(Link::Register("ast-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(register.to_owned())),
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/ast-1".to_owned())
            )
        );
        assert_eq!(
            entry_for("acme", Some("/dom/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fmaintenance%2Fwork-1".to_owned())),
            Entry::Link(Link::Work("work-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/blitz/launch?companyId=co-acme&next=%2Fholdings%2Facme%2F%40record%2Fservices%2Fassets%2Fplans%2Fplan-1".to_owned())),
            Entry::Link(Link::Plan("plan-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Fops%2Fservices%2Fassets%2Faccounting%2Ffin-1".to_owned())),
            Entry::Link(Link::FinancialAsset("fin-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%3FrecordSection%3Doverview".to_owned())),
            Entry::Link(Link::Register("ast-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fproduct-entry".to_owned())),
            Entry::Nav
        );
        let first = entry_for("acme", Some("/holdings/acme/services/assets/register/ast-1".to_owned()));
        let second = entry_for("acme", Some(register.to_owned()));
        assert_eq!(follow(&first, &second), None);
        let next_register = entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-2".to_owned()));
        assert_eq!(
            follow(&first, &next_register),
            Some((Screen::Asset, Some(Link::Register("ast-2".to_owned()))))
        );
    }

    #[test]
    fn shell_launch_into_role_choice_preserves_the_record_destination() {
        let role = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/services/assets/register/ast-1/overview".to_owned(),
            changed: true,
        }));
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fservices%252Fassets%252Fregister%252Fast-1%252Foverview%26notice%3Daccess-changed".to_owned())
            ),
            role.clone()
        );
        assert_eq!(
            follow(&Entry::Nav, &role),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/services/assets/register/ast-1/overview".to_owned(),
                    changed: true,
                }))
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fservices%252Fassets%252Fregister%252Fast-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fservices%252Fassets%252Fregister%252Fast-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            launch_company(Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fhome")),
            Some("co-acme".to_owned())
        );
    }

    #[test]
    fn shell_launch_fails_closed_on_unsafe_or_unscoped_redirection() {
        for raw in [
            "/launch",
            "/launch?companyId=co-acme",
            "/launch?next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
            "/launch?companyId=&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
            "/launch?companyId=co+acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
            "/launch?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
            "/launch?companyId=co-acme&next=%2F",
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
            "/launch?companyId=co-acme&next=%252Fholdings%252Facme%252Fservices%252Fassets%252Fregister",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%25252Fholdings%25252Facme%25252Fservices%25252Fassets%25252Fregister%25252Fast-1",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%5Cassets%2Fregister",
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fservices%2Fassets%2Fregister",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches",
            "/launch?companyId=co-acme&next=%2Fholdings%2Fac2fe%2Fservices%2Fassets%2Fregister",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%3Ftoken%3Dsecret",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%3FcompanyId%3Dco-other",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%3FcompanyId%3Dco-acme",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%3F%63ompanyId%3Dco-other",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%3FCOMPANYID%3Dco-other",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%3Fx%3D1%26companyId%3Dco-other",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%3FcompanyId",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2F%2e%2e",
            "/launch/",
            "/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
            "/dom/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
            "/blitz/launch/?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let direct = entry_for(
            "acme",
            Some("/holdings/acme/services/assets/register/ast-1".to_owned()),
        );
        let wrapped = entry_for(
            "acme",
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%3FcompanyId%3Dco-other".to_owned()),
        );
        assert_eq!(wrapped, Entry::Unavailable);
        assert_eq!(follow(&direct, &wrapped), None);
        let long_company = "x".repeat(129);
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/launch?companyId={long_company}&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister"
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            launch_params(Some("companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister")),
            Some((
                "co-acme".to_owned(),
                "/holdings/acme/services/assets/register".to_owned()
            ))
        );
        assert_eq!(
            launch_params(Some("companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister&next=%2Fholdings%2Facme%2Fhome")),
            None
        );
        assert_eq!(
            launch_company(Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister")),
            Some("co-acme".to_owned())
        );
        assert_eq!(launch_company(Some("/dom/launch?companyId=co-acme&next=%2Fx")), Some("co-acme".to_owned()));
        assert_eq!(launch_company(Some("/assets/acme/asset/asset-1")), None);
        assert_eq!(launch_company(Some("/launch?next=%2Fx")), None);
        assert_eq!(launch_company(None), None);
    }

    #[test]
    fn shell_launch_keeps_company_scope_at_mount_behind_the_gate() {
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let company_at = mount
            .find("launch_company(raw_route(&stand.slug).as_deref())")
            .expect("launch company");
        assert!(gate_at < company_at);
        assert!(mount.contains("company.as_str() != role_company.as_str()"));
        assert!(mount.contains("Entry::Unavailable"));
        assert_eq!(
            launch_company(Some("/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister")),
            Some("co-other".to_owned())
        );
        assert_ne!(
            launch_company(Some("/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister")),
            Some("co-acme".to_owned())
        );
    }

    #[test]
    fn direct_record_link_company_scope_checked_at_mount_behind_gate() {
        let base = "/holdings/acme/services/assets/register/ast-1";
        assert!(link_company_ok(Some(base), "co-acme"));
        assert!(link_company_ok(Some("/assets/acme/asset/ast-1"), "co-other"));
        assert!(link_company_ok(None, "co-acme"));
        assert!(link_company_ok(
            Some("/holdings/acme/services/assets/register/ast-1?x=1#?companyId=co-other"),
            "co-acme"
        ));
        assert!(link_company_ok(
            Some("/holdings/acme/services/assets/register/ast-1?companyId=co-acme"),
            "co-acme"
        ));
        assert!(link_company_ok(
            Some("/holdings/acme/services/assets/register/ast-1?%63ompanyId=co-acme"),
            "co-acme"
        ));
        for raw in [
            "/holdings/acme/services/assets/register/ast-1?companyId=co-other",
            "/holdings/acme/services/assets/register/ast-1?companyId=co-acme&companyId=co-acme",
            "/holdings/acme/services/assets/register/ast-1?companyId=",
            "/holdings/acme/services/assets/register/ast-1?companyId=co+acme",
            "/holdings/acme/services/assets/register/ast-1?companyId=%zz",
            "/assets/acme/asset/ast-1?companyId=co-other",
            "/holdings/acme/services/assets/maintenance/work-1?companyId=co-other",
            "/holdings/acme/services/assets/plans/plan-1?companyId=co-other",
            "/holdings/acme/services/assets/accounting/fin-1?companyId=co-other",
            "/holdings/acme/services/assets/register/ast-1?%63ompanyId=co-other",
            "/holdings/acme/services/assets/register/ast-1?COMPANYID=co-other",
            "/holdings/acme/services/assets?companyId=co-other",
            "/holdings/acme/services/assets?companyId=co-acme&companyId=co-acme",
            "/holdings/acme/product-entry?companyId=co-other",
            "/product-entry?companyId=%zz",
            "/assets/acme?companyId=co-other",
            "/assets/acme/product-entry?companyId=co-other",
        ] {
            assert!(!link_company_ok(Some(raw), "co-acme"), "{raw}");
        }
        assert!(link_company_ok(
            Some("/holdings/acme/services/assets?companyId=co-acme"),
            "co-acme"
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets?companyId=co-other".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/services/assets/register/ast-1?companyId=co-other".to_owned())
            ),
            Entry::Link(Link::Register("ast-1".to_owned()))
        );
        let source = include_str!("assets.rs");
        let start = source.find("pub fn AssetsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let launch_at = mount
            .find("launch_company(raw_route(&stand.slug).as_deref())")
            .expect("launch company");
        let link_at = mount
            .find("link_company_ok(raw_route(&stand.slug).as_deref(), &role_company)")
            .expect("link company");
        assert!(gate_at < launch_at && launch_at < link_at);
        assert!(mount.contains("entry != Entry::Unavailable"));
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
        assert_eq!(entry, super::Entry::Link(super::Link::WorkList(String::new())));
        assert_eq!(
            super::follow(&super::Entry::Nav, &entry),
            Some((super::Screen::Work, Some(super::Link::WorkList(String::new()))))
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
