use std::sync::Arc;

use dioxus::prelude::*;
use erpx_admin_product_ui::{
    screens::AssignmentRecordSection, screens::BrandWorkspaceScreen,
    screens::CommercialPackagesScreen, screens::DirectoryObjectsScreen,
    screens::IamWorkspaceScreen, screens::OperationsSection, screens::OrganizationWorkspaceScreen,
    screens::PositionRecord, AdminEntry, AdminPort, HttpAdminPort, RecordKind,
};

use crate::select::{Gate, gate};

mod workflow;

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

#[cfg(any(not(target_arch = "wasm32"), test))]
fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

fn workflow_key(slug: &str, product: &str, workflow: &str) -> String {
    format!("{slug}\u{1f}workflow\u{1f}{product}\u{1f}{workflow}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(String, String),
    Assignment(String, String),
    Workflow(String, String),
    Position(String, String),
    ProviderPackages,
    PlatformOperations,
    ManageErpx,
    Organization,
    Operations,
    Brand,
    DirectoryObjects,
    Accounts,
    IamGroups,
    Unavailable,
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn pct_strict(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex_value(*bytes.get(index + 1)?)?;
            let low = hex_value(*bytes.get(index + 2)?)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn admin_section_root(path: &str) -> bool {
    matches!(
        path,
        "/" | "/product-entry" | "/dom" | "/dom/" | "/blitz" | "/blitz/"
            | "/dom/product-entry" | "/blitz/product-entry"
    )
}

fn platform_operations_entry(raw: &str) -> bool {
    let head = raw.split('#').next().unwrap_or_default();
    let Some((path, query)) = head.split_once('?') else {
        return false;
    };
    if !admin_section_root(path) {
        return false;
    }
    let mut count = 0;
    let mut value = None;
    for pair in query.split('&') {
        if pair == "product" {
            count += 1;
            value = None;
        } else if let Some(product) = pair.strip_prefix("product=") {
            count += 1;
            value = pct_strict(product);
        }
    }
    count == 1 && value.as_deref() == Some("platform_administration")
}

fn manage_erpx_entry(raw: &str) -> bool {
    let head = raw.split('#').next().unwrap_or_default();
    let Some((path, query)) = head.split_once('?') else {
        return false;
    };
    if !admin_section_root(path) {
        return false;
    }
    let mut count = 0;
    let mut value = None;
    for pair in query.split('&') {
        if pair == "product" {
            count += 1;
            value = None;
        } else if let Some(product) = pair.strip_prefix("product=") {
            count += 1;
            value = pct_strict(product);
        }
    }
    count == 1 && value.as_deref() == Some("manage_erpx")
}

fn operations_entry(raw: &str) -> bool {
    let head = raw.split('#').next().unwrap_or_default();
    let Some((path, query)) = head.split_once('?') else {
        return false;
    };
    if !admin_section_root(path) {
        return false;
    }
    let mut count = 0;
    let mut value = None;
    for pair in query.split('&') {
        if pair == "product" {
            count += 1;
            value = None;
        } else if let Some(product) = pair.strip_prefix("product=") {
            count += 1;
            value = pct_strict(product);
        }
    }
    count == 1 && value.as_deref() == Some("operations")
}

fn organization_entry(raw: &str) -> bool {
    let head = raw.split('#').next().unwrap_or_default();
    let Some((path, query)) = head.split_once('?') else {
        return false;
    };
    if !admin_section_root(path) {
        return false;
    }
    let mut count = 0;
    let mut value = None;
    for pair in query.split('&') {
        if pair == "product" {
            count += 1;
            value = None;
        } else if let Some(product) = pair.strip_prefix("product=") {
            count += 1;
            value = pct_strict(product);
        }
    }
    count == 1 && value.as_deref() == Some("organization")
}

fn brand_entry(raw: &str) -> bool {
    let head = raw.split('#').next().unwrap_or_default();
    let Some((path, query)) = head.split_once('?') else {
        return false;
    };
    if !admin_section_root(path) {
        return false;
    }
    let mut count = 0;
    let mut value = None;
    for pair in query.split('&') {
        if pair == "product" {
            count += 1;
            value = None;
        } else if let Some(product) = pair.strip_prefix("product=") {
            count += 1;
            value = pct_strict(product);
        } else if pct_strict(pair.split_once('=').map(|(key, _)| key).unwrap_or(pair))
            .as_deref()
            == Some("product")
        {
            count += 1;
            value = None;
        }
    }
    count == 1 && value.as_deref() == Some("brand")
}

fn kind_ok(kind: &str) -> bool {
    RecordKind::parse(kind).is_some() || matches!(kind, "agent" | "agent_catalog")
}

fn commercial_entry(raw: &str) -> bool {
    let head = raw.split('#').next().unwrap_or_default();
    let Some((path, query)) = head.split_once('?') else {
        return false;
    };
    if !admin_section_root(path) {
        return false;
    }
    let mut count = 0;
    let mut value = None;
    for pair in query.trim_start_matches('?').split('&') {
        if pair == "product" {
            count += 1;
            value = None;
        } else if let Some(product) = pair.strip_prefix("product=") {
            count += 1;
            value = pct_strict(product);
        } else if pct_strict(pair.split_once('=').map(|(key, _)| key).unwrap_or(pair))
            .as_deref()
            == Some("product")
        {
            count += 1;
            value = None;
        }
    }
    count == 1 && value.as_deref() == Some("commercial")
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let commercial_section = commercial_entry(&raw);
    if commercial_section {
        return if slug.is_empty() {
            Entry::Unavailable
        } else {
            Entry::ProviderPackages
        };
    }
    if path.starts_with("/holdings/") {
        return entry_for_holding(path, slug);
    }
    if path.starts_with("/provider/commercial/packages") {
        if path == "/provider/commercial/packages" && !slug.is_empty() {
            return Entry::ProviderPackages;
        }
        return Entry::Unavailable;
    }
    if platform_operations_entry(&raw) {
        return if slug == "erpx" {
            Entry::PlatformOperations
        } else {
            Entry::Unavailable
        };
    }
    if manage_erpx_entry(&raw) {
        return if slug == "erpx" {
            Entry::ManageErpx
        } else {
            Entry::Unavailable
        };
    }
    if organization_entry(&raw) {
        return if slug.is_empty() {
            Entry::Unavailable
        } else {
            Entry::Organization
        };
    }
    if operations_entry(&raw) {
        return if slug == "erpx" {
            Entry::Operations
        } else {
            Entry::Unavailable
        };
    }
    if !slug.is_empty() && brand_entry(&raw) {
        return Entry::Brand;
    }
    if !path.starts_with("/admin/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "admin" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5
        || parts[0] != ""
        || parts[1] != "admin"
        || parts[2] != slug
        || slug.is_empty()
    {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) || !kind_ok(parts[3]) {
        return Entry::Unavailable;
    }
    Entry::Link(parts[3].to_owned(), id.to_owned())
}

fn entry_for_holding(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 4
        && parts[1] == "holdings"
        && parts[2] == "erpx"
        && parts[3] == "erpx-management"
        && slug == "erpx"
        && (parts.len() == 4 || (parts.len() == 5 && parts[4].is_empty()))
    {
        return Entry::ManageErpx;
    }
    if parts.len() >= 4
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && (parts.len() == 4 || (parts.len() == 5 && parts[4].is_empty()))
    {
        return Entry::Unavailable;
    }
    let scoped_owner = if parts.len() >= 6
        && parts[1] == "holdings"
        && parts[3] == "branches"
        && parts[4].trim() == parts[4]
        && id_ok(parts[4])
        && !matches!(parts[4], "." | "..")
    {
        if parts.get(5) == Some(&"departments") {
            if parts.len() >= 8
                && parts[6].trim() == parts[6]
                && id_ok(parts[6])
                && !matches!(parts[6], "." | "..")
            {
                Some(7usize)
            } else {
                None
            }
        } else {
            Some(5usize)
        }
    } else if parts.len() >= 6
        && parts[1] == "holdings"
        && parts[3] == "departments"
        && parts[4].trim() == parts[4]
        && id_ok(parts[4])
        && !matches!(parts[4], "." | "..")
    {
        Some(5usize)
    } else {
        None
    };
    if scoped_owner.is_some_and(|owner| {
        parts.get(owner) == Some(&"erpx-management")
            && (parts.len() == owner + 1
                || (parts.len() == owner + 2 && parts[owner + 1].is_empty()))
    }) {
        return Entry::Unavailable;
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "iam"
    {
        if slug.is_empty() || parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts.len() == 6 && parts[5].is_empty() {
            return Entry::Unavailable;
        }
        if parts.len() >= 9
            && parts[5] == "groups"
            && parts[6] == "records"
            && parts[7] == "iam_group"
        {
            if parts.len() > 10 {
                return Entry::Unavailable;
            }
            let id = parts[8];
            if id.trim() != id || !id_ok(id) {
                return Entry::Unavailable;
            }
            if parts.len() == 10 && parts[9] != "overview" {
                return Entry::Unavailable;
            }
            return Entry::IamGroups;
        }
        return Entry::Nav;
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "directory"
        && parts[6] == "objects"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 7 {
            return Entry::Unavailable;
        }
        return Entry::DirectoryObjects;
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "organization"
        && parts[6] == "position"
    {
        if slug.is_empty() || parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts.len() == 7 {
            return Entry::Organization;
        }
        if parts.len() > 9 {
            return Entry::Unavailable;
        }
        let id = parts[7];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts.len() == 9 && parts[8] == "directory" {
            return Entry::Unavailable;
        }
        let section = if parts.len() == 9 {
            match parts[8] {
                "policies" => "policies",
                "delivery" => "operations",
                _ => return Entry::Unavailable,
            }
        } else {
            "policies"
        };
        return Entry::Position(id.to_owned(), section.to_owned());
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "brand"
    {
        if slug.is_empty() || parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts.len() == 5 {
            return Entry::Brand;
        }
        if parts.len() == 6 && parts[5].is_empty() {
            return Entry::Unavailable;
        }
    }
    if parts.len() >= 6
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "organization"
    {
        if parts.len() == 6 {
            return if slug.is_empty() || parts[2] != slug {
                Entry::Unavailable
            } else {
                Entry::Organization
            };
        }
        if parts.len() == 7 && parts[6].is_empty() {
            return Entry::Unavailable;
        }
        if parts.len() == 7
            && matches!(
                parts[6],
                "company" | "department" | "branch" | "level" | "person" | "team"
            )
        {
            return if slug.is_empty() || parts[2] != slug {
                Entry::Unavailable
            } else {
                Entry::Organization
            };
        }
        if parts.len() == 7 && parts[6] == "unassigned" {
            return Entry::Unavailable;
        }
        if parts.len() == 8
            && parts[7].is_empty()
            && matches!(
                parts[6],
                "company" | "department" | "branch" | "level" | "person" | "team" | "unassigned"
            )
        {
            return Entry::Unavailable;
        }
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "resources"
        && parts[6] == "accounts"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 7 {
            return Entry::Unavailable;
        }
        return Entry::Accounts;
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[3] == "admin"
        && parts[4] == "workflows"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 8 || parts[7] != "graph" {
            return Entry::Unavailable;
        }
        let product = parts[5];
        let workflow = parts[6];
        if product.trim() != product
            || workflow.trim() != workflow
            || !id_ok(product)
            || !id_ok(workflow)
            || matches!(product, "." | "..")
            || matches!(workflow, "." | "..")
        {
            return Entry::Unavailable;
        }
        return Entry::Workflow(product.to_owned(), workflow.to_owned());
    }
    if parts.len() < 7
        || parts[1] != "holdings"
        || parts[3] != "administration"
        || parts[4] != "agents"
        || parts[5] != "records"
        || !matches!(parts[6], "agent_assignment" | "agent_invocation" | "agent_pool")
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug || (parts.len() != 8 && parts.len() != 9) {
        return Entry::Unavailable;
    }
    let id = parts[7];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts[6] == "agent_assignment" {
        let section = if parts.len() == 9 {
            if parts[8].is_empty() {
                return Entry::Unavailable;
            }
            parts[8].to_owned()
        } else {
            "overview".to_owned()
        };
        return Entry::Assignment(id.to_owned(), section);
    }
    if parts.len() == 9 && parts[8] != "overview" {
        return Entry::Unavailable;
    }
    Entry::Link(parts[6].to_owned(), id.to_owned())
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
        if let Some(route) = crate::select::setting("ERPX_ADMIN_ROUTE") {
            return Some(route);
        }
        if let Some(route) = synthesized_route(slug) {
            return Some(route);
        }
        crate::select::standalone_section_route(crate::select::Product::Admin)
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    let kind = crate::select::setting("ERPX_ADMIN_RECORD_KIND")?;
    if !kind_ok(&kind) {
        return None;
    }
    let id = crate::select::setting("ERPX_ADMIN_RECORD_ID").and_then(|value| clean_id(&value))?;
    Some(format!("/admin/{slug}/{kind}/{id}"))
}

fn session_stamp(headers: &[(String, String)]) -> String {
    let mut out = format!("{}:", headers.len());
    for (name, value) in headers {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in name.bytes().chain(value.bytes()) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        out.push_str(&format!("{}:{name}:{}:{hash:x};", value.len(), name.len()));
    }
    out
}

fn port_key(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: Option<&erpx_client::Context>,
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
    let mut out = String::new();
    push(&mut out, base);
    push(&mut out, slug);
    out.push_str(&session_stamp(headers));
    push_opt(&mut out, user);
    match context {
        Some(context) => {
            push(&mut out, context.company());
            push(&mut out, context.assignment());
            push(&mut out, &context.revision().to_string());
            push(&mut out, &context.assignment_version().to_string());
            push_opt(&mut out, context.branch());
            push_opt(&mut out, context.department());
            push_opt(&mut out, context.module());
            push_opt(&mut out, context.destination());
            push_opt(&mut out, context.proof());
        }
        None => {
            for _ in 0..8 {
                out.push_str("-;");
            }
        }
    }
    out
}

#[component]
pub fn AdminStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("ADMIN");
    let fallback = crate::select::context("ADMIN");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let opened = gate(held_context);
    let key_context = match &opened {
        Gate::Open(context) => Some(context.clone()),
        Gate::SignInRequired => None,
    };
    let key = port_key(
        &stand.base,
        &stand.slug,
        &stand.headers,
        key_context.as_ref(),
        held_user.as_deref(),
    );
    let mut port_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn AdminPort>>)
    });
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "admin-root",
                section { class: "admin-card", aria_label: "Admin sign in required",
                    h2 { class: "admin-h2", "Sign in required" }
                    p { class: "admin-muted", "Sign in and choose a company workspace to open Admin." }
                }
            }
        };
    };
    let slug = stand.slug.clone();
    let current = port_memo.read().clone();
    if current.0 != key || current.1.is_none() {
        let mut http = HttpAdminPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context);
        if let Some(user_id) = held_user.clone() {
            http = http.with_context_user(user_id);
        }
        let built: Arc<dyn AdminPort> = Arc::new(http);
        port_memo.set((key.clone(), Some(built)));
    }
    let port = port_memo.read().clone().1.expect("memoized admin port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "admin-root",
                section { class: "admin-card", aria_label: "Admin record link unavailable",
                    h2 { class: "admin-h2", "Record link unavailable" }
                    p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    if entry == Entry::ProviderPackages {
        return rsx! {
            { CommercialPackagesScreen(port, slug) }
        };
    }
    if entry == Entry::PlatformOperations
        || entry == Entry::ManageErpx
        || entry == Entry::Operations
    {
        let mut platform_http = HttpAdminPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        );
        if let Some(user_id) = held_user.clone() {
            platform_http = platform_http.with_context_user(user_id);
        }
        let platform_port: Arc<dyn AdminPort> = Arc::new(platform_http);
        return rsx! {
            { OperationsSection(platform_port, slug, None, None) }
        };
    }
    if entry == Entry::DirectoryObjects {
        return rsx! {
            { DirectoryObjectsScreen(port, slug) }
        };
    }
    if entry == Entry::Accounts || entry == Entry::IamGroups {
        return rsx! {
            { IamWorkspaceScreen(port, slug) }
        };
    }
    if entry == Entry::Brand {
        return rsx! {
            { BrandWorkspaceScreen(port, slug) }
        };
    }
    if entry == Entry::Organization {
        return rsx! {
            { OrganizationWorkspaceScreen(port, slug) }
        };
    }
    if let Entry::Workflow(product, workflow) = &entry {
        let Some(stamped) = key_context.clone() else {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        };
        let scope = workflow_key(&slug, product, workflow);
        return rsx! {
            div { key: "{scope}",
                { workflow::editor(stand.base.clone(), slug.clone(), stand.headers.clone(), product.clone(), workflow.clone(), stamped) }
            }
        };
    }
    if let Entry::Assignment(id, section) = &entry {
        return rsx! {
            { AssignmentRecordSection(port, slug, id.clone(), section.clone()) }
        };
    }
    if let Entry::Position(id, section) = &entry {
        if section != "policies" {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        }
        return rsx! {
            { PositionRecord(port, slug, id.clone()) }
        };
    }
    let (detail_kind, detail_id) = match entry {
        Entry::Link(kind, id) => (Some(kind), Some(id)),
        Entry::Nav
        | Entry::ProviderPackages
        | Entry::PlatformOperations
        | Entry::ManageErpx
        | Entry::Organization
        | Entry::Operations
        | Entry::Brand
        | Entry::DirectoryObjects
        | Entry::Accounts
        | Entry::IamGroups
        | Entry::Unavailable
        | Entry::Assignment(..)
        | Entry::Position(..)
        | Entry::Workflow(..) => {
            (None, None)
        }
    };
    rsx! {
        { AdminEntry(port, slug, detail_kind, detail_id) }
    }
}

#[cfg(test)]
mod tests {
    use super::Gate;

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(super::gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = super::gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn denied_or_contested_context_never_opens_admin() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, assignment, revision, version, None, None)
                .expect("context")
        };
        let live = ctx("co-acme", "as-7", 4, 2);
        let fallback = ctx("co-acme", "as-7", 4, 2);
        assert_eq!(super::gate(None), Gate::SignInRequired);
        for denied in [
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(Some(live.clone()), None, true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, None, true)
                .ok()
                .flatten(),
        ] {
            assert_eq!(super::gate(denied), Gate::SignInRequired);
        }
        for contested in [
            ctx("co-other", "as-7", 4, 2),
            ctx("co-acme", "as-9", 4, 2),
            ctx("co-acme", "as-7", 5, 2),
            ctx("co-acme", "as-7", 4, 3),
        ] {
            let mismatched =
                crate::select::resolve_context(Some(live.clone()), Some(contested.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(super::gate(mismatched), Gate::SignInRequired);
            let flipped =
                crate::select::resolve_context(Some(contested.clone()), Some(live.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(super::gate(flipped), Gate::SignInRequired);
        }
        let agreed =
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), false)
                .ok()
                .flatten();
        assert!(matches!(super::gate(agreed), Gate::Open(_)));
        let fallback_only =
            crate::select::resolve_context(None, Some(fallback), false)
                .ok()
                .flatten();
        assert!(matches!(super::gate(fallback_only), Gate::Open(_)));
        let live_only = crate::select::resolve_context(Some(live), None, false)
            .ok()
            .flatten();
        assert!(matches!(super::gate(live_only), Gate::Open(_)));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_admin_fetch() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert!(!source[..start].contains("fn live_context"));
        assert!(!source[..start].contains("fn use_bound_context"));
        assert!(!source[..start].contains("fn company_selector"));
        assert_eq!(mount.matches("use_signal").count(), 1);
        assert!(!mount.contains("live_context("));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpAdminPort::new").expect("port");
        let view = mount.find("AdminEntry").expect("view");
        let resolved = mount.find("resolve_context").expect("resolved context");
        let fallback_at = mount
            .find("crate::select::context(\"ADMIN\")")
            .expect("fallback");
        let signin = mount.find("Sign in required").expect("sign in view");
        assert!(boot < resolved && resolved < gate_at);
        assert!(fallback_at < resolved);
        assert!(gate_at < signin && signin < port);
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(source.contains("crate::select::use_bound_context(&stand)"));
        assert!(mount.contains("(held_context, held_user, denied)"));
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
    }

    #[test]
    fn platform_operations_section_opens_only_on_erpx_shared_entry() {
        for raw in [
            "/?product=platform_administration",
            "/product-entry?product=platform_administration",
            "/?product=platform_administration&tab=health",
            "/?product=%70latform_administration",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::PlatformOperations,
                "{raw}"
            );
        }
        for slug in ["acme", "local", ""] {
            assert_eq!(
                super::entry_for(slug, Some("/?product=platform_administration".to_owned())),
                super::Entry::Unavailable,
                "{slug}"
            );
        }
        for raw in [
            "/?product=platform_administration&product=platform_administration",
            "/?product",
            "/?product=",
            "/?product=Platform_Administration",
            "/?product=platform-administration",
            "/?product=platform_administratio",
            "/nowhere?product=platform_administration",
            "/?product=admin",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }
    #[test]
    fn standalone_mount_dispatches_platform_operations_to_operations_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::OperationsSection"));
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let operations_at = mount
            .find("Entry::PlatformOperations")
            .expect("operations branch");
        let screen_at = mount
            .find("OperationsSection(platform_port, slug, None, None)")
            .expect("screen");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < operations_at && operations_at < screen_at && screen_at < view);
        let branch = &mount[operations_at..screen_at];
        assert!(branch.contains("HttpAdminPort::new"), "{branch}");
        assert!(branch.contains(".with_context_user(user_id)"), "{branch}");
        assert!(!branch.contains(".with_context(context)"), "{branch}");
        assert!(!branch.contains("OperationsSection(port, slug"), "{branch}");
    }
    #[test]
    fn manage_erpx_section_opens_operations_only_on_erpx_shared_entry() {
        for raw in [
            "/?product=manage_erpx",
            "/product-entry?product=manage_erpx",
            "/?product=manage_erpx&tab=health",
            "/?product=%6Danage_erpx",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::ManageErpx,
                "{raw}"
            );
        }
        for slug in ["acme", "local", ""] {
            assert_eq!(
                super::entry_for(slug, Some("/?product=manage_erpx".to_owned())),
                super::Entry::Unavailable,
                "{slug}"
            );
        }
        for raw in [
            "/?product=manage_erpx&product=manage_erpx",
            "/?product",
            "/?product=",
            "/?product=Manage_Erpx",
            "/?product=manage-erpx",
            "/?product=manage_erpxx",
            "/nowhere?product=manage_erpx",
            "/?product=admin",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }
    #[test]
    fn holding_erpx_management_opens_operations_only_in_erpx_holding() {
        for raw in [
            "/holdings/erpx/erpx-management",
            "/holdings/erpx/erpx-management/",
            "/holdings/erpx/erpx-management?product=manage_erpx",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::ManageErpx,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/holdings/acme/erpx-management".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("", Some("/holdings/erpx/erpx-management".to_owned())),
            super::Entry::Unavailable
        );
    }
    #[test]
    fn holding_erpx_management_malformed_and_cross_holding_fails_closed() {
        for raw in [
            "/holdings/erpx/erpx-management?tab=health",
            "/holdings/erpx/erpx-management#top",
            "/holdings/erpx/erpx-management/?product=manage_erpx",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::ManageErpx,
                "{raw}"
            );
        }
        for (slug, raw) in [
            ("erpx", "/holdings/acme/erpx-management"),
            ("erpx", "/holdings/ERPX/erpx-management"),
            ("ERPX", "/holdings/erpx/erpx-management"),
            ("erpx", "/holdings//erpx-management"),
            ("acme", "/holdings/acme/erpx-management?product=manage_erpx"),
            ("erpx", "/holdings/%65rpx/erpx-management"),
            ("acme", "/holdings/erpx/branches/main/erpx-management"),
        ] {
            assert_eq!(
                super::entry_for(slug, Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{slug} {raw}"
            );
        }
    }
    #[test]
    fn standalone_mount_dispatches_manage_erpx_to_operations_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::OperationsSection"));
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let manage_at = mount.find("Entry::ManageErpx").expect("manage branch");
        let screen_at = mount[manage_at..]
            .find("OperationsSection(platform_port, slug, None, None)")
            .map(|at| manage_at + at)
            .expect("screen");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < manage_at && manage_at < screen_at && screen_at < view);
        let branch = &mount[manage_at..screen_at];
        assert!(branch.contains("HttpAdminPort::new"), "{branch}");
        assert!(branch.contains(".with_context_user(user_id)"), "{branch}");
        assert!(!branch.contains(".with_context(context)"), "{branch}");
        assert!(!branch.contains("OperationsSection(port, slug"), "{branch}");
    }
    #[test]
    fn operations_section_opens_only_on_erpx_shared_entry() {
        for raw in [
            "/?product=operations",
            "/product-entry?product=operations",
            "/?product=operations&tab=health",
            "/?product=%6fperations",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::Operations,
                "{raw}"
            );
        }
        for slug in ["acme", "local", ""] {
            assert_eq!(
                super::entry_for(slug, Some("/?product=operations".to_owned())),
                super::Entry::Unavailable,
                "{slug}"
            );
        }
        for raw in [
            "/?product=operations&product=operations",
            "/?product",
            "/?product=",
            "/?product=Operations",
            "/?product=OPERATIONS",
            "/?product=operation",
            "/?product=operationsx",
            "/nowhere?product=operations",
            "/?product=admin",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/erpx/projects-routines/operations?product=operations",
            "/holdings/erpx/projects-routines/operations",
            "/holdings/erpx/projects-routines/operations/op-1/overview?product=operations",
        ] {
            assert_ne!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::Operations,
                "{raw}"
            );
        }
    }
    #[test]
    fn standalone_mount_dispatches_operations_to_operations_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::OperationsSection"));
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let operations_at = mount.find("Entry::Operations").expect("operations branch");
        let screen_at = mount[operations_at..]
            .find("OperationsSection(platform_port, slug, None, None)")
            .map(|at| operations_at + at)
            .expect("screen");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < operations_at && operations_at < screen_at && screen_at < view);
        let branch = &mount[operations_at..screen_at];
        assert!(branch.contains("HttpAdminPort::new"), "{branch}");
        assert!(branch.contains(".with_context_user(user_id)"), "{branch}");
        assert!(!branch.contains(".with_context(context)"), "{branch}");
        assert!(!branch.contains("OperationsSection(port, slug"), "{branch}");
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(super::entry_for("acme", None), super::Entry::Nav);
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/agent_session/s-1".to_owned())),
            super::Entry::Link("agent_session".to_owned(), "s-1".to_owned())
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/admin/acme/agent_invocation/ai-1".to_owned())
            ),
            super::Entry::Link("agent_invocation".to_owned(), "ai-1".to_owned())
        );
        for kind in [
            "agent",
            "agent_catalog",
            "agent_pool",
            "agent_assignment",
            "agent_version",
            "iam_assignment",
            "brand_draft",
            "brand_version",
            "billing_cost",
            "billing_statement",
        ] {
            assert_eq!(
                super::entry_for(
                    "acme",
                    Some(format!("/admin/acme/{kind}/rec-1"))
                ),
                super::Entry::Link(kind.to_owned(), "rec-1".to_owned()),
                "{kind}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/admin/acme/agent_session/s-1?tab=events".to_owned())
            ),
            super::Entry::Link("agent_session".to_owned(), "s-1".to_owned())
        );
        assert_eq!(super::entry_for("acme", Some("/".to_owned())), super::Entry::Nav);
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for("acme", Some("/nowhere".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/finance/acme/agent_session/s-1".to_owned())
            ),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/agents/records/agent_session/s-1".to_owned())
            ),
            super::Entry::Nav
        );
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        for raw in [
            "/admin/other/agent_session/s-1",
            "/admin/acme/agent_session/",
            "/admin/acme/agent_session",
            "/admin/acme/bogus/rec-1",
            "/admin/acme/AgentSession/s-1",
            "/admin/acme/session/s-1",
            "/admin//acme/agent_session/s-1",
            "/admin/acme/agent_session/has space",
            "/admin/acme/agent_session/s-1/extra",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("", Some("/admin/acme/agent_session/s-1".to_owned())),
            super::Entry::Unavailable
        );
        assert!(!super::kind_ok(""));
        assert!(!super::kind_ok("agent_session "));
        assert!(super::kind_ok("agent_session"));
        assert!(super::id_ok("s-1"));
        assert!(!super::id_ok(""));
        assert!(!super::id_ok("has space"));
        assert!(!super::id_ok("s/1"));
        assert_eq!(super::synthesized_route(""), None);
    }

    #[test]
    fn holding_agent_assignment_link_opens_typed_record_in_matching_holding() {
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/agents/records/agent_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Assignment("asg-1".to_owned(), "overview".to_owned())
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/agents/records/agent_assignment/asg-1/overview?tab=events"
                        .to_owned()
                )
            ),
            super::Entry::Assignment("asg-1".to_owned(), "overview".to_owned())
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/agents/records/agent_assignment/asg-1"
                        .to_owned()
                )
            ),
            super::Entry::Assignment("asg-1".to_owned(), "overview".to_owned())
        );
    }

    #[test]
    fn holding_agent_assignment_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/agents/records/agent_assignment/asg-1/overview",
            "/holdings/other/administration/agents/records/agent_assignment/asg-1/history",
            "/holdings/acme/administration/agents/records/agent_assignment/asg-1/",
            "/holdings/acme/administration/agents/records/agent_assignment/",
            "/holdings/acme/administration/agents/records/agent_assignment",
            "/holdings/acme/administration/agents/records/agent_assignment/has space/overview",
            "/holdings/acme/administration/agents/records/agent_assignment/asg-1/overview/extra",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "",
                Some(
                    "/holdings/acme/administration/agents/records/agent_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/agents/records/agent_session/s-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/brand/records/brand_draft/b-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Nav
        );
    }

    #[test]
    fn holding_agent_assignment_invalid_section_reaches_screen_guard_before_owner_read() {
        for section in ["history", "documents", "tasks", "Overview", " overview"] {
            assert_eq!(
                super::entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/administration/agents/records/agent_assignment/asg-1/{section}"
                    ))
                ),
                super::Entry::Assignment("asg-1".to_owned(), section.to_owned()),
                "{section}"
            );
            assert!(
                !erpx_admin_product_ui::screens::assignment_record_section_ok(section),
                "{section}"
            );
        }
        assert!(erpx_admin_product_ui::screens::assignment_record_section_ok("overview"));
        assert!(erpx_admin_product_ui::screens::assignment_record_section_ok(""));
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/other/administration/agents/records/agent_assignment/asg-1/history"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let section_at = mount
            .find("AssignmentRecordSection(port, slug")
            .expect("assignment section");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < section_at && section_at < view);
        assert!(source.contains("screens::AssignmentRecordSection"));
    }

    #[test]
    fn holding_agent_invocation_and_pool_links_open_typed_records_in_matching_holding() {
        for (kind, id) in [("agent_invocation", "ai-1"), ("agent_pool", "pool-1")] {
            for raw in [
                format!("/holdings/acme/administration/agents/records/{kind}/{id}/overview"),
                format!("/holdings/acme/administration/agents/records/{kind}/{id}/overview?tab=events"),
                format!("/holdings/acme/administration/agents/records/{kind}/{id}"),
            ] {
                assert_eq!(
                    super::entry_for("acme", Some(raw.clone())),
                    super::Entry::Link(kind.to_owned(), id.to_owned()),
                    "{raw}"
                );
            }
            assert_eq!(
                super::entry_for("acme", Some(format!("/admin/acme/{kind}/{id}"))),
                super::Entry::Link(kind.to_owned(), id.to_owned()),
                "{kind} main route"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/agents/records/agent_session/s-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/brand/records/brand_draft/b-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Nav
        );
    }

    #[test]
    fn holding_agent_invocation_and_pool_links_fail_closed_on_wrong_holding_or_section() {
        for kind in ["agent_invocation", "agent_pool"] {
            for raw in [
                format!("/holdings/other/administration/agents/records/{kind}/rec-1/overview"),
                format!("/holdings/acme/administration/agents/records/{kind}/rec-1/history"),
                format!("/holdings/acme/administration/agents/records/{kind}/rec-1/Overview"),
                format!("/holdings/acme/administration/agents/records/{kind}/rec-1/"),
                format!("/holdings/acme/administration/agents/records/{kind}/"),
                format!("/holdings/acme/administration/agents/records/{kind}"),
                format!("/holdings/acme/administration/agents/records/{kind}/has space/overview"),
                format!("/holdings/acme/administration/agents/records/{kind}/rec-1/overview/extra"),
            ] {
                assert_eq!(
                    super::entry_for("acme", Some(raw.clone())),
                    super::Entry::Unavailable,
                    "{raw}"
                );
            }
            assert_eq!(
                super::entry_for(
                    "",
                    Some(format!(
                        "/holdings/acme/administration/agents/records/{kind}/rec-1/overview"
                    ))
                ),
                super::Entry::Unavailable,
                "{kind} empty slug"
            );
        }
    }

    #[test]
    fn holding_iam_and_my_access_entries_open_lists_in_the_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/iam",
            "/holdings/acme/erpx-management/iam/my-access",
            "/holdings/acme/erpx-management/iam/my-access?tab=assignments",
            "/holdings/acme/erpx-management/iam/users",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_assignment/asg-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_iam_and_my_access_entries_fail_closed_on_wrong_holding() {
        for raw in [
            "/holdings/other/erpx-management/iam",
            "/holdings/other/erpx-management/iam/my-access",
            "/holdings/ACME/erpx-management/iam",
            "/holdings/ACME/erpx-management/iam/my-access",
            "/holdings/acme/erpx-management/iam/",
            "/holdings/other/erpx-management/iam/my-access?tab=assignments",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/erpx-management/iam",
            "/holdings/acme/erpx-management/iam/my-access",
        ] {
            assert_eq!(
                super::entry_for("", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/holdings/other/erpx-management".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/iam_assignment/asg-1".to_owned())),
            super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned())
        );
    }

    #[test]
    fn standalone_mount_parses_route_tick_entry_and_forwards_typed_detail() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let tick = mount.find("crate::select::use_route_tick()").expect("route tick");
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpAdminPort::new").expect("port");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let view = mount.find("AdminEntry").expect("view");
        assert!(tick < boot && boot < gate_at);
        assert!(gate_at < port && port < entry_at && entry_at < view);
        assert!(mount.contains("Entry::Unavailable"));
        assert!(mount.contains("Record link unavailable"));
        assert!(mount.contains("AdminEntry(port, slug, detail_kind, detail_id)"));
        assert!(!mount.contains("None::<String>"));
        assert!(source.contains("ERPX_ADMIN_ROUTE"));
    }

    #[test]
    fn port_key_stable_until_actor_scope_session_or_slug_changes() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(
                company,
                assignment,
                revision,
                version,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context")
        };
        let context = ctx("co-acme", "as-7", 4, 2);
        let headers = vec![
            ("cookie".to_owned(), "session-secret-a".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        let first = super::port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            Some(&context),
            Some("u-1"),
        );
        assert_eq!(
            first,
            super::port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&context),
                Some("u-1"),
            )
        );
        assert!(!first.contains("session-secret-a"));
        assert_ne!(
            first,
            super::port_key(
                "http://127.0.0.1:3101",
                "acme",
                &headers,
                Some(&context),
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            super::port_key(
                "http://127.0.0.1:3100",
                "north",
                &headers,
                Some(&context),
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            super::port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&context),
                Some("u-2"),
            )
        );
        assert_ne!(
            first,
            super::port_key("http://127.0.0.1:3100", "acme", &headers, Some(&context), None)
        );
        assert_ne!(
            first,
            super::port_key("http://127.0.0.1:3100", "acme", &headers, None, Some("u-1"))
        );
        let rotated = vec![
            ("cookie".to_owned(), "session-secret-b".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        let rotated_key = super::port_key(
            "http://127.0.0.1:3100",
            "acme",
            &rotated,
            Some(&context),
            Some("u-1"),
        );
        assert_ne!(first, rotated_key);
        assert!(!rotated_key.contains("session-secret-b"));
        let collide_a = ctx("co-acme-x", "as-7", 4, 2);
        let collide_b = ctx("co-acme", "x-as-7", 4, 2);
        assert_ne!(
            super::port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&collide_a),
                Some("u-1"),
            ),
            super::port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&collide_b),
                Some("u-1"),
            )
        );
        for changed in [
            ctx("co-other", "as-7", 4, 2),
            ctx("co-acme", "as-9", 4, 2),
            ctx("co-acme", "as-7", 5, 2),
            ctx("co-acme", "as-7", 4, 3),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, Some("ops".to_owned()))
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
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context"),
            context.clone().with_module("admin"),
            context.clone().with_destination("admin"),
            context.clone().with_proof("proof-1"),
        ] {
            assert_ne!(
                first,
                super::port_key(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    Some(&changed),
                    Some("u-1"),
                )
            );
        }
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("&stand.headers,"));
        assert_eq!(mount.matches("HttpAdminPort::new").count(), 2);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert_eq!(mount.matches("Arc::new(platform_http)").count(), 1);
        assert_eq!(mount.matches(".with_context(context)").count(), 1);
        assert_eq!(
            mount.matches("OperationsSection(platform_port, slug, None, None)").count(),
            1
        );
        let platform = super::port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            None,
            Some("u-1"),
        );
        assert_eq!(
            platform,
            super::port_key("http://127.0.0.1:3100", "acme", &headers, None, Some("u-1"))
        );
        assert_ne!(platform, first);
        assert_ne!(
            platform,
            super::port_key("http://127.0.0.1:3100", "acme", &headers, None, Some("u-2"))
        );
        assert_ne!(
            platform,
            super::port_key("http://127.0.0.1:3100", "acme", &headers, None, None)
        );
        assert_ne!(
            platform,
            super::port_key("http://127.0.0.1:3101", "acme", &headers, None, Some("u-1"))
        );
        assert_ne!(
            platform,
            super::port_key("http://127.0.0.1:3100", "north", &headers, None, Some("u-1"))
        );
        assert_ne!(
            platform,
            super::port_key("http://127.0.0.1:3100", "acme", &rotated, None, Some("u-1"))
        );
        assert!(mount.contains("current.0 != key || current.1.is_none()"));
        let memo_at = mount.find("use_signal").expect("memo");
        let signin_at = mount.find("Sign in required").expect("sign in view");
        assert!(memo_at < signin_at);
    }

    #[test]
    fn changed_assignment_version_carries_branch_and_department() {
        let live =
            erpx_client::Context::new("co-acme", "as-7", 4, 3, None, None).expect("context");
        let fallback = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let resolved = crate::select::resolve_context(Some(live), Some(fallback), false)
            .ok()
            .flatten();
        let Gate::Open(open) = super::gate(resolved) else {
            panic!("carried context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 3);
        assert_eq!(open.branch(), Some("main"));
        assert_eq!(open.department(), Some("ops"));
        let full = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            3,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        for contested in [
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
        ] {
            let refused =
                crate::select::resolve_context(Some(full.clone()), Some(contested), false)
                    .ok()
                    .flatten();
            assert_eq!(super::gate(refused), Gate::SignInRequired);
        }
    }

    #[test]
    fn holding_brand_workspace_opens_brand_screen_in_matching_holding() {
        assert_eq!(
            super::entry_for("acme", Some("/holdings/acme/administration/brand".to_owned())),
            super::Entry::Brand
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/brand?product=brand".to_owned())
            ),
            super::Entry::Brand
        );
        assert_eq!(
            super::entry_for("acme", Some("/?product=brand".to_owned())),
            super::Entry::Brand
        );
        assert_eq!(
            super::entry_for("acme", Some("/product-entry?product=brand".to_owned())),
            super::Entry::Brand
        );
        assert_eq!(
            super::entry_for("acme", Some("/?product=%62rand".to_owned())),
            super::Entry::Brand,
            "encoded brand value"
        );
        assert_eq!(
            super::entry_for("acme", Some("/?product=br%61nd".to_owned())),
            super::Entry::Brand,
            "encoded brand value suffix"
        );
        assert_eq!(
            super::entry_for("acme", Some("/product-entry?product=%62rand".to_owned())),
            super::Entry::Brand,
            "encoded brand value on product-entry"
        );
        let source =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/admin.rs"))
                .expect("admin source");
        assert!(source.contains("BrandWorkspaceScreen(port, slug)"));
        assert!(source.contains("entry == Entry::Brand"));
    }
    #[test]
    fn holding_brand_workspace_fails_closed_on_wrong_holding_or_unknown_section() {
        for path in [
            "/holdings/other/administration/brand",
            "/holdings/ACME/administration/brand",
            "/holdings//administration/brand",
            "/holdings/acme/administration/brand/",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(path.to_owned())),
                super::Entry::Unavailable,
                "{path}"
            );
        }
        assert_eq!(
            super::entry_for("", Some("/holdings/acme/administration/brand".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("", Some("/?product=brand".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for("acme", Some("/?product=Brand".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for("acme", Some("/?product=brand&product=brand".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for("acme", Some("/?product=bogus".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for("", Some("/product-entry?product=brand".to_owned())),
            super::Entry::Nav,
            "empty slug product-entry"
        );
        assert_eq!(
            super::entry_for("", Some("/?product=%62rand".to_owned())),
            super::Entry::Nav,
            "empty slug encoded value"
        );
        for raw in [
            "/?product=brand&product",
            "/?product&product=brand",
            "/?product=brand&product=bogus",
            "/?product=%62rand&product=brand",
            "/?prod%75ct=brand",
            "/?%70roduct=brand",
            "/?product=brand&prod%75ct=brand",
            "/?prod%75ct=brand&product=brand",
            "/?prod%75ct=bogus&product=brand",
            "/?product=brand&%70roduct",
            "/?prod%75ct=brand&prod%75ct=brand",
            "/?product=%62rand%2",
            "/?product=brand%C3",
            "/?product=brand%",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }
    #[test]
    fn commercial_section_opens_provider_packages_via_admin_entry() {
        for raw in [
            "/?product=commercial",
            "/product-entry?product=commercial",
            "/?product=commercial#overview",
            "/provider/commercial/packages?product=commercial",
            "/?product=%63ommercial",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::ProviderPackages,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("", Some("/?product=commercial".to_owned())),
            super::Entry::Unavailable
        );
        for raw in [
            "/?product=admin",
            "/?product=commercial&product=commercial",
            "/?product=commercials",
            "/?product=Commercial",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }
    #[test]
    fn commercial_native_entry_opens_real_packages_and_fails_closed() {
        for raw in [
            "/?product=commercial",
            "/product-entry?product=commercial",
            "/dom?product=commercial",
            "/dom/?product=commercial",
            "/blitz?product=commercial",
            "/blitz/?product=commercial",
            "/dom/product-entry?product=commercial",
            "/blitz/product-entry?product=commercial",
            "/?product=%63ommercial",
            "/?product=commercial#overview",
            "/?company=evil&product=commercial",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::ProviderPackages,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("erpx", Some("/?product=commercial".to_owned())),
            super::Entry::ProviderPackages
        );
        for raw in ["/?product=commercial", "/dom?product=commercial"] {
            assert_eq!(
                super::entry_for("", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/?product=admin",
            "/?product=commercials",
            "/?product=Commercial",
            "/?product=commercial&product=commercial",
            "/?product=commercial&prod%75ct=sales",
            "/?prod%75ct=commercial",
            "/?product&product=commercial",
            "/?product=%zz",
            "/?product=",
            "/domx?product=commercial",
            "/blitzx?product=commercial",
            "/nowhere?product=commercial",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
        let source = include_str!("admin.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(production.contains("fn commercial_entry(raw: &str) -> bool"));
        assert!(production.contains("let commercial_section = commercial_entry(&raw);"));
        assert!(!production.contains("let commercial_section = false;"));
        assert!(!production.contains("section_from_search"));
    }
    #[test]
    fn admin_dom_blitz_roots_open_all_six_sections_and_fail_closed_on_unknown() {
        let roots = [
            "/dom",
            "/dom/",
            "/blitz",
            "/blitz/",
            "/dom/product-entry",
            "/blitz/product-entry",
        ];
        for root in roots {
            assert_eq!(
                super::entry_for("acme", Some(format!("{root}?product=brand"))),
                super::Entry::Brand,
                "{root}"
            );
            assert_eq!(
                super::entry_for("acme", Some(format!("{root}?product=commercial"))),
                super::Entry::ProviderPackages,
                "{root}"
            );
            assert_eq!(
                super::entry_for("acme", Some(format!("{root}?product=organization"))),
                super::Entry::Organization,
                "{root}"
            );
            assert_eq!(
                super::entry_for(
                    "erpx",
                    Some(format!("{root}?product=platform_administration"))
                ),
                super::Entry::PlatformOperations,
                "{root}"
            );
            assert_eq!(
                super::entry_for("erpx", Some(format!("{root}?product=manage_erpx"))),
                super::Entry::ManageErpx,
                "{root}"
            );
            assert_eq!(
                super::entry_for("erpx", Some(format!("{root}?product=operations"))),
                super::Entry::Operations,
                "{root}"
            );
        }
        for raw in [
            "/dom?product=platform_administration",
            "/blitz/product-entry?product=manage_erpx",
            "/dom/?product=operations",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("", Some("/dom?product=organization".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("", Some("/blitz/?product=commercial".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("", Some("/dom?product=brand".to_owned())),
            super::Entry::Nav
        );
        for raw in [
            "/dom?product=bogus",
            "/blitz/product-entry?product=admin",
            "/domx?product=brand",
            "/blitzx?product=commercial",
            "/nowhere?product=organization",
            "/dom?product=Brand",
            "/blitz?product=OPERATIONS",
            "/dom?product=brand&product=brand",
            "/blitz?product=commercial&product=commercial",
            "/dom/product-entry/extra?product=brand",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }
    #[test]
    fn organization_bare_query_and_index_open_scoped_workspace_fail_closed() {
        for raw in [
            "/?product=organization",
            "/product-entry?product=organization",
            "/holdings/acme/administration/technology/organization",
            "/holdings/acme/administration/technology/organization/position",
            "/holdings/acme/administration/technology/organization/company",
            "/holdings/acme/administration/technology/organization/department",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Organization,
                "{raw}"
            );
        }
        for (slug, raw) in [
            ("", "/?product=organization"),
            ("", "/holdings/acme/administration/technology/organization"),
            (
                "acme",
                "/holdings/other/administration/technology/organization",
            ),
            (
                "acme",
                "/holdings/other/administration/technology/organization/position",
            ),
            (
                "acme",
                "/holdings/ACME/administration/technology/organization",
            ),
            (
                "acme",
                "/holdings/acme/administration/technology/organization/unassigned",
            ),
            (
                "acme",
                "/holdings/acme/administration/technology/organization/",
            ),
            (
                "acme",
                "/holdings/acme/administration/technology/organization/position/",
            ),
        ] {
            assert_eq!(
                super::entry_for(slug, Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{slug} {raw}"
            );
        }
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let screen_at = mount
            .find("OrganizationWorkspaceScreen(port, slug)")
            .expect("organization screen");
        assert!(gate_at < screen_at);
        assert!(source.contains("screens::OrganizationWorkspaceScreen"));
    }

    #[test]
    fn provider_packages_link_opens_via_admin_entry_in_matching_workspace() {
        assert_eq!(
            super::entry_for("acme", Some("/provider/commercial/packages".to_owned())),
            super::Entry::ProviderPackages
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/provider/commercial/packages?companyId=c-1&holdingId=h-1".to_owned())
            ),
            super::Entry::ProviderPackages
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/provider/commercial/packages#overview".to_owned())
            ),
            super::Entry::ProviderPackages
        );
        assert_eq!(
            super::entry_for("erpx", Some("/provider/commercial/packages".to_owned())),
            super::Entry::ProviderPackages
        );
    }

    #[test]
    fn provider_packages_link_fails_closed_on_malformed_or_unscoped_paths() {
        for raw in [
            "/provider/commercial/packages/",
            "/provider/commercial/packages/extra",
            "/provider/commercial/packages/rec-1/overview",
            "/provider/commercial/packagesXYZ",
            "/provider/commercial/packages ",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("", Some("/provider/commercial/packages".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("acme", Some("/provider/commercial".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for("acme", Some("/provider".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/other/administration/agents/records/agent_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn standalone_mount_dispatches_provider_packages_to_admin_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::CommercialPackagesScreen"));
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let provider_at = mount.find("Entry::ProviderPackages").expect("provider branch");
        let screen_at = mount
            .find("CommercialPackagesScreen(port, slug)")
            .expect("screen");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < provider_at && provider_at < screen_at && screen_at < view);
    }

    #[test]
    fn holding_directory_objects_link_opens_directory_objects_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/directory/objects",
            "/holdings/acme/administration/technology/directory/objects?object=ou-1",
            "/holdings/acme/administration/technology/directory/objects?connection=c-1&object=ou-1&q=keep&tag=one&tag=two",
            "/holdings/acme/administration/technology/directory/objects?returnTo=/erpx-management#keep",
            "/holdings/acme/administration/technology/directory/objects#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::DirectoryObjects,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_directory_objects_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/directory/objects",
            "/holdings/ACME/administration/technology/directory/objects",
            "/holdings/acme/administration/technology/directory/objects/",
            "/holdings/acme/administration/technology/directory/objects/ou-1",
            "/holdings/acme/administration/technology/directory/objects/ou-1/overview",
            "/holdings//administration/technology/directory/objects",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "",
                Some("/holdings/acme/administration/technology/directory/objects".to_owned())
            ),
            super::Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/administration/technology/directory",
            "/holdings/acme/administration/technology/directory/connections",
            "/holdings/acme/administration/technology/directory/mappings",
            "/holdings/acme/administration/technology/directory/work",
            "/holdings/acme/administration/technology/directory/Objects",
            "/holdings/acme/administration/technology",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn standalone_mount_dispatches_directory_objects_to_directory_objects_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::DirectoryObjectsScreen"));
        assert!(!mount.contains("TechnologyWorkspaceScreen"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let provider_at = mount.find("Entry::ProviderPackages").expect("provider branch");
        let directory_at = mount
            .find("Entry::DirectoryObjects")
            .expect("directory branch");
        let screen_at = mount
            .find("DirectoryObjectsScreen(port, slug)")
            .expect("screen");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(gate_at < entry_at && entry_at < provider_at);
        assert!(provider_at < directory_at && directory_at < screen_at && screen_at < view);
    }

    #[test]
    fn holding_organization_position_link_opens_typed_record_in_matching_holding() {
        assert!(super::kind_ok("position"));
        for (raw, section) in [
            (
                "/holdings/acme/administration/technology/organization/position/pos-1",
                "policies",
            ),
            (
                "/holdings/acme/administration/technology/organization/position/pos-1/policies",
                "policies",
            ),
            (
                "/holdings/acme/administration/technology/organization/position/pos-1/delivery",
                "operations",
            ),
            (
                "/holdings/acme/administration/technology/organization/position/pos-1/policies?tab=events",
                "policies",
            ),
            (
                "/holdings/acme/administration/technology/organization/position/pos-1?section=directory",
                "policies",
            ),
            (
                "/holdings/acme/administration/technology/organization/position/pos-1#top",
                "policies",
            ),
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Position("pos-1".to_owned(), section.to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/position/pos-1".to_owned())),
            super::Entry::Link("position".to_owned(), "pos-1".to_owned())
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/organization/position".to_owned())
            ),
            super::Entry::Organization
        );
        for kind in ["branch", "company", "department", "level", "person", "team", "unassigned"] {
            assert_eq!(
                super::entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/administration/technology/organization/{kind}/rec-1/policies"
                    ))
                ),
                super::Entry::Nav,
                "{kind}"
            );
        }
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let position_at = mount
            .find("PositionRecord(port, slug")
            .expect("position screen");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < position_at && position_at < view);
        assert!(source.contains("screens::PositionRecord"));
    }

    #[test]
    fn holding_organization_position_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/organization/position/pos-1",
            "/holdings/other/administration/technology/organization/position/pos-1/policies",
            "/holdings/ACME/administration/technology/organization/position/pos-1/policies",
            "/holdings/acme/administration/technology/organization/position/pos-1/directory",
            "/holdings/acme/administration/technology/organization/position/pos-1/operations",
            "/holdings/acme/administration/technology/organization/position/pos-1/overview",
            "/holdings/acme/administration/technology/organization/position/pos-1/Policies",
            "/holdings/acme/administration/technology/organization/position/pos-1/",
            "/holdings/acme/administration/technology/organization/position/",
            "/holdings/acme/administration/technology/organization/position/has space/policies",
            "/holdings/acme/administration/technology/organization/position/pos-1/policies/extra",
            "/holdings//administration/technology/organization/position/pos-1/policies",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/organization/position/pos-1",
            "/holdings/acme/administration/technology/organization/position",
        ] {
            assert_eq!(
                super::entry_for("", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/other/administration/technology/organization/position".to_owned()
                )
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn holding_organization_position_section_forwarding_and_directory_gate() {
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/organization/position/pos-1"
                        .to_owned()
                )
            ),
            super::Entry::Position("pos-1".to_owned(), "policies".to_owned())
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/organization/position/pos-1/delivery"
                        .to_owned()
                )
            ),
            super::Entry::Position("pos-1".to_owned(), "operations".to_owned())
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/organization/position/pos-1/directory"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let branch_at = mount
            .find("Entry::Position(id, section)")
            .expect("position branch");
        let guard_at = mount.find("section != \"policies\"").expect("section guard");
        let screen_at = mount
            .find("PositionRecord(port, slug")
            .expect("position screen");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(branch_at < guard_at && guard_at < screen_at && screen_at < view);
        assert!(mount.contains("Record link unavailable"));
    }

    #[test]
    fn holding_resources_accounts_link_opens_accounts_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/resources/accounts",
            "/holdings/acme/administration/technology/resources/accounts?subject=u-1",
            "/holdings/acme/administration/technology/resources/accounts?kind=employee",
            "/holdings/acme/administration/technology/resources/accounts#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Accounts,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_resources_accounts_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/resources/accounts",
            "/holdings/ACME/administration/technology/resources/accounts",
            "/holdings/acme/administration/technology/resources/accounts/",
            "/holdings/acme/administration/technology/resources/accounts/extra",
            "/holdings/acme/administration/technology/resources/accounts/records/iam_assignment/asg-1/overview",
            "/holdings//administration/technology/resources/accounts",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "",
                Some("/holdings/acme/administration/technology/resources/accounts".to_owned())
            ),
            super::Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/administration/technology/resources",
            "/holdings/acme/administration/technology/resources/groups",
            "/holdings/acme/administration/technology/resources/policies",
            "/holdings/acme/administration/technology/resources/tasks",
            "/holdings/acme/administration/technology/resources/packages",
            "/holdings/acme/administration/technology/resources/Accounts",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn standalone_mount_dispatches_accounts_to_iam_workspace_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::IamWorkspaceScreen"));
        assert!(!mount.contains("TechnologyWorkspaceScreen"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let directory_at = mount
            .find("Entry::DirectoryObjects")
            .expect("directory branch");
        let accounts_at = mount.find("Entry::Accounts").expect("accounts branch");
        let screen_at = mount
            .find("IamWorkspaceScreen(port, slug)")
            .expect("screen");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(gate_at < entry_at && entry_at < directory_at);
        assert!(directory_at < accounts_at && accounts_at < screen_at && screen_at < view);
    }

    #[test]
    fn holding_iam_group_record_link_opens_iam_workspace_in_matching_holding() {
        assert!(super::kind_ok("iam_group"));
        for raw in [
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1/overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1/overview?tab=events",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1#top",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::IamGroups,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/iam_group/g-1".to_owned())),
            super::Entry::Link("iam_group".to_owned(), "g-1".to_owned())
        );
        for raw in [
            "/holdings/acme/erpx-management/iam/groups",
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/g-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let groups_at = mount.find("Entry::IamGroups").expect("iam groups branch");
        let screen_at = mount
            .find("IamWorkspaceScreen(port, slug)")
            .expect("screen");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < groups_at && groups_at < screen_at && screen_at < view);
    }

    #[test]
    fn holding_iam_group_record_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/iam/groups/records/iam_group/g-1/overview",
            "/holdings/ACME/erpx-management/iam/groups/records/iam_group/g-1/overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1/history",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1/Overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1/",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group//overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/has space/overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1/overview/extra",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "",
                Some(
                    "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn standalone_section_routes_open_admin_screens_behind_existing_gates() {
        let route = crate::select::section_route(crate::select::Product::Admin, "brand");
        assert_eq!(route.as_deref(), Some("/?product=brand"));
        assert_eq!(super::entry_for("acme", route.clone()), super::Entry::Brand);
        assert_eq!(super::entry_for("", route), super::Entry::Nav);
        let route = crate::select::section_route(crate::select::Product::Admin, "commercial");
        assert_eq!(route.as_deref(), Some("/?product=commercial"));
        assert_eq!(
            super::entry_for("acme", route.clone()),
            super::Entry::ProviderPackages
        );
        assert_eq!(super::entry_for("", route), super::Entry::Unavailable);
        let route = crate::select::section_route(crate::select::Product::Admin, "manage_erpx");
        assert_eq!(super::entry_for("erpx", route.clone()), super::Entry::ManageErpx);
        assert_eq!(super::entry_for("acme", route), super::Entry::Unavailable);
        let route =
            crate::select::section_route(crate::select::Product::Admin, "platform_administration");
        assert_eq!(
            super::entry_for("erpx", route.clone()),
            super::Entry::PlatformOperations
        );
        assert_eq!(super::entry_for("acme", route), super::Entry::Unavailable);
        let route = crate::select::section_route(crate::select::Product::Admin, "organization");
        assert_eq!(
            super::entry_for("acme", route.clone()),
            super::Entry::Organization
        );
        assert_eq!(super::entry_for("", route), super::Entry::Unavailable);
        let route = crate::select::section_route(crate::select::Product::Admin, "operations");
        assert_eq!(super::entry_for("erpx", route.clone()), super::Entry::Operations);
        assert_eq!(super::entry_for("acme", route), super::Entry::Unavailable);
        assert_eq!(
            crate::select::section_route(crate::select::Product::Admin, "admin"),
            None
        );
        let source = include_str!("admin.rs");
        assert!(source.contains("standalone_section_route(crate::select::Product::Admin)"));
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(!production.contains("let commercial_section = false"));
    }

    #[test]
    fn holding_workflow_graph_link_opens_editor_in_matching_holding() {
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/admin/workflows/finance/invoice-approval/graph".to_owned())
            ),
            super::Entry::Workflow("finance".to_owned(), "invoice-approval".to_owned())
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/admin/workflows/finance/invoice-approval/graph?tab=events"
                        .to_owned()
                )
            ),
            super::Entry::Workflow("finance".to_owned(), "invoice-approval".to_owned())
        );
    }

    #[test]
    fn holding_workflow_graph_link_fails_closed_on_wrong_holding_or_shape() {
        for raw in [
            "/holdings/other/admin/workflows/finance/invoice-approval/graph",
            "/holdings/ACME/admin/workflows/finance/invoice-approval/graph",
            "/holdings/acme/admin/workflows/finance/invoice-approval",
            "/holdings/acme/admin/workflows/finance/invoice-approval/",
            "/holdings/acme/admin/workflows/finance/invoice-approval/Graph",
            "/holdings/acme/admin/workflows/finance/invoice-approval/graph/",
            "/holdings/acme/admin/workflows/finance/invoice-approval/graph/extra",
            "/holdings/acme/admin/workflows//invoice-approval/graph",
            "/holdings/acme/admin/workflows/finance//graph",
            "/holdings/acme/admin/workflows/finance/has space/graph",
            "/holdings/acme/admin/workflows/finance/%2e%2e/graph",
            "/holdings/acme/admin/workflows/finance/../graph",
            "/holdings/acme/admin/workflows/./invoice-approval/graph",
            "/holdings//admin/workflows/finance/invoice-approval/graph",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "",
                Some("/holdings/acme/admin/workflows/finance/invoice-approval/graph".to_owned())
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn standalone_mount_dispatches_workflow_to_editor_after_live_gate() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let workflow_at = mount.find("Entry::Workflow").expect("workflow branch");
        let editor_at = mount.find("workflow::editor(").expect("editor");
        let view = mount
            .find("AdminEntry(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(
            gate_at < entry_at && entry_at < workflow_at && workflow_at < editor_at
                && editor_at < view
        );
        assert!(mount.contains(
            "stand.headers.clone(), product.clone(), workflow.clone(), stamped"
        ));
        let branch = &mount[workflow_at..editor_at];
        assert!(branch.contains("workflow_key(&slug, product, workflow)"));
    }

    #[test]
    fn workflow_key_binds_slug_product_and_workflow() {
        let key = super::workflow_key("acme", "finance", "invoice-approval");
        assert_eq!(
            key,
            super::workflow_key("acme", "finance", "invoice-approval")
        );
        assert_ne!(
            key,
            super::workflow_key("north", "finance", "invoice-approval")
        );
        assert_ne!(
            key,
            super::workflow_key("acme", "payroll", "invoice-approval")
        );
        assert_ne!(
            key,
            super::workflow_key("acme", "finance", "payroll-approval")
        );
        assert_ne!(
            super::workflow_key("ab", "c", "d"),
            super::workflow_key("a", "bc", "d")
        );
        assert_ne!(
            super::workflow_key("a", "bc", "d"),
            super::workflow_key("ab", "c", "d")
        );
    }
}
