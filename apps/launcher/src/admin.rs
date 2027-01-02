use std::sync::Arc;

use dioxus::prelude::*;
use erpx_admin_product_ui::{
    screens::AdminSection, screens::AdminWorkRoleChoices, screens::AdminWorkRoleOption,
    screens::AdminWorkRoleScreen, screens::AdminWorkRoleStep, screens::AdminWorkRoleTarget,
    screens::admin_work_role_step,
    screens::AccessPoliciesScreen,
    screens::ApprovalsScreen, screens::ApprovalsTemplatesScreen,
    screens::AssignmentRecordSection, screens::BillingWorkspaceScreen,
    screens::BranchRecordSection,
    screens::BrandWorkspaceScreen,
    screens::CommercialPackagesScreen, screens::CompanyRecordSection,
    screens::DirectoryObjectsScreen, screens::DirectoryWorkScreen, screens::FeedbackSettingsScreen,
    screens::ReadinessWorkspaceScreen,
    screens::GovernanceWorkspaceScreen,
    screens::IamWorkspaceScreen, screens::InvocationRecordSection, screens::LevelRecordSection,
    screens::OperationsSection, screens::OrganizationWorkspaceScreen, screens::PersonRecord,
    screens::agent_invocation_record_section_ok,
    screens::iam_group_id_parts,
    screens::PositionRecord, screens::TeamRecord,
    screens::admin_work_role_target, AdminError, AdminPort, AdminRoot, HttpAdminPort, RecordKind,
    scope_key,
};
use erpx_pos_product_ui::{HttpPosPort, PosPort, ProviderPayments};

use crate::role_choice::{
    HttpRolePort, RoleEntry, RoleError, RoleList, RoleOption, RolePort, RoleWrap, go, role_query,
    roles_revoked, visible_options,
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

fn iam_group_id_ok(id: &str) -> bool {
    id.trim() == id && iam_group_id_parts(id).is_some()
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

fn iam_group_id_decoded(text: &str) -> Option<String> {
    let decoded = pct_strict(text)?;
    iam_group_id_ok(&decoded).then_some(decoded)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn pct_enc(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b':' | b'=' | b',' => {
                out.push(byte as char)
            }
            byte => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

fn billing_line_id_ok(id: &str) -> bool {
    let Some((invoice, index)) = id.split_once(':') else {
        return false;
    };
    id_ok(invoice)
        && !index.is_empty()
        && index.bytes().all(|byte| byte.is_ascii_digit())
        && index
            .parse::<usize>()
            .is_ok_and(|value| value <= 4096)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn clean_iam_group_id(text: &str) -> Option<String> {
    let text = text.trim();
    iam_group_id_ok(text).then(|| text.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(String, String),
    Assignment(String, String),
    Invocation(String, String),
    Position(String, String),
    Company(String, String),
    Department(String, String),
    Branch(String, String),
    Level(String, String),
    Person(String, String),
    Team(String, String),
    Pool(String, String),
    Session(String, String),
    ProviderPackages,
    PlatformOperations,
    ManageErpx,
    Organization,
    Operations,
    BackupRecovery,
    DirectoryObjects,
    DirectoryWork(Option<String>),
    Accounts,
    Policies,
    Matrix,
    Roles,
    Stripe,
    Governance,
    Approvals,
    ApprovalsTemplates,
    Billing,
    Brand,
    Readiness,
    Feedback,
    Workflow(String, String),
    RoleChoice(RoleEntry),
    Launch(RoleEntry),
    Unavailable,
}

fn pool_record_section_ok(section: &str) -> bool {
    section == "overview"
}

fn session_record_section_ok(section: &str) -> bool {
    section == "overview"
}

fn kind_ok(kind: &str) -> bool {
    RecordKind::parse(kind).is_some() || matches!(kind, "agent" | "agent_catalog")
}

fn scope_id_ok(id: &str) -> bool {
    id.trim() == id && id_ok(id) && !matches!(id, "." | "..")
}

fn scoped_cursor<'a>(rest: &[&'a str]) -> Option<(Option<&'a str>, Option<&'a str>, usize)> {
    if rest.first() == Some(&"branches") {
        let id = rest.get(1).copied()?;
        if !scope_id_ok(id) {
            return None;
        }
        if rest.get(2) == Some(&"departments") {
            let dept = rest.get(3).copied()?;
            if !scope_id_ok(dept) {
                return None;
            }
            return Some((Some(id), Some(dept), 4));
        }
        return Some((Some(id), None, 2));
    }
    if rest.first() == Some(&"departments") {
        let id = rest.get(1).copied()?;
        if !scope_id_ok(id) {
            return None;
        }
        return Some((None, Some(id), 2));
    }
    Some((None, None, 0))
}

fn admin_target_ok(slug: &str, next: &str) -> bool {
    let path = next.split(['?', '#']).next().unwrap_or(next);
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || parts[2] != slug {
        return false;
    }
    let Some((branch, dept, cursor)) = scoped_cursor(&parts[3..]) else {
        return false;
    };
    let scoped = branch.is_some() || dept.is_some();
    let dest = parts.get(3 + cursor).copied();
    dest == Some("administration")
        || (!scoped && slug == "erpx" && dest == Some("erpx-management"))
}

fn admin_role_entry(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    if slug.is_empty() || !admin_target_ok(slug, &role.next) {
        return Entry::Unavailable;
    }
    Entry::RoleChoice(role)
}

fn admin_launch_entry(slug: &str, query: Option<&str>) -> Entry {
    match admin_role_entry(slug, query) {
        Entry::RoleChoice(role) => Entry::Launch(role),
        entry => entry,
    }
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

fn backup_recovery_entry(raw: &str) -> bool {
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
    count == 1 && value.as_deref() == Some("backup_recovery")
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
    if path == "/admin/choose-work-role" {
        let head = raw.split('#').next().unwrap_or_default();
        let query = head.split_once('?').map(|(_, query)| query);
        return admin_role_entry(slug, query);
    }
    if path == "/admin/launch" {
        let head = raw.split('#').next().unwrap_or_default();
        let query = head.split_once('?').map(|(_, query)| query);
        return admin_launch_entry(slug, query);
    }
    if path.starts_with("/holdings/") {
        return entry_for_holding(path, slug, &raw);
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
    if backup_recovery_entry(&raw) {
        return if slug == "erpx" {
            Entry::BackupRecovery
        } else {
            Entry::Unavailable
        };
    }
    if path == "/product-entry"
        && query_param(&raw, "product").as_deref() != Some("brand")
    {
        return Entry::Nav;
    }
    if path == "/login"
        || path.starts_with("/login/")
        || path.starts_with("/product-entry/")
        || path.starts_with("/dom/product-entry/")
        || path.starts_with("/blitz/product-entry/")
    {
        return Entry::Unavailable;
    }
    if admin_section_root(path)
        && !slug.is_empty()
        && brand_entry(&raw)
    {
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
    if id.trim() != id || !kind_ok(parts[3]) {
        return Entry::Unavailable;
    }
    if parts[3] == "iam_group" {
        return match iam_group_id_decoded(id) {
            Some(id) => Entry::Link(parts[3].to_owned(), id),
            None => Entry::Unavailable,
        };
    }
    if !id_ok(id) {
        return Entry::Unavailable;
    }
    Entry::Link(parts[3].to_owned(), id.to_owned())
}

fn iam_matrix_roles(parts: &[&str], slug: &str) -> Option<Entry> {
    let family = parts.windows(2).any(|pair| {
        matches!(
            (pair[0], pair[1]),
            ("settings" | "iam", "matrix" | "roles")
        )
    });
    if !family {
        return None;
    }
    let denied = Entry::Unavailable;
    let Some(url_slug) = parts.get(2) else {
        return Some(denied);
    };
    let slug_ok = !slug.is_empty() && *url_slug == slug;
    let mut cursor = 3;
    let mut scope_ok = true;
    let mut branched = false;
    if parts.get(cursor) == Some(&"branches") {
        branched = true;
        if !parts.get(cursor + 1).is_some_and(|id| id_ok(id)) {
            scope_ok = false;
        }
        cursor += 2;
    }
    if branched && parts.get(cursor) == Some(&"departments") {
        if !parts.get(cursor + 1).is_some_and(|id| id_ok(id)) {
            scope_ok = false;
        }
        cursor += 2;
    }
    let tail: &[&str] = parts.get(cursor..).unwrap_or(&[]);
    let section = match tail {
        ["administration", "technology", "settings", section] => Some(*section),
        ["erpx-management", "iam", section] => Some(*section),
        _ => None,
    };
    if let Some(section) = section {
        if !(slug_ok && scope_ok) {
            return Some(denied);
        }
        return Some(if section == "matrix" {
            Entry::Matrix
        } else {
            Entry::Roles
        });
    }
    let record = match tail {
        [
            "administration",
            "technology",
            "settings",
            "matrix",
            "records",
            "iam_assignment",
            id,
            "overview",
        ]
        | [
            "administration",
            "technology",
            "settings",
            "matrix",
            "records",
            "iam_assignment",
            id,
        ]
        | ["erpx-management", "iam", "matrix", "records", "iam_assignment", id, "overview"]
        | ["erpx-management", "iam", "matrix", "records", "iam_assignment", id] => {
            Some(("iam_assignment", *id))
        }
        | ["erpx-management", "iam", "matrix", "records", "iam_group", id, "overview"] => {
            Some(("iam_group", *id))
        }
        | ["erpx-management", "iam", "roles", "records", "iam_assignment", id, "overview"] => {
            Some(("iam_assignment", *id))
        }
        _ => None,
    };
    match record {
        Some(("iam_group", id)) => match iam_group_id_decoded(id) {
            Some(id) if slug_ok && scope_ok => Some(Entry::Link("iam_group".to_owned(), id)),
            _ => Some(denied),
        },
        Some((kind, id)) => {
            if slug_ok && scope_ok && id.trim() == id && id_ok(id) {
                Some(Entry::Link(kind.to_owned(), id.to_owned()))
            } else {
                Some(denied)
            }
        }
        _ => Some(denied),
    }
}

fn connection_id_of(raw: &str) -> Option<String> {
    let value = query_param(raw, "connection")?;
    let value = value.trim();
    id_ok(value).then(|| value.to_owned())
}

fn entry_for_holding(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.get(1) == Some(&"holdings")
        && scoped_cursor(parts.get(3..).unwrap_or(&[])).is_some_and(|(_, _, cursor)| {
            let at = 3 + cursor;
            parts.get(at) == Some(&"erpx-management")
                && !(cursor == 0 && slug == "erpx" && parts.get(2) == Some(&"erpx"))
                && (parts.len() == at + 1
                    || (parts.len() == at + 2 && parts[at + 1].is_empty()))
        })
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 4
        && parts[1] == "holdings"
        && parts[2] == "erpx"
        && parts[3] == "erpx-management"
        && slug == "erpx"
        && (parts.len() == 4 || (parts.len() == 5 && parts[4].is_empty()))
    {
        return Entry::ManageErpx;
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[2] == "erpx"
        && parts[3] == "erpx-management"
        && parts[4] == "operations"
        && slug == "erpx"
        && (parts.len() == 5 || (parts.len() == 6 && parts[5].is_empty()))
    {
        return Entry::ManageErpx;
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[2] == "erpx"
        && parts[3] == "erpx-management"
        && parts[4] == "backup-recovery"
        && slug == "erpx"
        && (parts.len() == 5 || (parts.len() == 6 && parts[5].is_empty()))
    {
        return Entry::BackupRecovery;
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
    if let Some(entry) = iam_matrix_roles(&parts, slug) {
        return entry;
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
        if parts.len() == 6 && parts[5] == "groups" {
            return Entry::Unavailable;
        }
        if parts.len() == 7 && parts[5] == "groups" && parts[6].is_empty() {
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
            let Some(id) = iam_group_id_decoded(parts[8]) else {
                return Entry::Unavailable;
            };
            if parts.len() == 10 && parts[9] != "overview" {
                return Entry::Unavailable;
            }
            return Entry::Link("iam_group".to_owned(), id);
        }
        if parts.len() >= 9
            && parts[5] == "groups"
            && parts[6] == "records"
            && parts[7] == "iam_assignment"
        {
            let id = parts[8];
            if parts.len() != 10 || parts[9] != "overview" || id.trim() != id || !id_ok(id) {
                return Entry::Unavailable;
            }
            return Entry::Link("iam_assignment".to_owned(), id.to_owned());
        }
        if parts.len() >= 9
            && parts[5] == "reviews"
            && parts[6] == "records"
            && parts[7] == "iam_group"
        {
            if parts.len() != 10 || parts[9] != "overview" {
                return Entry::Unavailable;
            }
            return match iam_group_id_decoded(parts[8]) {
                Some(id) => Entry::Link("iam_group".to_owned(), id),
                None => Entry::Unavailable,
            };
        }
        if parts.len() >= 9
            && parts[5] == "reviews"
            && parts[6] == "records"
            && parts[7] == "iam_assignment"
        {
            let id = parts[8];
            if parts.len() != 10 || parts[9] != "overview" || id.trim() != id || !id_ok(id) {
                return Entry::Unavailable;
            }
            return Entry::Link("iam_assignment".to_owned(), id.to_owned());
        }
        if parts.len() >= 9
            && parts[5] == "overview"
            && parts[6] == "records"
            && parts[7] == "iam_assignment"
        {
            let id = parts[8];
            if parts.len() != 10 || parts[9] != "overview" || id.trim() != id || !id_ok(id) {
                return Entry::Unavailable;
            }
            return Entry::Link("iam_assignment".to_owned(), id.to_owned());
        }
        if parts.len() >= 9
            && parts[5] == "overview"
            && parts[6] == "records"
            && parts[7] == "iam_group"
        {
            if parts.len() != 10 || parts[9] != "overview" {
                return Entry::Unavailable;
            }
            return match iam_group_id_decoded(parts[8]) {
                Some(id) => Entry::Link("iam_group".to_owned(), id),
                None => Entry::Unavailable,
            };
        }
        if parts.len() >= 9
            && parts[5] == "users"
            && parts[6] == "records"
            && parts[7] == "iam_assignment"
        {
            let id = parts[8];
            if parts.len() != 10 || parts[9] != "overview" || id.trim() != id || !id_ok(id) {
                return Entry::Unavailable;
            }
            return Entry::Link("iam_assignment".to_owned(), id.to_owned());
        }
        if parts.len() >= 7
            && parts[5] == "connections"
            && !(parts.len() > 7 && parts[6] == "records")
        {
            return Entry::Unavailable;
        }
        if parts.len() >= 9
            && parts[5] == "connections"
            && parts[6] == "records"
            && parts[7] == "iam_assignment"
        {
            let id = parts[8];
            if parts.len() != 10 || parts[9] != "overview" || id.trim() != id || !id_ok(id) {
                return Entry::Unavailable;
            }
            return Entry::Link("iam_assignment".to_owned(), id.to_owned());
        }
        if parts.len() >= 8
            && parts[5] == "my-access"
            && parts[6] == "records"
            && parts[7] == "iam_group"
        {
            let valid = parts.len() == 10
                && parts[9] == "overview"
                && pct_strict(parts[8]).is_some_and(|id| {
                    id.trim() == id && (id_ok(&id) || iam_group_id_ok(&id))
                });
            if !valid {
                return Entry::Unavailable;
            }
        }
        return Entry::Nav;
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && parts[parts.len() - 3] == "erpx-management"
        && parts[parts.len() - 2] == "iam"
        && parts[parts.len() - 1] == "connections"
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && !(parts[3] == "administration"
            && parts[4] == "technology"
            && parts[5] == "directory")
        && parts.windows(4).any(|w| {
            w[0] == "administration"
                && w[1] == "technology"
                && w[2] == "directory"
                && matches!(w[3], "connections" | "mappings" | "objects" | "work")
        })
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "directory"
        && matches!(parts[6], "connections" | "mappings" | "objects" | "work")
    {
        if slug.is_empty() || parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts.len() == 7 {
            return if parts[6] == "objects" {
                Entry::DirectoryObjects
            } else if parts[6] == "work" {
                Entry::DirectoryWork(connection_id_of(raw))
            } else {
                Entry::Nav
            };
        }
        if parts[6] != "connections"
            || !(parts.len() >= 10
                && parts[7] == "records"
                && matches!(parts[8], "iam_assignment" | "iam_group"))
        {
            return Entry::Unavailable;
        }
    }
    if parts.len() >= 10
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "directory"
        && parts[6] == "connections"
        && parts[7] == "records"
        && parts[8] == "iam_assignment"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 11 || parts[10] != "overview" {
            return Entry::Unavailable;
        }
        let id = parts[9];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[8].to_owned(), id.to_owned());
    }
    if parts.len() >= 10
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "directory"
        && parts[6] == "connections"
        && parts[7] == "records"
        && parts[8] == "iam_group"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 11 || parts[10] != "overview" {
            return Entry::Unavailable;
        }
        return match iam_group_id_decoded(parts[9]) {
            Some(id) => Entry::Link("iam_group".to_owned(), id),
            None => Entry::Unavailable,
        };
    }
    let scoped = parts.get(3..).and_then(|rest| scoped_cursor(rest));
    if scoped.is_none()
        && parts
            .windows(3)
            .any(|w| w[0] == "administration" && w[1] == "technology" && w[2] == "organization")
    {
        return Entry::Unavailable;
    }
    if let Some((_, _, cursor)) = scoped {
        let base = 3 + cursor;
        if parts.len() == base + 3
            && parts[1] == "holdings"
            && parts.get(base) == Some(&"administration")
            && parts.get(base + 1) == Some(&"technology")
            && parts.get(base + 2) == Some(&"organization")
        {
            return if slug.is_empty() || parts[2] != slug {
                Entry::Unavailable
            } else {
                Entry::Organization
            };
        }
        if parts.len() == base + 4
            && parts[1] == "holdings"
            && parts.get(base) == Some(&"administration")
            && parts.get(base + 1) == Some(&"technology")
            && parts.get(base + 2) == Some(&"organization")
            && parts[base + 3].is_empty()
        {
            return Entry::Unavailable;
        }
        if parts.len() >= base + 4
            && parts[1] == "holdings"
            && parts.get(base) == Some(&"administration")
            && parts.get(base + 1) == Some(&"technology")
            && parts.get(base + 2) == Some(&"organization")
            && matches!(
                parts[base + 3],
                "position"
                    | "company"
                    | "department"
                    | "branch"
                    | "level"
                    | "person"
                    | "team"
                    | "unassigned"
            )
        {
            if slug.is_empty() || parts[2] != slug {
                return Entry::Unavailable;
            }
            if parts.len() == base + 4 {
                return if matches!(
                    parts[base + 3],
                    "position" | "company" | "department" | "branch" | "level" | "person" | "team"
                ) {
                    Entry::Organization
                } else {
                    Entry::Unavailable
                };
            }
            if parts.len() > base + 6 {
                return Entry::Unavailable;
            }
            let kind = parts[base + 3];
            let id = parts[base + 4];
            if id.trim() != id || !id_ok(id) {
                return Entry::Unavailable;
            }
            if kind == "unassigned" {
                return Entry::Unavailable;
            }
            let section = if parts.len() == base + 6 {
                match (kind, parts[base + 5]) {
                    (_, "policies") => "policies",
                    ("company" | "branch" | "level", "directory") => "directory",
                    ("company" | "branch" | "level", "delivery") => "delivery",
                    ("position" | "department" | "person" | "team", "delivery") => "operations",
                    _ => return Entry::Unavailable,
                }
            } else {
                "policies"
            };
            return match kind {
                "position" => Entry::Position(id.to_owned(), section.to_owned()),
                "company" => Entry::Company(id.to_owned(), section.to_owned()),
                "department" => Entry::Department(id.to_owned(), section.to_owned()),
                "branch" => Entry::Branch(id.to_owned(), section.to_owned()),
                "level" => Entry::Level(id.to_owned(), section.to_owned()),
                "person" => Entry::Person(id.to_owned(), section.to_owned()),
                _ => Entry::Team(id.to_owned(), section.to_owned()),
            };
        }
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "resources"
        && parts[6] == "groups"
        && parts[7] == "records"
        && parts[8] == "iam_group"
    {
        if slug.is_empty() || parts[2] != slug || !(parts.len() == 10 || parts.len() == 11) {
            return Entry::Unavailable;
        }
        let Some(id) = iam_group_id_decoded(parts[9]) else {
            return Entry::Unavailable;
        };
        if parts.len() == 11 && parts[10] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link("iam_group".to_owned(), id);
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "resources"
        && parts[6] == "groups"
        && parts[7] == "records"
        && parts[8] == "iam_assignment"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 11 || parts[10] != "overview" {
            return Entry::Unavailable;
        }
        let id = parts[9];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[8].to_owned(), id.to_owned());
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "resources"
        && parts[6] == "policies"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 7 {
            return Entry::Unavailable;
        }
        return Entry::Policies;
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && parts.windows(4).any(|w| {
            w[0] == "administration"
                && w[1] == "technology"
                && w[2] == "resources"
                && matches!(w[3], "accounts" | "groups" | "packages" | "policies" | "tasks")
        })
    {
        let unscoped = parts[3] == "administration"
            && parts[4] == "technology"
            && parts[5] == "resources";
        if unscoped
            && !slug.is_empty()
            && parts[2] == slug
            && parts.len() == 7
            && parts[6] == "accounts"
        {
            return Entry::Accounts;
        }
        return Entry::Unavailable;
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts.windows(6).any(|w| {
            w[0] == "administration"
                && w[1] == "technology"
                && w[2] == "settings"
                && w[3] == "reviews"
                && w[4] == "records"
                && w[5] == "iam_assignment"
        })
        && !(parts[3] == "administration"
            && parts[4] == "technology"
            && parts[5] == "settings"
            && parts[6] == "reviews"
            && parts[7] == "records"
            && parts[8] == "iam_assignment")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "settings"
        && parts[6] == "reviews"
        && parts[7] == "records"
        && parts[8] == "iam_assignment"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 11 || parts[10] != "overview" {
            return Entry::Unavailable;
        }
        let id = parts[9];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[8].to_owned(), id.to_owned());
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts.windows(6).any(|w| {
            w[0] == "administration"
                && w[1] == "technology"
                && w[2] == "settings"
                && w[3] == "reviews"
                && w[4] == "records"
                && w[5] == "iam_group"
        })
        && !(parts[3] == "administration"
            && parts[4] == "technology"
            && parts[5] == "settings"
            && parts[6] == "reviews"
            && parts[7] == "records"
            && parts[8] == "iam_group")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "settings"
        && parts[6] == "reviews"
        && parts[7] == "records"
        && parts[8] == "iam_group"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 11 || parts[10] != "overview" {
            return Entry::Unavailable;
        }
        return match iam_group_id_decoded(parts[9]) {
            Some(id) => Entry::Link("iam_group".to_owned(), id),
            None => Entry::Unavailable,
        };
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts.windows(6).any(|w| {
            w[0] == "administration"
                && w[1] == "technology"
                && w[2] == "settings"
                && w[3] == "groups"
                && w[4] == "records"
                && w[5] == "iam_assignment"
        })
        && !(parts[3] == "administration"
            && parts[4] == "technology"
            && parts[5] == "settings"
            && parts[6] == "groups"
            && parts[7] == "records"
            && parts[8] == "iam_assignment")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "settings"
        && parts[6] == "groups"
        && parts[7] == "records"
        && parts[8] == "iam_assignment"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 11 || parts[10] != "overview" {
            return Entry::Unavailable;
        }
        let id = parts[9];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[8].to_owned(), id.to_owned());
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts.windows(6).any(|w| {
            w[0] == "administration"
                && w[1] == "technology"
                && w[2] == "settings"
                && w[3] == "groups"
                && w[4] == "records"
                && w[5] == "iam_group"
        })
        && !(parts[3] == "administration"
            && parts[4] == "technology"
            && parts[5] == "settings"
            && parts[6] == "groups"
            && parts[7] == "records"
            && parts[8] == "iam_group")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "technology"
        && parts[5] == "settings"
        && parts[6] == "groups"
        && parts[7] == "records"
        && parts[8] == "iam_group"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 11 || parts[10] != "overview" {
            return Entry::Unavailable;
        }
        return match iam_group_id_decoded(parts[9]) {
            Some(id) => Entry::Link("iam_group".to_owned(), id),
            None => Entry::Unavailable,
        };
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && ((parts[3] == "administration" && parts[4] == "stripe")
            || (parts[3] == "settings" && parts[4] == "stripe"))
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 5 {
            return Entry::Unavailable;
        }
        return Entry::Stripe;
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && parts[parts.len() - 1] == "stripe"
        && (parts[parts.len() - 2] == "administration"
            || parts[parts.len() - 2] == "settings")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 7
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "brand"
        && parts[5] == "records"
        && matches!(parts[6], "brand_draft" | "brand_version")
    {
        if slug.is_empty() || parts[2] != slug || (parts.len() != 8 && parts.len() != 9) {
            return Entry::Unavailable;
        }
        let id = parts[7];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts.len() == 9 && parts[8] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[6].to_owned(), id.to_owned());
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
        && parts[3] == "erpx-management"
        && parts[4] == "billing"
        && parts[5] == "payment"
        && !(parts.len() > 6 && parts[6] == "records")
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 6 {
            return Entry::Unavailable;
        }
        return Entry::Billing;
    }
    if parts.len() >= 8
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "billing"
        && matches!(parts[5], "history" | "payment" | "target")
        && parts[6] == "records"
        && parts[7] == "billing_cost"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 10 {
            return Entry::Unavailable;
        }
        let id = parts[8];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts[9] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[7].to_owned(), id.to_owned());
    }
    if parts.len() >= 8
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "billing"
        && matches!(parts[5], "invoices" | "plans" | "target")
        && parts[6] == "records"
        && parts[7] == "billing_statement"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 10 {
            return Entry::Unavailable;
        }
        let id = parts[8];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts[9] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[7].to_owned(), id.to_owned());
    }
    if parts.len() >= 8
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "billing"
        && parts[5] == "invoices"
        && parts[6] == "records"
        && parts[7] == "billing_line"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 10 {
            return Entry::Unavailable;
        }
        let id = parts[8];
        if id.trim() != id || !billing_line_id_ok(id) {
            return Entry::Unavailable;
        }
        if parts[9] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[7].to_owned(), id.to_owned());
    }
    if parts.len() >= 8
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "billing"
        && parts[5] == "invoices"
        && parts[6] == "records"
        && parts[7] == "billing_source"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 10 {
            return Entry::Unavailable;
        }
        let id = parts[8];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts[9] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[7].to_owned(), id.to_owned());
    }
    if parts.len() >= 8
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "billing"
        && parts[5] == "payment"
        && parts[6] == "records"
        && parts[7] == "billing_source"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 10 {
            return Entry::Unavailable;
        }
        let id = parts[8];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts[9] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[7].to_owned(), id.to_owned());
    }
    if parts.len() >= 8
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "billing"
        && parts[5] == "overview"
        && parts[6] == "records"
        && parts[7] == "billing_source"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 10 {
            return Entry::Unavailable;
        }
        let id = parts[8];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts[9] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[7].to_owned(), id.to_owned());
    }
    if parts.len() >= 8
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "billing"
        && parts[5] == "target"
        && parts[6] == "records"
        && parts[7] == "billing_source"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 10 {
            return Entry::Unavailable;
        }
        let id = parts[8];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts[9] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[7].to_owned(), id.to_owned());
    }
    if parts.len() >= 6
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "records"
        && parts[5] == "platform_provision"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 8 {
            return Entry::Unavailable;
        }
        let id = parts[6];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts[7] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[5].to_owned(), id.to_owned());
    }
    if parts.len() >= 9
        && parts[1] == "holdings"
        && parts.windows(5).any(|w| {
            w[0] == "erpx-management"
                && w[1] == "iam"
                && w[2] == "groups"
                && w[3] == "records"
                && w[4] == "iam_group"
        })
        && !(parts[3] == "erpx-management"
            && parts[4] == "iam"
            && parts[5] == "groups"
            && parts[6] == "records"
            && parts[7] == "iam_group")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 8
        && parts[1] == "holdings"
        && parts.windows(4).any(|w| {
            w[0] == "erpx-management"
                && w[1] == "usage"
                && w[2] == "records"
                && w[3] == "usage_item"
        })
        && !(parts[3] == "erpx-management"
            && parts[4] == "usage"
            && parts[5] == "records"
            && parts[6] == "usage_item")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 8
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "usage"
        && parts[5] == "records"
        && parts[6] == "usage_item"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 9 {
            return Entry::Unavailable;
        }
        let id = parts[7];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts[8] != "overview" {
            return Entry::Unavailable;
        }
        return Entry::Link(parts[6].to_owned(), id.to_owned());
    }
    if parts.len() >= 6
        && parts[1] == "holdings"
        && parts
            .windows(2)
            .any(|pair| pair[0] == "erpx-management" && pair[1] == "executive")
        && !(parts[3] == "erpx-management" && parts[4] == "executive")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[3] == "erpx-management"
        && parts[4] == "executive"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 5 {
            return Entry::Unavailable;
        }
        return Entry::Nav;
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "agents"
    {
        if parts.len() == 5 {
            if slug.is_empty() || parts[2] != slug {
                return Entry::Unavailable;
            }
            return Entry::Governance;
        }
        if parts.len() == 6 && parts[5].is_empty() {
            return Entry::Unavailable;
        }
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "approvals"
    {
        if slug.is_empty() || parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts.len() == 5 {
            return Entry::Approvals;
        }
        if parts.len() == 6 && parts[5] == "templates" {
            return Entry::ApprovalsTemplates;
        }
        if parts.len() == 6 && matches!(parts[5], "issues" | "history") {
            return Entry::Approvals;
        }
        return Entry::Unavailable;
    }
    if parts.len() >= 6
        && parts[1] == "holdings"
        && parts
            .windows(2)
            .any(|pair| pair[0] == "administration" && pair[1] == "approvals")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[3] == "administration"
        && parts[4] == "business-readiness"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 5 {
            return Entry::Unavailable;
        }
        return Entry::Readiness;
    }
    if parts.len() >= 6
        && parts[1] == "holdings"
        && parts
            .windows(2)
            .any(|pair| pair[0] == "administration" && pair[1] == "business-readiness")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 5
        && parts[1] == "holdings"
        && parts[3] == "knowledge"
        && parts[4] == "help"
    {
        if slug.is_empty() || parts[2] != slug || parts.len() != 5 {
            return Entry::Unavailable;
        }
        return Entry::Feedback;
    }
    if parts.len() >= 6
        && parts[1] == "holdings"
        && parts
            .windows(2)
            .any(|pair| pair[0] == "knowledge" && pair[1] == "help")
    {
        return Entry::Unavailable;
    }
    if parts.len() >= 5 && parts[1] == "holdings" {
        let manage_at = parts.iter().any(|seg| *seg == "erpx-management");
        if manage_at && (slug.is_empty() || parts[2] != slug) {
            return Entry::Unavailable;
        }
    }
    if parts.len() < 7
        || parts[1] != "holdings"
        || parts[3] != "administration"
        || parts[4] != "agents"
        || parts[5] != "records"
        || !matches!(
            parts[6],
            "agent_assignment" | "agent_invocation" | "agent_pool" | "agent_session" | "agent_version"
        )
    {
        if parts.len() >= 5
            && parts[1] == "holdings"
            && parts[3] == "administration"
            && (slug.is_empty() || parts[2] != slug)
        {
            return Entry::Unavailable;
        }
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
    if matches!(parts[6], "agent_pool" | "agent_session") {
        let section = if parts.len() == 9 {
            if parts[8].is_empty() {
                return Entry::Unavailable;
            }
            parts[8].to_owned()
        } else {
            "overview".to_owned()
        };
        return if parts[6] == "agent_pool" {
            Entry::Pool(id.to_owned(), section)
        } else {
            Entry::Session(id.to_owned(), section)
        };
    }
    if parts[6] == "agent_invocation" {
        let section = if parts.len() == 9 {
            if parts[8].is_empty() {
                return Entry::Unavailable;
            }
            parts[8].to_owned()
        } else {
            "overview".to_owned()
        };
        return Entry::Invocation(id.to_owned(), section);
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
    let kind = crate::select::setting("ERPX_ADMIN_RECORD_KIND")?;
    let id = crate::select::setting("ERPX_ADMIN_RECORD_ID")?;
    synth_route(slug, &kind, &id)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn synth_route(slug: &str, kind: &str, id: &str) -> Option<String> {
    if slug.is_empty() || !kind_ok(kind) {
        return None;
    }
    let id = if kind == "iam_group" {
        clean_iam_group_id(id)?
    } else {
        clean_id(id)?
    };
    Some(format!("/admin/{slug}/{kind}/{}", pct_enc(&id)))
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

fn workflow_key(slug: &str, product: &str, workflow: &str) -> String {
    format!("{slug}\u{1f}workflow\u{1f}{product}\u{1f}{workflow}")
}

fn work_role_error(error: &RoleError) -> AdminError {
    match error {
        RoleError::Unauthenticated(_) => AdminError::Unauthorized,
        RoleError::Conflict(message) => AdminError::Conflict(message.clone()),
        RoleError::Transport(message) => AdminError::Unavailable(message.clone()),
        RoleError::Malformed(message) => AdminError::Invalid(message.clone()),
        RoleError::Http {
            status,
            code,
            message,
        } => match status {
            401 => AdminError::Unauthorized,
            403 => AdminError::Forbidden,
            404 => AdminError::NotFound,
            _ => AdminError::Unavailable(format!("http {status} {code}: {message}")),
        },
    }
}

fn href_scope(href: &str, slug: &str) -> Option<(Option<String>, Option<String>)> {
    let path = href.split(['?', '#']).next().unwrap_or(href);
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 4
        && parts[0] == ""
        && parts[1] == "holdings"
        && parts[2] == slug
        && parts.last().copied() == Some("home")
    {
        let (branch, dept, cursor) = scoped_cursor(&parts[3..])?;
        if 3 + cursor != parts.len() - 1 {
            return None;
        }
        return Some((branch.map(str::to_owned), dept.map(str::to_owned)));
    }
    if slug != "oasis-demo" {
        return None;
    }
    match parts.as_slice() {
        ["", "sales"] => Some((None, None)),
        ["", "departments", dept, "sales"] if scope_id_ok(dept) => {
            Some((None, Some((*dept).to_owned())))
        }
        ["", branch, "sales"] if scope_id_ok(branch) => {
            Some((Some((*branch).to_owned()), None))
        }
        ["", branch, dept, "sales"] if scope_id_ok(branch) && scope_id_ok(dept) => {
            Some((Some((*branch).to_owned()), Some((*dept).to_owned())))
        }
        _ => None,
    }
}

fn target_scope(target: &AdminWorkRoleTarget) -> Option<(Option<String>, Option<String>)> {
    let path = target
        .target
        .split(['?', '#'])
        .next()
        .unwrap_or(&target.target);
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 3 || parts[0] != "" || parts[1] != "holdings" || parts[2] != target.slug {
        return None;
    }
    let (branch, dept, _) = scoped_cursor(&parts[3..])?;
    Some((branch.map(str::to_owned), dept.map(str::to_owned)))
}

fn option_applies(option: &RoleOption, target: &AdminWorkRoleTarget) -> bool {
    let Some((target_branch, target_dept)) = target_scope(target) else {
        return false;
    };
    let Some((option_branch, option_dept)) = href_scope(&option.href, &target.slug) else {
        return false;
    };
    let branch_ok = option_branch
        .as_deref()
        .is_none_or(|branch| target_branch.as_deref() == Some(branch));
    let dept_ok = option_dept
        .as_deref()
        .is_none_or(|dept| target_dept.as_deref() == Some(dept));
    branch_ok && dept_ok
}

fn work_role_result(
    result: &Result<RoleList, RoleError>,
    target: &AdminWorkRoleTarget,
) -> Result<AdminWorkRoleChoices, AdminError> {
    match result {
        Ok(list) => {
            let permitted: Vec<RoleOption> = visible_options(list, &target.company_id)
                .into_iter()
                .filter(|option| option_applies(option, target))
                .collect();
            if permitted.is_empty() {
                return Err(AdminError::Forbidden);
            }
            let current_target = !roles_revoked(list, &target.company_id)
                && list.selected.is_some()
                && permitted.iter().any(|option| {
                    Some(option.id.as_str()) == list.selected.as_deref()
                        && option.version == list.selected_version
                });
            Ok(AdminWorkRoleChoices {
                company_name: target.company_id.clone(),
                options: permitted
                    .into_iter()
                    .map(|option| AdminWorkRoleOption {
                        assignment_id: option.id,
                        assignment_version: option.version,
                        label: option.label,
                    })
                    .collect(),
                revision: list.revision,
                current_target,
            })
        }
        Err(error) => Err(work_role_error(error)),
    }
}

#[component]
fn AdminWorkRoleView(port: RoleWrap, target: AdminWorkRoleTarget, changed: bool) -> Element {
    let first = port.0.clone();
    let mut epoch = use_signal(|| 0u64);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let mapped = got
        .as_ref()
        .map(|result| work_role_result(result, &target));
    let retry = matches!(&got, Some(Err(error)) if !matches!(error, RoleError::Http { status: 403 | 404, .. }));
    rsx! {
        div { class: "admin-root",
            match mapped {
                None => rsx! { p { class: "admin-muted", "Loading…" } },
                Some(result) => rsx! {
                    { AdminWorkRoleScreen(target.clone(), result, changed) }
                    if retry {
                        button {
                            type: "button",
                            onclick: move |_| {
                                let next_epoch = *epoch.read();
                                epoch.set(next_epoch.wrapping_add(1));
                            },
                            "Check again"
                        }
                    }
                },
            }
        }
    }
}

fn launch_ready(
    result: &Result<RoleList, RoleError>,
    target: &AdminWorkRoleTarget,
    changed: bool,
) -> bool {
    let mapped = work_role_result(result, target);
    matches!(
        admin_work_role_step(target, &mapped, changed),
        AdminWorkRoleStep::Launch(_)
    )
}

#[component]
fn AdminLaunchView(port: RoleWrap, target: AdminWorkRoleTarget, changed: bool) -> Element {
    let first = port.0.clone();
    let mut epoch = use_signal(|| 0u64);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let target_effect = target.clone();
    use_effect(move || {
        if let Some(result) = &*list.read() {
            if launch_ready(result, &target_effect, changed) {
                go(&target_effect.target);
            }
        }
    });
    let got = list.read().clone();
    let mapped = got
        .as_ref()
        .map(|result| work_role_result(result, &target));
    let opening = mapped.as_ref().is_some_and(|result| {
        matches!(
            admin_work_role_step(&target, result, changed),
            AdminWorkRoleStep::Launch(_)
        )
    });
    let retry = matches!(&got, Some(Err(error)) if !matches!(error, RoleError::Http { status: 403 | 404, .. }));
    let href = target.target.clone();
    rsx! {
        div { class: "admin-root",
            match mapped {
                None => rsx! { p { class: "admin-muted", "Loading…" } },
                Some(result) if opening => rsx! {
                    section { class: "admin-card", aria_label: "Open Admin workspace",
                        h2 { class: "admin-h2", "Open workspace" }
                        p { class: "admin-muted", "Opening your workspace…" }
                        a { href: "{href}", "Open workspace" }
                    }
                },
                Some(result) => rsx! {
                    { AdminWorkRoleScreen(target.clone(), result, changed) }
                    if retry {
                        button {
                            type: "button",
                            onclick: move |_| {
                                let next_epoch = *epoch.read();
                                epoch.set(next_epoch.wrapping_add(1));
                            },
                            "Check again"
                        }
                    }
                },
            }
        }
    }
}

fn credential_param_present(value: &str) -> bool {
    let Some(query) = value
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query)
    else {
        return false;
    };
    query.split('&').any(|pair| {
        let name = pair.split('=').next().unwrap_or(pair).trim();
        name.contains('%')
            || ["code", "state", "token", "session_token", "error", "_rsc"]
                .iter()
                .any(|key| name.eq_ignore_ascii_case(key))
    })
}

fn sign_in_next_ok(value: &str) -> bool {
    let path = value.split(['?', '#']).next().unwrap_or_default();
    let first = path.split('/').nth(1).unwrap_or_default();
    erpx_ui::valid_return_path(value)
        && !first.contains('%')
        && !matches!(first, "sso" | "api" | "login" | "product-entry")
        && !credential_param_present(value)
}

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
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

fn sign_in_required(raw: Option<String>) -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    let next = login_next(raw.as_deref()).filter(|value| sign_in_next_ok(value));
    let expired = login_expired(raw.as_deref());
    match front {
        Some(port) => rsx! {
            div { class: "admin-root",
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
            let href = match &next {
                Some(next) => format!(
                    "{}/login?next={}",
                    crate::select::ACCOUNT_ORIGIN,
                    erpx_client::wire::escape(next)
                ),
                None => format!("{}/login", crate::select::ACCOUNT_ORIGIN),
            };
            rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin sign in required",
                        h2 { class: "admin-h2", "Sign in required" }
                        p { class: "admin-muted", "Sign in and choose a company workspace to open Admin." }
                        a { href: "{href}", "Sign in to Account" }
                    }
                }
            }
        }
    }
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
        move || {
            (
                key,
                None::<Arc<dyn AdminPort>>,
                None::<Arc<dyn RolePort>>,
                None::<(String, Arc<dyn AdminPort>)>,
            )
        }
    });
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required(raw);
    }
    let Gate::Open(context) = opened else {
        return sign_in_required(raw);
    };
    let bound_company = context.company().to_owned();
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
        let role_http = HttpRolePort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            bound_company.clone(),
            erpx_ui::live_transport(),
        );
        let built_role: Arc<dyn RolePort> = Arc::new(role_http);
        port_memo.set((key.clone(), Some(built), Some(built_role), current.3.clone()));
    }
    let port = port_memo.read().clone().1.expect("memoized admin port");
    let role_port = port_memo
        .read()
        .clone()
        .2
        .expect("memoized role port");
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
        let platform_key = port_key(
            &stand.base,
            &stand.slug,
            &stand.headers,
            None,
            held_user.as_deref(),
        );
        let current = port_memo.read().clone();
        let cached = current.3.clone();
        let platform_port = match cached {
            Some((stored, built)) if stored == platform_key => built,
            _ => {
                let mut platform_http = HttpAdminPort::new(
                    stand.base.clone(),
                    stand.slug.clone(),
                    stand.headers.clone(),
                    erpx_ui::live_transport(),
                );
                if let Some(user_id) = held_user.clone() {
                    platform_http = platform_http.with_context_user(user_id);
                }
                let built: Arc<dyn AdminPort> = Arc::new(platform_http);
                port_memo.set((
                    current.0,
                    current.1,
                    current.2,
                    Some((platform_key, built.clone())),
                ));
                built
            }
        };
        let scope = format!(
            "{}\u{1f}commercial-packages",
            scope_key(&slug, &platform_port)
        );
        return rsx! {
            div { key: "{scope}",
                { CommercialPackagesScreen(platform_port, slug) }
            }
        };
    }
    if entry == Entry::PlatformOperations {
        let platform_key = port_key(
            &stand.base,
            &stand.slug,
            &stand.headers,
            None,
            held_user.as_deref(),
        );
        let current = port_memo.read().clone();
        let cached = current.3.clone();
        let platform_port = match cached {
            Some((stored, built)) if stored == platform_key => built,
            _ => {
                let mut platform_http = HttpAdminPort::new(
                    stand.base.clone(),
                    stand.slug.clone(),
                    stand.headers.clone(),
                    erpx_ui::live_transport(),
                );
                if let Some(user_id) = held_user.clone() {
                    platform_http = platform_http.with_context_user(user_id);
                }
                let built: Arc<dyn AdminPort> = Arc::new(platform_http);
                port_memo.set((
                    current.0,
                    current.1,
                    current.2,
                    Some((platform_key, built.clone())),
                ));
                built
            }
        };
        let scope = format!(
            "{}\u{1f}platform-operations",
            scope_key(&slug, &platform_port)
        );
        return rsx! {
            div { key: "{scope}",
                { OperationsSection(platform_port, slug, None, None) }
            }
        };
    }
    if entry == Entry::ManageErpx {
        let platform_key = port_key(
            &stand.base,
            &stand.slug,
            &stand.headers,
            None,
            held_user.as_deref(),
        );
        let current = port_memo.read().clone();
        let cached = current.3.clone();
        let platform_port = match cached {
            Some((stored, built)) if stored == platform_key => built,
            _ => {
                let mut platform_http = HttpAdminPort::new(
                    stand.base.clone(),
                    stand.slug.clone(),
                    stand.headers.clone(),
                    erpx_ui::live_transport(),
                );
                if let Some(user_id) = held_user.clone() {
                    platform_http = platform_http.with_context_user(user_id);
                }
                let built: Arc<dyn AdminPort> = Arc::new(platform_http);
                port_memo.set((
                    current.0,
                    current.1,
                    current.2,
                    Some((platform_key, built.clone())),
                ));
                built
            }
        };
        let scope = format!(
            "{}\u{1f}manage-erpx",
            scope_key(&slug, &platform_port)
        );
        return rsx! {
            div { key: "{scope}",
                { OperationsSection(platform_port, slug, None, None) }
            }
        };
    }
    if entry == Entry::Operations {
        let platform_key = port_key(
            &stand.base,
            &stand.slug,
            &stand.headers,
            None,
            held_user.as_deref(),
        );
        let current = port_memo.read().clone();
        let cached = current.3.clone();
        let platform_port = match cached {
            Some((stored, built)) if stored == platform_key => built,
            _ => {
                let mut platform_http = HttpAdminPort::new(
                    stand.base.clone(),
                    stand.slug.clone(),
                    stand.headers.clone(),
                    erpx_ui::live_transport(),
                );
                if let Some(user_id) = held_user.clone() {
                    platform_http = platform_http.with_context_user(user_id);
                }
                let built: Arc<dyn AdminPort> = Arc::new(platform_http);
                port_memo.set((
                    current.0,
                    current.1,
                    current.2,
                    Some((platform_key, built.clone())),
                ));
                built
            }
        };
        let scope = format!(
            "{}\u{1f}operations",
            scope_key(&slug, &platform_port)
        );
        return rsx! {
            div { key: "{scope}",
                { OperationsSection(platform_port, slug, None, None) }
            }
        };
    }
    if entry == Entry::BackupRecovery {
        let platform_key = port_key(
            &stand.base,
            &stand.slug,
            &stand.headers,
            None,
            held_user.as_deref(),
        );
        let current = port_memo.read().clone();
        let cached = current.3.clone();
        let platform_port = match cached {
            Some((stored, built)) if stored == platform_key => built,
            _ => {
                let mut platform_http = HttpAdminPort::new(
                    stand.base.clone(),
                    stand.slug.clone(),
                    stand.headers.clone(),
                    erpx_ui::live_transport(),
                );
                if let Some(user_id) = held_user.clone() {
                    platform_http = platform_http.with_context_user(user_id);
                }
                let built: Arc<dyn AdminPort> = Arc::new(platform_http);
                port_memo.set((
                    current.0,
                    current.1,
                    current.2,
                    Some((platform_key, built.clone())),
                ));
                built
            }
        };
        let scope = format!(
            "{}\u{1f}backup-recovery",
            scope_key(&slug, &platform_port)
        );
        return rsx! {
            div { key: "{scope}",
                { OperationsSection(platform_port, slug, None, None) }
            }
        };
    }
    if entry == Entry::DirectoryObjects {
        let scope = format!("{}\u{1f}directory-objects", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { DirectoryObjectsScreen(port, slug) }
            }
        };
    }
    if let Entry::DirectoryWork(connection_id) = &entry {
        let scope = format!("{}\u{1f}directory-work", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { DirectoryWorkScreen(port, slug, connection_id.clone()) }
            }
        };
    }
    if entry == Entry::Accounts || entry == Entry::Matrix || entry == Entry::Roles {
        let scope = format!("{}\u{1f}iam", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { IamWorkspaceScreen(port, slug) }
            }
        };
    }
    if entry == Entry::Policies {
        let scope = format!("{}\u{1f}access-policies", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { AccessPoliciesScreen(port, slug) }
            }
        };
    }
    if entry == Entry::Governance {
        let scope = format!("{}\u{1f}governance", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { GovernanceWorkspaceScreen(port, slug) }
            }
        };
    }
    if entry == Entry::Approvals {
        let scope = format!("{}\u{1f}approvals", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { ApprovalsScreen(port, slug) }
            }
        };
    }
    if entry == Entry::ApprovalsTemplates {
        let scope = format!("{}\u{1f}approvals-templates", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { ApprovalsTemplatesScreen(port, slug) }
            }
        };
    }
    if entry == Entry::Readiness {
        let scope = format!("{}\u{1f}business-readiness", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { ReadinessWorkspaceScreen(port, slug) }
            }
        };
    }
    if entry == Entry::Feedback {
        let scope = format!("{}\u{1f}feedback-settings", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { FeedbackSettingsScreen(port, slug) }
            }
        };
    }
    if entry == Entry::Billing {
        let scope = format!("{}\u{1f}billing", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { BillingWorkspaceScreen(port, slug) }
            }
        };
    }
    if entry == Entry::Brand {
        let scope = format!("{}\u{1f}brand", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { BrandWorkspaceScreen(port, slug) }
            }
        };
    }
    if entry == Entry::Organization {
        let scope = format!("{}\u{1f}organization", scope_key(&slug, &port));
        return rsx! {
            div { key: "{scope}",
                { OrganizationWorkspaceScreen(port, slug) }
            }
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
    if let Entry::RoleChoice(role) = &entry {
        if role.company != bound_company {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        }
        let target = admin_work_role_target(Some(&role.company), Some(&role.next))
            .filter(|target| target.slug == slug);
        let Some(target) = target else {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        };
        let scope = format!(
            "{}\u{1f}admin-role-choice\u{1f}{}\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            role.company,
            role.next,
            role.changed
        );
        return rsx! {
            div { key: "{scope}",
                AdminWorkRoleView { port: RoleWrap(role_port), target, changed: role.changed }
            }
        };
    }
    if let Entry::Launch(role) = &entry {
        if role.company != bound_company {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        }
        let target = admin_work_role_target(Some(&role.company), Some(&role.next))
            .filter(|target| target.slug == slug);
        let Some(target) = target else {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        };
        let scope = format!(
            "{}\u{1f}admin-launch\u{1f}{}\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            role.company,
            role.next,
            role.changed
        );
        return rsx! {
            div { key: "{scope}",
                AdminLaunchView { port: RoleWrap(role_port), target, changed: role.changed }
            }
        };
    }
    if entry == Entry::Stripe {
        let pos_context = key_context
            .clone()
            .filter(|ctx| ctx.branch().is_none() && ctx.department().is_none());
        let Some(pos_context) = pos_context else {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        };
        let mut pos_http = HttpPosPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(pos_context.with_module("pos").with_destination("pos"));
        if let Some(user_id) = held_user.clone() {
            pos_http = pos_http.with_context_user(user_id);
        }
        let pos_port: Arc<dyn PosPort> = Arc::new(pos_http);
        let scope = format!("{}\u{1f}stripe", key);
        return rsx! {
            div { key: "{scope}",
                { ProviderPayments(pos_port, slug) }
            }
        };
    }
    if let Entry::Assignment(id, section) = &entry {
        let scope = format!(
            "{}\u{1f}assignment\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            id,
            section
        );
        return rsx! {
            div { key: "{scope}",
                { AssignmentRecordSection(port, slug, id.clone(), section.clone()) }
            }
        };
    }
    if let Entry::Invocation(id, section) = &entry {
        if !agent_invocation_record_section_ok(section) {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        }
        let scope = format!(
            "{}\u{1f}invocation\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            id,
            section
        );
        return rsx! {
            div { key: "{scope}",
                { InvocationRecordSection(port, slug, id.clone(), section.clone()) }
            }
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
        let scope = format!(
            "{}\u{1f}technology-position\u{1f}{}",
            scope_key(&slug, &port),
            id
        );
        return rsx! {
            div { key: "{scope}",
                { PositionRecord(port, slug, id.clone()) }
            }
        };
    }
    if let Entry::Branch(id, section) = &entry {
        let scope = format!(
            "{}\u{1f}technology-branch\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            id,
            section
        );
        return rsx! {
            div { key: "{scope}",
                { BranchRecordSection(port, slug, id.clone(), section.clone()) }
            }
        };
    }
    if let Entry::Level(id, section) = &entry {
        let scope = format!(
            "{}\u{1f}technology-level\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            id,
            section
        );
        return rsx! {
            div { key: "{scope}",
                { LevelRecordSection(port, slug, id.clone(), section.clone()) }
            }
        };
    }
    if let Entry::Person(id, section) = &entry {
        let scope = format!(
            "{}\u{1f}technology-person\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            id,
            section
        );
        return rsx! {
            div { key: "{scope}",
                { PersonRecord(port, slug, id.clone()) }
            }
        };
    }
    if let Entry::Team(id, section) = &entry {
        let scope = format!(
            "{}\u{1f}technology-team\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            id,
            section
        );
        return rsx! {
            div { key: "{scope}",
                { TeamRecord(port, slug, id.clone()) }
            }
        };
    }
    if let Entry::Department(..) = &entry {
        return rsx! {
            div { class: "admin-root",
                section { class: "admin-card", aria_label: "Admin record link unavailable",
                    h2 { class: "admin-h2", "Record link unavailable" }
                    p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    if let Entry::Pool(id, section) | Entry::Session(id, section) = &entry {
        let (kind, ok) = match &entry {
            Entry::Pool(..) => ("agent_pool", pool_record_section_ok(section)),
            _ => ("agent_session", session_record_section_ok(section)),
        };
        if !ok {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        }
        let scope = format!(
            "{}\u{1f}pool-session\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            kind,
            id
        );
        return rsx! {
            div { key: "{scope}",
                { AdminRoot(port, slug, Some(kind.to_owned()), Some(id.clone())) }
            }
        };
    }
    let company_entry = match &entry {
        Entry::Company(id, section) => Some((id.clone(), Some(section.clone()))),
        Entry::Link(kind, id) if kind == "company" => Some((id.clone(), None)),
        _ => None,
    };
    if let Some((id, section)) = company_entry {
        if id != bound_company {
            return rsx! {
                div { class: "admin-root",
                    section { class: "admin-card", aria_label: "Admin record link unavailable",
                        h2 { class: "admin-h2", "Record link unavailable" }
                        p { class: "admin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    }
                }
            };
        }
        let scope = format!(
            "{}\u{1f}technology-company\u{1f}{}\u{1f}{}",
            scope_key(&slug, &port),
            id,
            section.as_deref().unwrap_or_default()
        );
        return match section {
            Some(section) => rsx! {
                div { key: "{scope}",
                    { CompanyRecordSection(port, slug, id, section) }
                }
            },
            None => rsx! {
                div { key: "{scope}",
                    { AdminSection(port, slug, Some(RecordKind::Company), Some(id)) }
                }
            },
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
        | Entry::BackupRecovery
        | Entry::DirectoryObjects
        | Entry::DirectoryWork(..)
        | Entry::Accounts
        | Entry::Policies
        | Entry::Matrix
        | Entry::Roles
        | Entry::Stripe
        | Entry::Governance
        | Entry::Approvals
        | Entry::ApprovalsTemplates
        | Entry::Billing
        | Entry::Brand
        | Entry::Readiness
        | Entry::Feedback
        | Entry::RoleChoice(..)
        | Entry::Launch(..)
        | Entry::Unavailable
        | Entry::Assignment(..)
        | Entry::Invocation(..)
        | Entry::Position(..)
        | Entry::Company(..)
        | Entry::Department(..)
        | Entry::Branch(..)
        | Entry::Level(..)
        | Entry::Person(..)
        | Entry::Team(..)
        | Entry::Pool(..)
        | Entry::Session(..)
        | Entry::Workflow(..) => {
            (None, None)
        }
    };
    let scope = format!(
        "{}\u{1f}admin-root\u{1f}{}\u{1f}{}",
        scope_key(&slug, &port),
        detail_kind.as_deref().unwrap_or_default(),
        detail_id.as_deref().unwrap_or_default()
    );
    rsx! {
        div { key: "{scope}",
            { AdminRoot(port, slug, detail_kind, detail_id) }
        }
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
        let view = mount.find("AdminRoot").expect("view");
        let resolved = mount.find("resolve_context").expect("resolved context");
        let fallback_at = mount
            .find("crate::select::context(\"ADMIN\")")
            .expect("fallback");
        let signin = mount.find("return sign_in_required(raw);").expect("sign in view");
        assert!(boot < resolved && resolved < gate_at);
        assert!(fallback_at < resolved);
        assert!(gate_at < signin && signin < port);
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(source.contains("crate::select::use_bound_context(&stand)"));
        assert!(mount.contains("(held_context, held_user, denied)"));
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(source.contains("Sign in required"));
        assert!(source.contains("fn sign_in_required(raw: Option<String>)"));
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
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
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
        assert_eq!(
            super::entry_for(
                "erpx",
                Some("/holdings/erpx/branches/main/erpx-management".to_owned())
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn holding_erpx_operations_opens_manage_erpx_only_in_erpx_holding() {
        for raw in [
            "/holdings/erpx/erpx-management/operations",
            "/holdings/erpx/erpx-management/operations/",
            "/holdings/erpx/erpx-management/operations?product=manage_erpx",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::ManageErpx,
                "{raw}"
            );
        }
        for (slug, raw) in [
            ("", "/holdings/erpx/erpx-management/operations"),
            ("ERPX", "/holdings/erpx/erpx-management/operations"),
            ("erpx", "/holdings/ERPX/erpx-management/operations"),
        ] {
            assert_eq!(
                super::entry_for(slug, Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{slug} {raw}"
            );
        }
    }

    #[test]
    fn holding_erpx_management_malformed_and_cross_holding_fails_closed() {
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
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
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
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < operations_at && operations_at < screen_at && screen_at < view);
        let branch = &mount[operations_at..screen_at];
        assert!(branch.contains("HttpAdminPort::new"), "{branch}");
        assert!(branch.contains(".with_context_user(user_id)"), "{branch}");
        assert!(!branch.contains(".with_context(context)"), "{branch}");
        assert!(!branch.contains("OperationsSection(port, slug"), "{branch}");
    }

    #[test]
    fn backup_recovery_section_opens_only_on_erpx_shared_entry() {
        for raw in [
            "/?product=backup_recovery",
            "/product-entry?product=backup_recovery",
            "/?product=backup_recovery&tab=health",
            "/?product=%62ackup_recovery",
            "/holdings/erpx/erpx-management/backup-recovery",
            "/holdings/erpx/erpx-management/backup-recovery/",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::BackupRecovery,
                "{raw}"
            );
        }
        for slug in ["acme", "local", ""] {
            assert_eq!(
                super::entry_for(slug, Some("/?product=backup_recovery".to_owned())),
                super::Entry::Unavailable,
                "{slug}"
            );
            assert_ne!(
                super::entry_for(slug, Some("/holdings/erpx/erpx-management/backup-recovery".to_owned())),
                super::Entry::BackupRecovery,
                "{slug}"
            );
        }
        for raw in [
            "/?product=backup_recovery&product=backup_recovery",
            "/?product",
            "/?product=",
            "/?product=Backup_Recovery",
            "/?product=backup-recovery",
            "/?product=backup_recoveryx",
            "/nowhere?product=backup_recovery",
            "/?product=operations",
        ] {
            assert_ne!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::BackupRecovery,
                "{raw}"
            );
        }
    }

    #[test]
    fn standalone_mount_dispatches_backup_recovery_to_operations_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let backup_at = mount
            .find("entry == Entry::BackupRecovery")
            .expect("backup recovery branch");
        let screen_at = mount[backup_at..]
            .find("OperationsSection(platform_port, slug, None, None)")
            .map(|at| backup_at + at)
            .expect("screen");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < backup_at && backup_at < screen_at && screen_at < view);
        let branch = &mount[backup_at..screen_at];
        assert!(branch.contains("HttpAdminPort::new"), "{branch}");
        assert!(branch.contains(".with_context_user(user_id)"), "{branch}");
        assert!(!branch.contains(".with_context(context)"), "{branch}");
        assert!(!branch.contains("OperationsSection(port, slug"), "{branch}");
        assert!(branch.contains("let platform_key = port_key("), "{branch}");
        assert!(branch.contains("held_user.as_deref()"), "{branch}");
        assert!(branch.contains("current.3.clone()"), "{branch}");
        assert!(branch.contains("stored == platform_key"), "{branch}");
        assert!(branch.contains("port_memo.set(("), "{branch}");
        assert!(branch.contains("scope_key(&slug, &platform_port)"), "{branch}");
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
            super::Entry::Session("s-1".to_owned(), "overview".to_owned())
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
            super::Entry::Session("s-1".to_owned(), "overview".to_owned())
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/brand/records/brand_draft/b-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Link("brand_draft".to_owned(), "b-1".to_owned())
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
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < section_at && section_at < view);
        assert!(source.contains("screens::AssignmentRecordSection"));
    }

    #[test]
    fn holding_agent_pool_and_session_invalid_section_reaches_launcher_guard_before_owner_read() {
        for section in ["history", "documents", "tasks", "Overview", " overview"] {
            assert_eq!(
                super::entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/administration/agents/records/agent_pool/pool-1/{section}"
                    ))
                ),
                super::Entry::Pool("pool-1".to_owned(), section.to_owned()),
                "{section}"
            );
            assert_eq!(
                super::entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/administration/agents/records/agent_session/s-1/{section}"
                    ))
                ),
                super::Entry::Session("s-1".to_owned(), section.to_owned()),
                "{section}"
            );
            assert!(!super::pool_record_section_ok(section), "{section}");
            assert!(!super::session_record_section_ok(section), "{section}");
        }
        assert!(super::pool_record_section_ok("overview"));
        assert!(super::session_record_section_ok("overview"));
        assert!(!super::pool_record_section_ok(""));
        assert!(!super::session_record_section_ok(""));
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/other/administration/agents/records/agent_pool/pool-1/history"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/other/administration/agents/records/agent_session/s-1/history"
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
        let guard_at = mount.find("Entry::Pool(id, section)").expect("pool session guard");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < guard_at && guard_at < view);
        assert!(mount.contains("pool_record_section_ok(section)"));
        assert!(mount.contains("session_record_section_ok(section)"));
    }

    #[test]
    fn holding_agent_invocation_and_pool_links_open_typed_records_in_matching_holding() {
        for (kind, id) in [("agent_invocation", "ai-1")] {
            for raw in [
                format!("/holdings/acme/administration/agents/records/{kind}/{id}/overview"),
                format!("/holdings/acme/administration/agents/records/{kind}/{id}/overview?tab=events"),
                format!("/holdings/acme/administration/agents/records/{kind}/{id}"),
            ] {
                assert_eq!(
                    super::entry_for("acme", Some(raw.clone())),
                    super::Entry::Invocation(id.to_owned(), "overview".to_owned()),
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
            let section_at = mount
                .find("InvocationRecordSection(port, slug")
                .expect("invocation section");
            let view = mount
                .find("AdminRoot(port, slug, detail_kind, detail_id)")
                .expect("view");
            assert!(entry_at < section_at && section_at < view);
            assert!(mount.contains("agent_invocation_record_section_ok(section)"));
            assert!(source.contains("screens::InvocationRecordSection"));
            assert_eq!(
                super::entry_for("acme", Some(format!("/admin/acme/{kind}/{id}"))),
                super::Entry::Link(kind.to_owned(), id.to_owned()),
                "{kind} main route"
            );
        }
        for raw in [
            "/holdings/acme/administration/agents/records/agent_pool/pool-1/overview".to_owned(),
            "/holdings/acme/administration/agents/records/agent_pool/pool-1/overview?tab=events"
                .to_owned(),
            "/holdings/acme/administration/agents/records/agent_pool/pool-1".to_owned(),
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.clone())),
                super::Entry::Pool("pool-1".to_owned(), "overview".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/agent_pool/pool-1".to_owned())),
            super::Entry::Link("agent_pool".to_owned(), "pool-1".to_owned()),
            "agent_pool main route"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/agents/records/agent_session/s-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Session("s-1".to_owned(), "overview".to_owned())
        );
    }

    #[test]
    fn holding_agent_invocation_and_pool_links_fail_closed_on_wrong_holding_or_section() {
        for kind in ["agent_invocation"] {
            for section in ["history", "Overview"] {
                assert_eq!(
                    super::entry_for(
                        "acme",
                        Some(format!(
                            "/holdings/acme/administration/agents/records/{kind}/rec-1/{section}"
                        ))
                    ),
                    super::Entry::Invocation("rec-1".to_owned(), section.to_owned()),
                    "{section}"
                );
                assert!(
                    !erpx_admin_product_ui::screens::agent_invocation_record_section_ok(section),
                    "{section}"
                );
            }
            for raw in [
                format!("/holdings/other/administration/agents/records/{kind}/rec-1/overview"),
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
        for raw in [
            "/holdings/other/administration/agents/records/agent_pool/rec-1/overview",
            "/holdings/other/administration/agents/records/agent_pool/rec-1/history",
            "/holdings/acme/administration/agents/records/agent_pool/rec-1/",
            "/holdings/acme/administration/agents/records/agent_pool/",
            "/holdings/acme/administration/agents/records/agent_pool",
            "/holdings/acme/administration/agents/records/agent_pool/has space/overview",
            "/holdings/acme/administration/agents/records/agent_pool/rec-1/overview/extra",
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
                Some("/holdings/acme/administration/agents/records/agent_pool/rec-1/overview".to_owned())
            ),
            super::Entry::Unavailable,
            "agent_pool empty slug"
        );
    }

    #[test]
    fn holding_brand_version_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/brand/records/brand_version/bv-1/overview",
            "/holdings/acme/administration/brand/records/brand_version/bv-1/overview?tab=events",
            "/holdings/acme/administration/brand/records/brand_version/bv-1",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("brand_version".to_owned(), "bv-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/brand_version/bv-1".to_owned())),
            super::Entry::Link("brand_version".to_owned(), "bv-1".to_owned()),
            "brand_version main route"
        );
    }

    #[test]
    fn holding_brand_version_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/brand/records/brand_version/bv-1/overview",
            "/holdings/ACME/administration/brand/records/brand_version/bv-1/overview",
            "/holdings/acme/administration/brand/records/brand_version/bv-1/history",
            "/holdings/acme/administration/brand/records/brand_version/bv-1/Overview",
            "/holdings/acme/administration/brand/records/brand_version/bv-1/ overview",
            "/holdings/acme/administration/brand/records/brand_version/bv-1/",
            "/holdings/acme/administration/brand/records/brand_version/",
            "/holdings/acme/administration/brand/records/brand_version",
            "/holdings/acme/administration/brand/records/brand_version/has space/overview",
            "/holdings/acme/administration/brand/records/brand_version/bv-1/overview/extra",
            "/holdings//administration/brand/records/brand_version/bv-1/overview",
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
                    "/holdings/acme/administration/brand/records/brand_version/bv-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_agent_session_and_version_links_open_typed_records_in_matching_holding() {
        for (kind, id) in [("agent_version", "v-1")] {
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
        for raw in [
            "/holdings/acme/administration/agents/records/agent_session/s-1/overview".to_owned(),
            "/holdings/acme/administration/agents/records/agent_session/s-1/overview?tab=events"
                .to_owned(),
            "/holdings/acme/administration/agents/records/agent_session/s-1".to_owned(),
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.clone())),
                super::Entry::Session("s-1".to_owned(), "overview".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/agent_session/s-1".to_owned())),
            super::Entry::Link("agent_session".to_owned(), "s-1".to_owned()),
            "agent_session main route"
        );
        assert!(erpx_admin_product_ui::screens::agent_version_record_section_ok("overview"));
        assert!(!erpx_admin_product_ui::screens::agent_version_record_section_ok("history"));
        assert!(!erpx_admin_product_ui::screens::agent_version_record_section_ok(""));
    }

    #[test]
    fn holding_agent_session_and_version_links_fail_closed_on_wrong_holding_or_section() {
        for kind in ["agent_version"] {
            for raw in [
                format!("/holdings/other/administration/agents/records/{kind}/rec-1/overview"),
                format!("/holdings/ACME/administration/agents/records/{kind}/rec-1/overview"),
                format!("/holdings/acme/administration/agents/records/{kind}/rec-1/history"),
                format!("/holdings/acme/administration/agents/records/{kind}/rec-1/Overview"),
                format!("/holdings/acme/administration/agents/records/{kind}/rec-1/ overview"),
                format!("/holdings/acme/administration/agents/records/{kind}/rec-1/"),
                format!("/holdings/acme/administration/agents/records/{kind}/"),
                format!("/holdings/acme/administration/agents/records/{kind}"),
                format!("/holdings/acme/administration/agents/records/{kind}/has space/overview"),
                format!("/holdings/acme/administration/agents/records/{kind}/rec-1/overview/extra"),
                format!("/holdings//administration/agents/records/{kind}/rec-1/overview"),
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
        for raw in [
            "/holdings/other/administration/agents/records/agent_session/rec-1/overview",
            "/holdings/ACME/administration/agents/records/agent_session/rec-1/overview",
            "/holdings/other/administration/agents/records/agent_session/rec-1/history",
            "/holdings/acme/administration/agents/records/agent_session/rec-1/",
            "/holdings/acme/administration/agents/records/agent_session/",
            "/holdings/acme/administration/agents/records/agent_session",
            "/holdings/acme/administration/agents/records/agent_session/has space/overview",
            "/holdings/acme/administration/agents/records/agent_session/rec-1/overview/extra",
            "/holdings//administration/agents/records/agent_session/rec-1/overview",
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
                    "/holdings/acme/administration/agents/records/agent_session/rec-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "agent_session empty slug"
        );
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
    fn holding_brand_draft_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/brand/records/brand_draft/b-1/overview",
            "/holdings/acme/administration/brand/records/brand_draft/b-1/overview?tab=events",
            "/holdings/acme/administration/brand/records/brand_draft/b-1",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("brand_draft".to_owned(), "b-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/brand_draft/b-1".to_owned())),
            super::Entry::Link("brand_draft".to_owned(), "b-1".to_owned()),
            "brand_draft main route"
        );
    }

    #[test]
    fn holding_brand_draft_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/brand/records/brand_draft/b-1/overview",
            "/holdings/ACME/administration/brand/records/brand_draft/b-1/overview",
            "/holdings/acme/administration/brand/records/brand_draft/b-1/history",
            "/holdings/acme/administration/brand/records/brand_draft/b-1/Overview",
            "/holdings/acme/administration/brand/records/brand_draft/b-1/ overview",
            "/holdings/acme/administration/brand/records/brand_draft/b-1/",
            "/holdings/acme/administration/brand/records/brand_draft/",
            "/holdings/acme/administration/brand/records/brand_draft",
            "/holdings/acme/administration/brand/records/brand_draft/has space/overview",
            "/holdings/acme/administration/brand/records/brand_draft/b-1/overview/extra",
            "/holdings//administration/brand/records/brand_draft/b-1/overview",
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
                    "/holdings/acme/administration/brand/records/brand_draft/b-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_cost_payment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/bc-1/overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/bc-1/overview?tab=events",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_cost".to_owned(), "bc-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/billing_cost/bc-1".to_owned())),
            super::Entry::Link("billing_cost".to_owned(), "bc-1".to_owned()),
            "billing_cost main route"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/erpx-management/billing/payment".to_owned())
            ),
            super::Entry::Billing,
            "payment list"
        );
    }

    #[test]
    fn holding_billing_cost_payment_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/billing/payment/records/billing_cost/bc-1/overview",
            "/holdings/ACME/erpx-management/billing/payment/records/billing_cost/bc-1/overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/bc-1/history",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/bc-1/Overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/bc-1/ overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/bc-1/",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/bc-1",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/has space/overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_cost/bc-1/overview/extra",
            "/holdings//erpx-management/billing/payment/records/billing_cost/bc-1/overview",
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
                    "/holdings/acme/erpx-management/billing/payment/records/billing_cost/bc-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_cost_history_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/history/records/billing_cost/bc-1/overview",
            "/holdings/acme/erpx-management/billing/history/records/billing_cost/bc-1/overview?tab=events",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_cost".to_owned(), "bc-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/erpx-management/billing/history".to_owned())
            ),
            super::Entry::Nav,
            "history list"
        );
    }

    #[test]
    fn holding_billing_cost_history_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/billing/history/records/billing_cost/bc-1/overview",
            "/holdings/acme/erpx-management/billing/history/records/billing_cost/bc-1/history",
            "/holdings/acme/erpx-management/billing/history/records/billing_cost/bc-1/Overview",
            "/holdings/acme/erpx-management/billing/history/records/billing_cost/bc-1",
            "/holdings/acme/erpx-management/billing/history/records/billing_cost/has space/overview",
            "/holdings/acme/erpx-management/billing/history/records/billing_cost/bc-1/overview/extra",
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
                    "/holdings/acme/erpx-management/billing/history/records/billing_cost/bc-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_statement_invoices_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/bs-1/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/bs-1/overview?tab=events",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_statement".to_owned(), "bs-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/billing_statement/bs-1".to_owned())),
            super::Entry::Link("billing_statement".to_owned(), "bs-1".to_owned()),
            "billing_statement main route"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/erpx-management/billing/invoices".to_owned())
            ),
            super::Entry::Nav,
            "invoices list"
        );
    }

    #[test]
    fn holding_billing_statement_invoices_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/billing/invoices/records/billing_statement/bs-1/overview",
            "/holdings/ACME/erpx-management/billing/invoices/records/billing_statement/bs-1/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/bs-1/history",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/bs-1/Overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/bs-1/ overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/bs-1/",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/bs-1",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/has space/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/bs-1/overview/extra",
            "/holdings//erpx-management/billing/invoices/records/billing_statement/bs-1/overview",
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
                    "/holdings/acme/erpx-management/billing/invoices/records/billing_statement/bs-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_statement_target_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1/overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1/overview?tab=events",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_statement".to_owned(), "bs-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/erpx-management/billing/target".to_owned())
            ),
            super::Entry::Nav,
            "target list"
        );
    }

    #[test]
    fn holding_billing_statement_target_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/billing/target/records/billing_statement/bs-1/overview",
            "/holdings/ACME/erpx-management/billing/target/records/billing_statement/bs-1/overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1/history",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1/Overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1/ overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1/",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/has space/overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1/overview/extra",
            "/holdings//erpx-management/billing/target/records/billing_statement/bs-1/overview",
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
                    "/holdings/acme/erpx-management/billing/target/records/billing_statement/bs-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_statement_plans_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1/overview",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1/overview?tab=events",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_statement".to_owned(), "bs-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/erpx-management/billing/plans".to_owned())
            ),
            super::Entry::Nav,
            "plans list"
        );
    }

    #[test]
    fn holding_billing_statement_plans_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/billing/plans/records/billing_statement/bs-1/overview",
            "/holdings/ACME/erpx-management/billing/plans/records/billing_statement/bs-1/overview",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1/history",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1/Overview",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1/ overview",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1/",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/has space/overview",
            "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1/overview/extra",
            "/holdings//erpx-management/billing/plans/records/billing_statement/bs-1/overview",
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
                    "/holdings/acme/erpx-management/billing/plans/records/billing_statement/bs-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_payment_list_opens_workspace_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/payment",
            "/holdings/acme/erpx-management/billing/payment?tab=events",
            "/holdings/acme/erpx-management/billing/payment#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Billing,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/billing/payment",
            "/holdings/ACME/erpx-management/billing/payment",
            "/holdings/acme/erpx-management/billing/payment/",
            "/holdings/acme/erpx-management/billing/payment/extra",
            "/holdings//erpx-management/billing/payment",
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
                Some("/holdings/acme/erpx-management/billing/payment".to_owned())
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_cost_target_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/target/records/billing_cost/bc-1/overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_cost/bc-1/overview?tab=events",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_cost".to_owned(), "bc-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/billing/target/records/billing_cost/bc-1/overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_cost/bc-1/history",
            "/holdings/acme/erpx-management/billing/target/records/billing_cost/bc-1",
            "/holdings/acme/erpx-management/billing/target/records/billing_cost/has space/overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_cost/bc-1/overview/extra",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_billing_source_invoices_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/invoices/records/billing_source/src-1/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_source/src-1/overview?tab=events",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_source".to_owned(), "src-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/billing_source/src-1".to_owned())),
            super::Entry::Link("billing_source".to_owned(), "src-1".to_owned()),
            "billing_source main route"
        );
        for raw in [
            "/holdings/other/erpx-management/billing/invoices/records/billing_source/src-1/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_source/src-1/history",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_source/src-1",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_source/src-1/",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_source/has space/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_source/src-1/overview/extra",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_billing_source_payment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/payment/records/billing_source/src-1/overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_source/src-1/overview?tab=events",
            "/holdings/acme/erpx-management/billing/payment/records/billing_source/src-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_source".to_owned(), "src-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/billing/payment/records/billing_source/src-1/overview",
            "/holdings/ACME/erpx-management/billing/payment/records/billing_source/src-1/overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_source/src-1/history",
            "/holdings/acme/erpx-management/billing/payment/records/billing_source/src-1/Overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_source/src-1",
            "/holdings/acme/erpx-management/billing/payment/records/billing_source/src-1/",
            "/holdings/acme/erpx-management/billing/payment/records/billing_source//overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_source/has space/overview",
            "/holdings/acme/erpx-management/billing/payment/records/billing_source/src-1/overview/extra",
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
                    "/holdings/acme/erpx-management/billing/payment/records/billing_source/src-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_source_overview_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1/overview",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1/overview?tab=events",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_source".to_owned(), "src-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/billing/overview/records/billing_source/src-1/overview",
            "/holdings/ACME/erpx-management/billing/overview/records/billing_source/src-1/overview",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1/history",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1/Overview",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1/ overview",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1/",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source//overview",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/has space/overview",
            "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1/overview/extra",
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
                    "/holdings/acme/erpx-management/billing/overview/records/billing_source/src-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_line_invoices_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:0/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:12/overview?tab=events",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:0/overview#top",
        ] {
            let id = raw.split("/billing_line/").nth(1).expect("id segment");
            let id = id.split(['?', '#', '/']).next().expect("id");
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_line".to_owned(), id.to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/billing/invoices/records/billing_line/inv-1:0/overview",
            "/holdings/ACME/erpx-management/billing/invoices/records/billing_line/inv-1:0/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:0/history",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:0/Overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:0",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:0/",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line//overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/:0/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:x/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:0:1/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/has space:0/overview",
            "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:0/overview/extra",
            "/holdings//erpx-management/billing/invoices/records/billing_line/inv-1:0/overview",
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
                    "/holdings/acme/erpx-management/billing/invoices/records/billing_line/inv-1:0/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_platform_provision_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/records/platform_provision/prov-1/overview",
            "/holdings/acme/erpx-management/records/platform_provision/prov-1/overview?tab=events",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("platform_provision".to_owned(), "prov-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/platform_provision/prov-1".to_owned())),
            super::Entry::Link("platform_provision".to_owned(), "prov-1".to_owned()),
            "platform_provision main route"
        );
    }

    #[test]
    fn holding_platform_provision_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/records/platform_provision/prov-1/overview",
            "/holdings/ACME/erpx-management/records/platform_provision/prov-1/overview",
            "/holdings/acme/erpx-management/records/platform_provision/prov-1/history",
            "/holdings/acme/erpx-management/records/platform_provision/prov-1/Overview",
            "/holdings/acme/erpx-management/records/platform_provision/prov-1/ overview",
            "/holdings/acme/erpx-management/records/platform_provision/prov-1/",
            "/holdings/acme/erpx-management/records/platform_provision/prov-1",
            "/holdings/acme/erpx-management/records/platform_provision/",
            "/holdings/acme/erpx-management/records/platform_provision",
            "/holdings/acme/erpx-management/records/platform_provision/has space/overview",
            "/holdings/acme/erpx-management/records/platform_provision/prov-1/overview/extra",
            "/holdings//erpx-management/records/platform_provision/prov-1/overview",
            "/admin/other/platform_provision/prov-1",
            "/admin/acme/platform_provision/",
            "/admin/acme/platform_provision/has space",
            "/admin/acme/platform_provision/prov-1/extra",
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
                    "/holdings/acme/erpx-management/records/platform_provision/prov-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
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
    fn holding_my_access_iam_group_record_opens_list_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/g-1/overview",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/g-1/overview?tab=events",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/conn-1:ext-9/overview",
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
    fn holding_my_access_iam_group_record_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/iam/my-access/records/iam_group/g-1/overview",
            "/holdings/ACME/erpx-management/iam/my-access/records/iam_group/g-1/overview",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/g-1/history",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/g-1/Overview",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/g-1/ overview",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/g-1/",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/g-1",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group//overview",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/has space/overview",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/g-1/overview/extra",
            "/holdings//erpx-management/iam/my-access/records/iam_group/g-1/overview",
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
                    "/holdings/acme/erpx-management/iam/my-access/records/iam_group/g-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn admin_choose_work_role_retains_scoped_company_next_and_notice() {
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/admin/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%2Fagents&notice=access-changed"
                        .to_owned()
                )
            ),
            super::Entry::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/administration/agents".to_owned(),
                changed: true,
            })
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/admin/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration"
                        .to_owned()
                )
            ),
            super::Entry::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/administration".to_owned(),
                changed: false,
            })
        );
        assert_eq!(
            super::entry_for(
                "erpx",
                Some(
                    "/admin/choose-work-role?companyId=co-erpx&next=%2Fholdings%2Ferpx%2Ferpx-management%2Fiam"
                        .to_owned()
                )
            ),
            super::Entry::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-erpx".to_owned(),
                next: "/holdings/erpx/erpx-management/iam".to_owned(),
                changed: false,
            })
        );
        let target = erpx_admin_product_ui::screens::admin_work_role_target(
            Some("co-acme"),
            Some("/holdings/acme/administration/agents"),
        )
        .expect("scoped target");
        assert_eq!(target.company_id, "co-acme");
        assert_eq!(target.slug, "acme");
        assert!(!target.management);
        assert_eq!(
            erpx_admin_product_ui::screens::admin_launch_path(&target),
            "/admin/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%2Fagents"
        );
        assert_eq!(
            erpx_admin_product_ui::screens::admin_work_role_target(
                Some("co-acme"),
                Some("/holdings/acme/finance/home")
            ),
            None
        );
    }

    #[test]
    fn admin_target_ok_strips_branch_and_department_scope() {
        for next in [
            "/holdings/acme/administration",
            "/holdings/acme/administration/agents",
            "/holdings/acme/branches/main/administration",
            "/holdings/acme/branches/main/departments/ops/administration/agents",
            "/holdings/acme/departments/ops/administration",
        ] {
            assert!(super::admin_target_ok("acme", next), "{next}");
        }
        assert!(super::admin_target_ok(
            "erpx",
            "/holdings/erpx/erpx-management/iam"
        ));
        for next in [
            "/holdings/acme/branches/main/erpx-management",
            "/holdings/acme/departments/ops/erpx-management",
            "/holdings/acme/branches/administration",
            "/holdings/acme/branches//administration",
            "/holdings/acme/branches/main/departments/administration",
            "/holdings/acme/branches/main/finance/home",
            "/holdings/other/administration",
            "/holdings/acme/finance/home",
        ] {
            assert!(!super::admin_target_ok("acme", next), "{next}");
        }
        assert!(!super::admin_target_ok(
            "erpx",
            "/holdings/erpx/branches/main/erpx-management/iam"
        ));
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/admin/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fadministration%2Fagents"
                        .to_owned()
                )
            ),
            super::Entry::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/branches/main/administration/agents".to_owned(),
                changed: false,
            })
        );
    }

    #[test]
    fn sign_in_next_accepts_admin_paths_and_rejects_auth_or_credential_paths() {
        assert!(super::sign_in_next_ok("/"));
        assert!(super::sign_in_next_ok(
            "/admin/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%2Fagents"
        ));
        assert!(super::sign_in_next_ok(
            "/admin/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%2Fagents"
        ));
        for rejected in [
            "/sso/start?next=/admin",
            "/login?next=/admin",
            "/api/auth/sign-in",
            "/product-entry",
            "/%6cogin",
            "//evil.example/admin",
            "https://evil.example/admin",
            "/admin?code=secret",
            "/admin?next=/admin&token=secret",
            "/admin?%63ode=secret",
            "/admin has space",
        ] {
            assert!(!super::sign_in_next_ok(rejected), "{rejected}");
        }
    }

    #[test]
    fn login_alias_unwraps_next_and_marks_session_expired() {
        assert!(super::login_path(Some("/login")));
        assert!(super::login_path(Some("/login?reason=sign_in")));
        assert!(super::login_path(
            Some("/login?next=%2Fadmin%2Facme%2Fagent_session%2Fs-1#top")
        ));
        for route in ["/admin", "/login/", "/%6cogin", "/loginx"] {
            assert!(!super::login_path(Some(route)), "{route}");
        }
        assert!(!super::login_path(None));
        let signed_in = "/login?next=%2Fadmin%2Facme%2Fagent_session%2Fs-1&reason=sign_in";
        assert_eq!(
            super::login_next(Some(signed_in)).as_deref(),
            Some("/admin/acme/agent_session/s-1")
        );
        assert_eq!(super::login_expired(Some(signed_in)), Some(true));
        assert_eq!(
            super::login_next(Some("/login?next=%2Fadmin&reason=sign_in")).as_deref(),
            Some("/admin")
        );
        assert_eq!(
            super::login_next(Some("/login?next=%2Fadmin#top")).as_deref(),
            Some("/admin")
        );
        assert_eq!(
            super::login_next(Some("/login?n%65xt=%2Fadmin")).as_deref(),
            Some("/admin")
        );
        assert_eq!(
            super::login_next(Some("/login?next=%2Fadmin%23top")).as_deref(),
            Some("/admin#top")
        );
        assert_eq!(
            super::login_next(Some("/login?next=%2Fadmin%3Ftab%3Dvisits")).as_deref(),
            Some("/admin?tab=visits")
        );
        assert_eq!(
            super::login_next(Some("/admin/acme/agent_session/s-1")).as_deref(),
            Some("/admin/acme/agent_session/s-1")
        );
        assert_eq!(super::login_expired(Some("/admin?reason=sign_in")), None);
        assert_eq!(super::login_next(Some("/login")), None);
        assert_eq!(super::login_next(Some("/login?reason=sign_in")), None);
        assert_eq!(super::login_next(Some("/login?next=")), None);
        assert_eq!(super::login_next(Some("/login#next=%2Fadmin")), None);
        assert_eq!(
            super::login_next(Some("/login?next=%2Fadmin&next=%2Flogin")),
            None
        );
        assert_eq!(
            super::login_expired(Some("/login?reason=sign_in&reason=other&next=%2Fadmin")),
            None
        );
        assert_eq!(super::login_expired(Some("/login?reason=other")), None);
        assert_eq!(super::login_expired(Some("/login")), None);
        assert_eq!(super::login_next(None), None);
        assert_eq!(super::login_expired(None), None);
        let kept =
            super::login_next(Some("/login?next=%2Fadmin%2Facme%2Fagent_session%2Fs-1"))
                .expect("unwrapped");
        assert!(super::sign_in_next_ok(&kept));
        for raw in [
            "/login?next=https%3A%2F%2Fevil.example%2Flogin",
            "/login?next=%2Flogin%3Fnext%3D%252Fadmin",
            "/login?next=%2Fsso%2Fstart%3Fnext%3D%252Fadmin",
            "/login?next=%2Fadmin%3Fcode%3Dsecret",
        ] {
            let unwrapped = super::login_next(Some(raw)).expect("unwrapped");
            assert!(!super::sign_in_next_ok(&unwrapped), "{raw}");
        }
    }

    #[test]
    fn admin_login_and_product_entry_aliases_fail_closed_on_suffixes() {
        assert_eq!(
            super::entry_for("acme", Some("/product-entry".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for("acme", Some("/product-entry?product=admin".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for("acme", Some("/dom/product-entry".to_owned())),
            super::Entry::Nav
        );
        assert_eq!(
            super::entry_for("acme", Some("/blitz/product-entry?product=admin".to_owned())),
            super::Entry::Nav
        );
        assert!(super::login_path(Some("/login")));
        assert_eq!(
            super::entry_for("acme", Some("/login".to_owned())),
            super::Entry::Unavailable
        );
        for raw in [
            "/login/",
            "/login/extra",
            "/product-entry/",
            "/product-entry/extra",
            "/product-entry/extra?next=/admin",
            "/dom/product-entry/",
            "/dom/product-entry/extra?product=admin",
            "/blitz/product-entry/",
            "/blitz/product-entry/extra",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
            assert_eq!(
                super::entry_for("", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/provider".to_owned())),
            super::Entry::Nav
        );
    }

    #[test]
    fn role_choice_mount_gates_foreign_company_and_login_alias_before_views() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let bound = mount
            .find("let bound_company = context.company().to_owned();")
            .expect("bound company");
        let role_port = mount.find("HttpRolePort::new").expect("role port");
        let login_at = mount
            .find("if login_path(raw.as_deref())")
            .expect("login alias");
        let role_at = mount
            .find("if let Entry::RoleChoice(role) = &entry")
            .expect("role choice");
        let guard_at = mount
            .find("if role.company != bound_company")
            .expect("foreign company guard");
        assert!(bound < role_port);
        assert!(login_at < role_port);
        assert!(role_at < guard_at);
        assert!(source.contains("session_expired: expired,"));
        assert!(source.contains("fn login_next(raw: Option<&str>)"));
        assert!(source.contains("fn login_expired(raw: Option<&str>)"));
    }

    #[test]
    fn admin_choose_work_role_fails_closed_on_foreign_or_non_admin_target() {
        for (slug, raw) in [
            (
                "acme",
                "/admin/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fadministration%2Fagents",
            ),
            (
                "acme",
                "/admin/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome",
            ),
            (
                "acme",
                "/admin/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Ferpx-management%2Fiam",
            ),
            ("acme", "/admin/choose-work-role"),
            (
                "acme",
                "/admin/choose-work-role?next=%2Fholdings%2Facme%2Fadministration%2Fagents",
            ),
            (
                "acme",
                "/admin/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%2Fagents%3FcompanyId%3Devil",
            ),
            (
                "acme",
                "/admin/choose-work-role/?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%2Fagents",
            ),
        ] {
            assert_eq!(
                super::entry_for(slug, Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "",
                Some(
                    "/admin/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%2Fagents"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn admin_launch_entry_retains_scoped_next_and_fails_closed() {
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/admin/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fadministration%2Fagents"
                        .to_owned()
                )
            ),
            super::Entry::Launch(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/branches/main/administration/agents".to_owned(),
                changed: false,
            })
        );
        assert_eq!(
            super::entry_for(
                "erpx",
                Some(
                    "/admin/launch?companyId=co-erpx&next=%2Fholdings%2Ferpx%2Ferpx-management%2Fiam&notice=access-changed"
                        .to_owned()
                )
            ),
            super::Entry::Launch(crate::role_choice::RoleEntry {
                company: "co-erpx".to_owned(),
                next: "/holdings/erpx/erpx-management/iam".to_owned(),
                changed: true,
            })
        );
        for (slug, raw) in [
            ("acme", "/admin/launch"),
            (
                "acme",
                "/admin/launch?next=%2Fholdings%2Facme%2Fadministration",
            ),
            (
                "acme",
                "/admin/launch?companyId=co-acme",
            ),
            (
                "acme",
                "/admin/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fadministration",
            ),
            (
                "acme",
                "/admin/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome",
            ),
            (
                "acme",
                "/admin/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ferpx-management%2Fiam",
            ),
            (
                "erpx",
                "/admin/launch?companyId=co-erpx&next=%2Fholdings%2Ferpx%2Fbranches%2Fmain%2Ferpx-management%2Fiam",
            ),
            (
                "acme",
                "/admin/launch/?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration",
            ),
            (
                "acme",
                "/admin/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%3Ftoken%3Dsecret",
            ),
            (
                "acme",
                "/admin/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%2Flaunch",
            ),
        ] {
            assert_eq!(
                super::entry_for(slug, Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "",
                Some(
                    "/admin/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn admin_launch_ready_only_for_current_selection_without_access_change() {
        let target = erpx_admin_product_ui::screens::admin_work_role_target(
            Some("co-acme"),
            Some("/holdings/acme/administration/agents"),
        )
        .expect("target");
        let option = crate::role_choice::RoleOption {
            id: "as-1".to_owned(),
            version: 2,
            label: "Manager".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        let current = crate::role_choice::RoleList {
            options: vec![option.clone()],
            revision: 7,
            selected: Some("as-1".to_owned()),
            selected_version: 2,
            valid: true,
            company: "co-acme".to_owned(),
        };
        assert!(super::launch_ready(&Ok(current.clone()), &target, false));
        assert!(!super::launch_ready(&Ok(current.clone()), &target, true));
        let unselected = crate::role_choice::RoleList {
            selected: None,
            selected_version: 0,
            ..current.clone()
        };
        assert!(!super::launch_ready(&Ok(unselected), &target, false));
        let revoked = crate::role_choice::RoleList {
            valid: false,
            ..current.clone()
        };
        assert!(!super::launch_ready(&Ok(revoked), &target, false));
        let foreign = crate::role_choice::RoleList {
            company: "co-other".to_owned(),
            ..current
        };
        assert!(!super::launch_ready(&Ok(foreign), &target, false));
        assert!(!super::launch_ready(
            &Err(crate::role_choice::RoleError::Unauthenticated(
                "expired".to_owned()
            )),
            &target,
            false
        ));
        assert!(!super::launch_ready(
            &Err(crate::role_choice::RoleError::Http {
                status: 403,
                code: "FORBIDDEN".to_owned(),
                message: "no".to_owned(),
            }),
            &target,
            false
        ));
    }

    #[test]
    fn admin_launch_mount_guards_company_before_navigation() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let launch_at = mount
            .find("if let Entry::Launch(role) = &entry")
            .expect("launch dispatch");
        let tail = &mount[launch_at..];
        let guard_at = tail
            .find("if role.company != bound_company")
            .expect("foreign company guard");
        let view_at = tail.find("AdminLaunchView").expect("launch view");
        let gate_at = mount.find("Gate::Open").expect("gate");
        assert!(gate_at < launch_at);
        assert!(guard_at < view_at);
        assert!(source.contains("fn AdminLaunchView"));
        assert!(source.contains("go(&target_effect.target)"));
        assert!(source.contains("fn launch_ready("));
    }

    #[test]
    fn admin_work_role_binding_maps_current_denied_signin_and_failures() {
        use erpx_admin_product_ui::screens::{AdminWorkRoleStep, admin_work_role_step};

        let target = erpx_admin_product_ui::screens::admin_work_role_target(
            Some("co-acme"),
            Some("/holdings/acme/administration/agents"),
        )
        .expect("target");
        let option = crate::role_choice::RoleOption {
            id: "as-1".to_owned(),
            version: 2,
            label: "Manager".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        let current = crate::role_choice::RoleList {
            options: vec![option.clone()],
            revision: 7,
            selected: Some("as-1".to_owned()),
            selected_version: 2,
            valid: true,
            company: "co-acme".to_owned(),
        };
        let mapped = super::work_role_result(&Ok(current), &target).expect("mapped");
        assert_eq!(mapped.revision, 7);
        assert!(mapped.current_target);
        assert_eq!(mapped.options.len(), 1);
        assert_eq!(mapped.options[0].assignment_id, "as-1");
        assert_eq!(mapped.options[0].assignment_version, 2);
        assert!(matches!(
            admin_work_role_step(&target, &Ok(mapped.clone()), false),
            AdminWorkRoleStep::Launch(path)
                if path == "/admin/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fadministration%2Fagents"
        ));
        assert!(matches!(
            admin_work_role_step(&target, &Ok(mapped), true),
            AdminWorkRoleStep::Choices(_)
        ));
        let revoked = crate::role_choice::RoleList {
            options: vec![option.clone()],
            revision: 7,
            selected: None,
            selected_version: 0,
            valid: false,
            company: "co-acme".to_owned(),
        };
        let mapped =
            super::work_role_result(&Ok(revoked.clone()), &target).expect("revoked choices");
        assert_eq!(mapped.options.len(), 1);
        assert!(!mapped.current_target);
        assert!(matches!(
            admin_work_role_step(&target, &Ok(mapped), false),
            AdminWorkRoleStep::Choices(_)
        ));
        assert!(!super::launch_ready(&Ok(revoked.clone()), &target, false));
        let stale_revoked = crate::role_choice::RoleList {
            selected: Some("as-1".to_owned()),
            selected_version: 2,
            ..revoked
        };
        let mapped =
            super::work_role_result(&Ok(stale_revoked.clone()), &target).expect("stale revoked choices");
        assert_eq!(mapped.options.len(), 1);
        assert!(!mapped.current_target);
        assert!(matches!(
            admin_work_role_step(&target, &Ok(mapped), false),
            AdminWorkRoleStep::Choices(_)
        ));
        assert!(!super::launch_ready(&Ok(stale_revoked), &target, false));
        let foreign = crate::role_choice::RoleList {
            options: vec![option],
            revision: 7,
            selected: None,
            selected_version: 0,
            valid: true,
            company: "co-other".to_owned(),
        };
        let mapped = super::work_role_result(&Ok(foreign), &target);
        assert!(matches!(
            mapped,
            Err(erpx_admin_product_ui::AdminError::Forbidden)
        ));
        assert!(matches!(
            admin_work_role_step(&target, &mapped, false),
            AdminWorkRoleStep::Denied
        ));
        let signin = super::work_role_result(
            &Err(crate::role_choice::RoleError::Unauthenticated(
                "expired".to_owned(),
            )),
            &target,
        );
        assert!(matches!(
            admin_work_role_step(&target, &signin, false),
            AdminWorkRoleStep::SignIn
        ));
        for error in [
            crate::role_choice::RoleError::Http {
                status: 403,
                code: "FORBIDDEN".to_owned(),
                message: "no".to_owned(),
            },
            crate::role_choice::RoleError::Http {
                status: 404,
                code: "NOT_FOUND".to_owned(),
                message: "no".to_owned(),
            },
        ] {
            let mapped = super::work_role_result(&Err(error), &target);
            assert!(matches!(
                admin_work_role_step(&target, &mapped, false),
                AdminWorkRoleStep::Denied
            ));
        }
        let failed = super::work_role_result(
            &Err(crate::role_choice::RoleError::Http {
                status: 500,
                code: "BROKEN".to_owned(),
                message: "down".to_owned(),
            }),
            &target,
        );
        assert!(matches!(
            admin_work_role_step(&target, &failed, false),
            AdminWorkRoleStep::Fail(_)
        ));
        let conflict = super::work_role_result(
            &Err(crate::role_choice::RoleError::Conflict("stale".to_owned())),
            &target,
        );
        assert!(matches!(
            conflict,
            Err(erpx_admin_product_ui::AdminError::Conflict(message)) if message == "stale"
        ));
    }

    #[test]
    fn admin_work_role_binding_filters_by_target_scope_and_requires_selected() {
        let target = erpx_admin_product_ui::screens::AdminWorkRoleTarget {
            company_id: "co-acme".to_owned(),
            target: "/holdings/acme/branches/main/administration/agents".to_owned(),
            slug: "acme".to_owned(),
            management: false,
        };
        let scoped = |id: &str, version: i64, href: &str| crate::role_choice::RoleOption {
            id: id.to_owned(),
            version,
            label: id.to_owned(),
            href: href.to_owned(),
        };
        let options = vec![
            scoped("holding-1", 1, "/holdings/acme/home"),
            scoped("branch-main", 2, "/holdings/acme/branches/main/home"),
            scoped(
                "branch-other",
                3,
                "/holdings/acme/branches/other/home",
            ),
            scoped("dept-ops", 4, "/holdings/acme/departments/ops/home"),
        ];
        let list = |selected: &str, version: i64| crate::role_choice::RoleList {
            options: options.clone(),
            revision: 9,
            selected: Some(selected.to_owned()),
            selected_version: version,
            valid: true,
            company: "co-acme".to_owned(),
        };
        let mapped = super::work_role_result(&Ok(list("branch-other", 3)), &target)
            .expect("scoped choices");
        let ids: Vec<&str> = mapped
            .options
            .iter()
            .map(|option| option.assignment_id.as_str())
            .collect();
        assert_eq!(ids, ["holding-1", "branch-main"]);
        assert!(!mapped.current_target);
        assert!(
            super::work_role_result(&Ok(list("branch-main", 2)), &target)
                .expect("scoped choices")
                .current_target
        );
        let dept_only = crate::role_choice::RoleList {
            options: vec![scoped(
                "dept-ops",
                4,
                "/holdings/acme/departments/ops/home",
            )],
            revision: 9,
            selected: Some("dept-ops".to_owned()),
            selected_version: 4,
            valid: true,
            company: "co-acme".to_owned(),
        };
        assert!(matches!(
            super::work_role_result(&Ok(dept_only), &target),
            Err(erpx_admin_product_ui::AdminError::Forbidden)
        ));
        let branch_dept_target = erpx_admin_product_ui::screens::AdminWorkRoleTarget {
            company_id: "co-acme".to_owned(),
            target: "/holdings/acme/branches/main/departments/ops/administration/agents"
                .to_owned(),
            slug: "acme".to_owned(),
            management: false,
        };
        let cross = crate::role_choice::RoleList {
            options: vec![
                scoped(
                    "cross-branch-dept",
                    5,
                    "/holdings/acme/branches/other/departments/ops/home",
                ),
                scoped(
                    "same-branch-dept",
                    6,
                    "/holdings/acme/branches/main/departments/ops/home",
                ),
            ],
            revision: 9,
            selected: Some("cross-branch-dept".to_owned()),
            selected_version: 5,
            valid: true,
            company: "co-acme".to_owned(),
        };
        let mapped = super::work_role_result(&Ok(cross), &branch_dept_target)
            .expect("branch dept choices");
        let ids: Vec<&str> = mapped
            .options
            .iter()
            .map(|option| option.assignment_id.as_str())
            .collect();
        assert_eq!(ids, ["same-branch-dept"]);
        assert!(!mapped.current_target);
        let cross_only = crate::role_choice::RoleList {
            options: vec![scoped(
                "cross-branch-dept",
                5,
                "/holdings/acme/branches/other/departments/ops/home",
            )],
            revision: 9,
            selected: Some("cross-branch-dept".to_owned()),
            selected_version: 5,
            valid: true,
            company: "co-acme".to_owned(),
        };
        assert!(matches!(
            super::work_role_result(&Ok(cross_only), &branch_dept_target),
            Err(erpx_admin_product_ui::AdminError::Forbidden)
        ));
    }

    #[test]
    fn admin_work_role_binding_accepts_oasis_demo_legacy_hrefs() {
        let target = erpx_admin_product_ui::screens::AdminWorkRoleTarget {
            company_id: "co-oasis".to_owned(),
            target: "/holdings/oasis-demo/branches/main/departments/ops/administration/agents"
                .to_owned(),
            slug: "oasis-demo".to_owned(),
            management: false,
        };
        let scoped = |id: &str, version: i64, href: &str| crate::role_choice::RoleOption {
            id: id.to_owned(),
            version,
            label: id.to_owned(),
            href: href.to_owned(),
        };
        let options = vec![
            scoped("holding-1", 1, "/sales"),
            scoped("branch-main", 2, "/main/sales"),
            scoped("branch-other", 3, "/other/sales"),
            scoped("dept-ops", 4, "/departments/ops/sales"),
            scoped("branch-dept", 5, "/main/ops/sales"),
            scoped("cross-branch-dept", 6, "/other/ops/sales"),
            scoped("dept-other", 7, "/departments/other/sales"),
        ];
        let list = |selected: &str, version: i64| crate::role_choice::RoleList {
            options: options.clone(),
            revision: 9,
            selected: Some(selected.to_owned()),
            selected_version: version,
            valid: true,
            company: "co-oasis".to_owned(),
        };
        let mapped = super::work_role_result(&Ok(list("cross-branch-dept", 6)), &target)
            .expect("legacy choices");
        let ids: Vec<&str> = mapped
            .options
            .iter()
            .map(|option| option.assignment_id.as_str())
            .collect();
        assert_eq!(ids, ["holding-1", "branch-main", "dept-ops", "branch-dept"]);
        assert!(!mapped.current_target);
        assert!(
            super::work_role_result(&Ok(list("branch-dept", 5)), &target)
                .expect("legacy choices")
                .current_target
        );
        for href in [
            "/main//sales",
            "/main/ops/extra/sales",
            "/departments//sales",
            "/../sales",
            "/main/ops",
            "/sales/",
        ] {
            let bad = crate::role_choice::RoleList {
                options: vec![scoped("bad-1", 1, href)],
                revision: 9,
                selected: Some("bad-1".to_owned()),
                selected_version: 1,
                valid: true,
                company: "co-oasis".to_owned(),
            };
            assert!(matches!(
                super::work_role_result(&Ok(bad), &target),
                Err(erpx_admin_product_ui::AdminError::Forbidden)
            ), "{href}");
        }
        let foreign_target = erpx_admin_product_ui::screens::AdminWorkRoleTarget {
            company_id: "co-acme".to_owned(),
            target: "/holdings/acme/branches/main/departments/ops/administration/agents"
                .to_owned(),
            slug: "acme".to_owned(),
            management: false,
        };
        let legacy = crate::role_choice::RoleList {
            options: vec![scoped("branch-main", 2, "/main/sales")],
            revision: 9,
            selected: Some("branch-main".to_owned()),
            selected_version: 2,
            valid: true,
            company: "co-acme".to_owned(),
        };
        assert!(matches!(
            super::work_role_result(&Ok(legacy), &foreign_target),
            Err(erpx_admin_product_ui::AdminError::Forbidden)
        ));
    }

    #[test]
    fn holding_governance_agents_list_opens_governance_and_never_falls_to_nav_for_foreign_slug() {
        for raw in [
            "/holdings/acme/administration/agents",
            "/holdings/acme/administration/agents?tab=pools",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Governance,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/administration/agents",
            "/holdings/other/administration/agents?tab=pools",
            "/holdings/other/administration/ai",
            "/holdings/other/administration/approvals/history",
            "/holdings/acme/administration/agents/",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/holdings/other/erpx-management".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for(
                "",
                Some("/holdings/acme/administration/agents".to_owned())
            ),
            super::Entry::Unavailable
        );
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("GovernanceWorkspaceScreen(port, slug)"));
        assert!(mount.contains("AdminWorkRoleView { port: RoleWrap(role_port), target, changed: role.changed }"));
        assert_eq!(mount.matches("HttpRolePort::new").count(), 1);
        assert!(source.contains("screens::AdminWorkRoleScreen"));
        assert!(source.contains("screens::admin_work_role_target"));
        assert!(source.contains("screens::GovernanceWorkspaceScreen"));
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
        let view = mount.find("AdminRoot").expect("view");
        assert!(tick < boot && boot < gate_at);
        assert!(gate_at < port && port < entry_at && entry_at < view);
        assert!(mount.contains("Entry::Unavailable"));
        assert!(mount.contains("Record link unavailable"));
        assert!(mount.contains("AdminRoot(port, slug, detail_kind, detail_id)"));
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
        assert_eq!(mount.matches("HttpAdminPort::new").count(), 6);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert_eq!(mount.matches("Arc::new(platform_http)").count(), 5);
        assert_eq!(mount.matches(".with_context(context)").count(), 1);
        assert_eq!(
            mount.matches("let platform_key = port_key(\n            &stand.base,\n            &stand.slug,\n            &stand.headers,\n            None,\n            held_user.as_deref(),\n        );").count(),
            5
        );
        assert_eq!(mount.matches("stored == platform_key").count(), 5);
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
        let signin_at = mount.find("return sign_in_required(raw);").expect("sign in view");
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
            .find("CommercialPackagesScreen(platform_port, slug)")
            .expect("screen");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < provider_at && provider_at < screen_at && screen_at < view);
        let branch = &mount[provider_at..screen_at];
        assert!(branch.contains("HttpAdminPort::new"), "{branch}");
        assert!(branch.contains(".with_context_user(user_id)"), "{branch}");
        assert!(!branch.contains(".with_context(context)"), "{branch}");
        assert!(!branch.contains("CommercialPackagesScreen(port, slug)"), "{branch}");
        assert!(branch.contains("let platform_key = port_key("), "{branch}");
        assert!(branch.contains("held_user.as_deref()"), "{branch}");
        assert!(branch.contains("current.3.clone()"), "{branch}");
        assert!(branch.contains("stored == platform_key"), "{branch}");
        assert!(branch.contains("port_memo.set(("), "{branch}");
        assert!(branch.contains("scope_key(&slug, &platform_port)"), "{branch}");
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
    fn holding_directory_work_link_opens_directory_work_with_validated_connection() {
        for raw in [
            "/holdings/acme/administration/technology/directory/work",
            "/holdings/acme/administration/technology/directory/work?object=ou-1",
            "/holdings/acme/administration/technology/directory/work?connection=",
            "/holdings/acme/administration/technology/directory/work?connection=%20%20",
            "/holdings/acme/administration/technology/directory/work?connection=has%20space",
            "/holdings/acme/administration/technology/directory/work?connection=c%2F1",
            "/holdings/acme/administration/technology/directory/work?connection=c-1&connection=c-2",
            "/holdings/acme/administration/technology/directory/work#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::DirectoryWork(None),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/directory/work?connection=c-1",
            "/holdings/acme/administration/technology/directory/work?object=ou-1&connection=c-1",
            "/holdings/acme/administration/technology/directory/work?connection=%20c-1%20",
            "/holdings/acme/administration/technology/directory/work?connection=c-1#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::DirectoryWork(Some("c-1".to_owned())),
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_directory_work_link_fails_closed_on_wrong_holding_scope_or_section() {
        for raw in [
            "/holdings/other/administration/technology/directory/work",
            "/holdings/ACME/administration/technology/directory/work",
            "/holdings/acme/administration/technology/directory/work/",
            "/holdings/acme/administration/technology/directory/work/extra",
            "/holdings/acme/branches/b1/administration/technology/directory/work",
            "/holdings/acme/departments/d1/administration/technology/directory/work",
            "/holdings/acme/branches/b1/departments/d1/administration/technology/directory/work",
            "/holdings/other/branches/b1/administration/technology/directory/work",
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
                Some("/holdings/acme/administration/technology/directory/work".to_owned())
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn standalone_mount_dispatches_directory_work_to_directory_work_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::DirectoryWorkScreen"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let directory_at = mount
            .find("Entry::DirectoryObjects")
            .expect("objects branch");
        let work_at = mount.find("Entry::DirectoryWork").expect("work branch");
        let screen_at = mount
            .find("DirectoryWorkScreen(port, slug, connection_id.clone())")
            .expect("screen");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(gate_at < entry_at && entry_at < directory_at);
        assert!(directory_at < work_at && work_at < screen_at && screen_at < view);
    }

    #[test]
    fn holding_directory_connections_iam_assignment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1/overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1/overview?tab=events",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/erpx-management/iam/connections/records/iam_assignment/asg-1/overview".to_owned())
            ),
            super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
            "distinct erpx-management context opens its own typed record"
        );
    }

    #[test]
    fn holding_directory_connections_iam_assignment_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/directory/connections/records/iam_assignment/asg-1/overview",
            "/holdings/ACME/administration/technology/directory/connections/records/iam_assignment/asg-1/overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1/history",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1/Overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1/",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment//overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/has space/overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1/overview/extra",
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
                    "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn holding_directory_connections_iam_group_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview?tab=events",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview#top",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1%3Aext-9/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/g-1/overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/directory/connections".to_owned())
            ),
            super::Entry::Nav,
            "connections list unchanged"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/directory/connections/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
            "iam_assignment sibling opens typed record"
        );
    }

    #[test]
    fn holding_directory_connections_iam_group_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview",
            "/holdings/ACME/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/history",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/Overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/ overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group//overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/has space/overview",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview/extra",
            "/holdings//administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/branches/b1/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/departments/d1/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/branches/b1/departments/d1/administration/technology/directory/connections/records/iam_group/conn-1%3Aext-9/overview",
            "/holdings/acme/branches/b1/departments/d1/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview",
            "/holdings/other/branches/b1/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview",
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
                    "/holdings/acme/administration/technology/directory/connections/records/iam_group/conn-1:ext-9/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_directory_connections_and_mappings_link_open_list_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/directory/connections",
            "/holdings/acme/administration/technology/directory/connections?tab=directory",
            "/holdings/acme/administration/technology/directory/connections#top",
            "/holdings/acme/administration/technology/directory/mappings",
            "/holdings/acme/administration/technology/directory/mappings?connection=c-1&object=ou-1",
            "/holdings/acme/administration/technology/directory/mappings#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/erpx-management/iam/connections".to_owned())
            ),
            super::Entry::Nav,
            "distinct erpx-management context unchanged"
        );
    }

    #[test]
    fn holding_directory_link_fails_closed_on_branch_or_department_scope() {
        for raw in [
            "/holdings/acme/branches/b1/administration/technology/directory/objects",
            "/holdings/acme/departments/d1/administration/technology/directory/objects",
            "/holdings/acme/branches/b1/departments/d1/administration/technology/directory/objects",
            "/holdings/acme/branches/b1/administration/technology/directory/connections",
            "/holdings/acme/departments/d1/administration/technology/directory/connections",
            "/holdings/acme/branches/b1/departments/d1/administration/technology/directory/connections",
            "/holdings/acme/branches/b1/administration/technology/directory/connections/records/iam_assignment/asg-1/overview",
            "/holdings/acme/branches/b1/administration/technology/directory/mappings",
            "/holdings/acme/departments/d1/administration/technology/directory/mappings",
            "/holdings/acme/branches/b1/departments/d1/administration/technology/directory/mappings",
            "/holdings/other/branches/b1/administration/technology/directory/objects",
            "/holdings/other/administration/technology/directory/connections",
            "/holdings/other/administration/technology/directory/mappings",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/directory/connections",
            "/holdings/acme/administration/technology/directory/mappings",
            "/holdings/acme/branches/b1/administration/technology/directory/objects",
        ] {
            assert_eq!(
                super::entry_for("", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_directory_link_fails_closed_on_malformed_section() {
        for raw in [
            "/holdings/acme/administration/technology/directory/connections/",
            "/holdings/acme/administration/technology/directory/connections/extra",
            "/holdings/acme/administration/technology/directory/connections/foo/bar",
            "/holdings/acme/administration/technology/directory/connections/records",
            "/holdings/acme/administration/technology/directory/connections/records/iam_assignment",
            "/holdings/acme/administration/technology/directory/connections/records/iam_group/g-1/overview",
            "/holdings/acme/administration/technology/directory/mappings/",
            "/holdings/acme/administration/technology/directory/mappings/extra",
            "/holdings/acme/administration/technology/directory/mappings/records/iam_assignment/asg-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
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
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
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
        for (kind, expected) in [
            (
                "branch",
                super::Entry::Branch("rec-1".to_owned(), "policies".to_owned()),
            ),
            (
                "level",
                super::Entry::Level("rec-1".to_owned(), "policies".to_owned()),
            ),
            (
                "person",
                super::Entry::Person("rec-1".to_owned(), "policies".to_owned()),
            ),
            (
                "team",
                super::Entry::Team("rec-1".to_owned(), "policies".to_owned()),
            ),
            ("unassigned", super::Entry::Unavailable),
        ] {
            assert_eq!(
                super::entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/administration/technology/organization/{kind}/rec-1/policies"
                    ))
                ),
                expected,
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
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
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
    fn holding_organization_company_link_opens_typed_record_in_matching_holding() {
        assert!(super::kind_ok("company"));
        for (raw, section) in [
            (
                "/holdings/acme/administration/technology/organization/company/co-1",
                "policies",
            ),
            (
                "/holdings/acme/administration/technology/organization/company/co-1/policies",
                "policies",
            ),
            (
                "/holdings/acme/administration/technology/organization/company/co-1/directory",
                "directory",
            ),
            (
                "/holdings/acme/administration/technology/organization/company/co-1/delivery",
                "delivery",
            ),
            (
                "/holdings/acme/administration/technology/organization/company/co-1/directory?tab=events",
                "directory",
            ),
            (
                "/holdings/acme/administration/technology/organization/company/co-1#top",
                "policies",
            ),
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Company("co-1".to_owned(), section.to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/company/co-1".to_owned())),
            super::Entry::Link("company".to_owned(), "co-1".to_owned()),
            "company canonical route"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/organization/company".to_owned())
            ),
            super::Entry::Organization
        );
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let guard_at = mount.find("id != bound_company").expect("company guard");
        let section_at = mount
            .find("CompanyRecordSection(port, slug")
            .expect("company section screen");
        let canonical_at = mount
            .find("AdminSection(port, slug, Some(RecordKind::Company)")
            .expect("canonical company through AdminSection");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < guard_at && guard_at < section_at && section_at < view);
        assert!(entry_at < canonical_at && canonical_at < view);
        assert!(source.contains("screens::CompanyRecordSection"));
        assert!(source.contains("screens::AdminSection"));
    }

    #[test]
    fn holding_organization_company_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/organization/company/co-1",
            "/holdings/other/administration/technology/organization/company/co-1/policies",
            "/holdings/ACME/administration/technology/organization/company/co-1/policies",
            "/holdings/acme/administration/technology/organization/company/co-1/overview",
            "/holdings/acme/administration/technology/organization/company/co-1/operations",
            "/holdings/acme/administration/technology/organization/company/co-1/Policies",
            "/holdings/acme/administration/technology/organization/company/co-1/",
            "/holdings/acme/administration/technology/organization/company/",
            "/holdings/acme/administration/technology/organization/company/has space/policies",
            "/holdings/acme/administration/technology/organization/company/co-1/policies/extra",
            "/holdings//administration/technology/organization/company/co-1/policies",
            "/admin/other/company/co-1",
            "/admin/acme/company/has space",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/organization/company/co-1",
            "/holdings/acme/administration/technology/organization/company",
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
                    "/holdings/other/administration/technology/organization/company".to_owned()
                )
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn holding_organization_department_link_opens_typed_record_in_matching_holding() {
        assert!(super::kind_ok("department"));
        for (raw, section) in [
            (
                "/holdings/acme/administration/technology/organization/department/dept-1",
                "policies",
            ),
            (
                "/holdings/acme/administration/technology/organization/department/dept-1/policies",
                "policies",
            ),
            (
                "/holdings/acme/administration/technology/organization/department/dept-1/delivery",
                "operations",
            ),
            (
                "/holdings/acme/administration/technology/organization/department/dept-1/policies?tab=events",
                "policies",
            ),
            (
                "/holdings/acme/administration/technology/organization/department/dept-1#top",
                "policies",
            ),
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Department("dept-1".to_owned(), section.to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/department/dept-1".to_owned())),
            super::Entry::Link("department".to_owned(), "dept-1".to_owned()),
            "department canonical route"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/organization/department".to_owned()
                )
            ),
            super::Entry::Organization
        );
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let department_at = mount
            .find("Entry::Department(..)")
            .expect("department denied scope branch");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < department_at && department_at < view);
        assert!(mount.contains("Record link unavailable"));
    }

    #[test]
    fn holding_organization_department_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/organization/department/dept-1",
            "/holdings/other/administration/technology/organization/department/dept-1/policies",
            "/holdings/ACME/administration/technology/organization/department/dept-1/policies",
            "/holdings/acme/administration/technology/organization/department/dept-1/directory",
            "/holdings/acme/administration/technology/organization/department/dept-1/operations",
            "/holdings/acme/administration/technology/organization/department/dept-1/overview",
            "/holdings/acme/administration/technology/organization/department/dept-1/Policies",
            "/holdings/acme/administration/technology/organization/department/dept-1/",
            "/holdings/acme/administration/technology/organization/department/",
            "/holdings/acme/administration/technology/organization/department/has space/policies",
            "/holdings/acme/administration/technology/organization/department/dept-1/policies/extra",
            "/holdings//administration/technology/organization/department/dept-1/policies",
            "/admin/other/department/dept-1",
            "/admin/acme/department/has space",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/organization/department/dept-1",
            "/holdings/acme/administration/technology/organization/department",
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
                    "/holdings/other/administration/technology/organization/department"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn holding_organization_branch_level_person_team_typed_unassigned_and_scoped() {
        for kind in ["branch", "level"] {
            for (suffix, section) in [
                ("", "policies"),
                ("/policies", "policies"),
                ("/directory", "directory"),
                ("/delivery", "delivery"),
                ("/policies?tab=events", "policies"),
            ] {
                let expected = if kind == "branch" {
                    super::Entry::Branch("rec-1".to_owned(), section.to_owned())
                } else {
                    super::Entry::Level("rec-1".to_owned(), section.to_owned())
                };
                assert_eq!(
                    super::entry_for(
                        "acme",
                        Some(format!(
                            "/holdings/acme/administration/technology/organization/{kind}/rec-1{suffix}"
                        ))
                    ),
                    expected,
                    "{kind}{suffix}"
                );
            }
        }
        for kind in ["person", "team"] {
            for (suffix, section) in [("", "policies"), ("/policies", "policies"), ("/delivery", "operations")] {
                let expected = if kind == "person" {
                    super::Entry::Person("rec-1".to_owned(), section.to_owned())
                } else {
                    super::Entry::Team("rec-1".to_owned(), section.to_owned())
                };
                assert_eq!(
                    super::entry_for(
                        "acme",
                        Some(format!(
                            "/holdings/acme/administration/technology/organization/{kind}/rec-1{suffix}"
                        ))
                    ),
                    expected,
                    "{kind}{suffix}"
                );
            }
            assert_eq!(
                super::entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/administration/technology/organization/{kind}/rec-1/directory"
                    ))
                ),
                super::Entry::Unavailable,
                "{kind} directory"
            );
        }
        for kind in ["branch", "level", "person", "team"] {
            assert_eq!(
                super::entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/administration/technology/organization/{kind}"
                    ))
                ),
                super::Entry::Organization,
                "{kind} list"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/organization/unassigned"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "unassigned list"
        );
        for raw in [
            "/holdings/acme/administration/technology/organization/unassigned/rec-1",
            "/holdings/acme/administration/technology/organization/unassigned/rec-1/policies",
            "/holdings/acme/administration/technology/organization/unassigned/rec-1/directory",
            "/holdings/acme/administration/technology/organization/unassigned/rec-1/delivery",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for (raw, expected) in [
            (
                "/holdings/acme/branches/b1/administration/technology/organization/company/co-1/delivery",
                super::Entry::Company("co-1".to_owned(), "delivery".to_owned()),
            ),
            (
                "/holdings/acme/branches/b1/departments/d1/administration/technology/organization/department/d1/policies",
                super::Entry::Department("d1".to_owned(), "policies".to_owned()),
            ),
            (
                "/holdings/acme/departments/d1/administration/technology/organization/position/pos-1/delivery",
                super::Entry::Position("pos-1".to_owned(), "operations".to_owned()),
            ),
            (
                "/holdings/acme/branches/b1/administration/technology/organization/branch/rec-1/directory",
                super::Entry::Branch("rec-1".to_owned(), "directory".to_owned()),
            ),
            (
                "/holdings/acme/branches/b1/departments/d1/administration/technology/organization/person/rec-1/delivery",
                super::Entry::Person("rec-1".to_owned(), "operations".to_owned()),
            ),
        ] {
            assert_eq!(super::entry_for("acme", Some(raw.to_owned())), expected, "{raw}");
        }
        for kind in ["branch", "level", "person", "team", "unassigned"] {
            for raw in [
                format!("/holdings/other/administration/technology/organization/{kind}"),
                format!("/holdings/other/administration/technology/organization/{kind}/rec-1/policies"),
                format!("/holdings/ACME/administration/technology/organization/{kind}/rec-1/policies"),
                format!("/holdings/acme/administration/technology/organization/{kind}/"),
                format!("/holdings/acme/administration/technology/organization/{kind}/rec-1/"),
                format!("/holdings/acme/administration/technology/organization/{kind}/rec-1/overview"),
                format!("/holdings/acme/administration/technology/organization/{kind}/rec-1/operations"),
                format!("/holdings/acme/administration/technology/organization/{kind}/rec-1/Policies"),
                format!("/holdings/acme/administration/technology/organization/{kind}/has space/policies"),
                format!("/holdings/acme/administration/technology/organization/{kind}/rec-1/policies/extra"),
                format!("/holdings//administration/technology/organization/{kind}/rec-1/policies"),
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
                        "/holdings/acme/administration/technology/organization/{kind}"
                    ))
                ),
                super::Entry::Unavailable,
                "{kind} empty slug"
            );
        }
        for raw in [
            "/holdings/other/branches/b1/departments/d1/administration/technology/organization/department/d1/policies",
            "/holdings/acme/branches//administration/technology/organization/company/co-1/policies",
            "/holdings/acme/branches/b1/departments//administration/technology/organization/branch/rec-1/policies",
            "/holdings/acme/branches/has space/administration/technology/organization/person/rec-1/policies",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/b1/administration/technology/organization/branch"
                        .to_owned()
                )
            ),
            super::Entry::Organization
        );
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        for screen in [
            "BranchRecordSection(port, slug",
            "LevelRecordSection(port, slug",
            "PersonRecord(port, slug",
            "TeamRecord(port, slug",
        ] {
            let screen_at = mount.find(screen).expect(screen);
            assert!(entry_at < screen_at && screen_at < view, "{screen}");
        }
        assert!(source.contains("screens::BranchRecordSection"));
        assert!(source.contains("screens::LevelRecordSection"));
        assert!(source.contains("screens::PersonRecord"));
        assert!(source.contains("screens::TeamRecord"));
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
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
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
    fn holding_resources_policies_link_opens_access_policies_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/resources/policies",
            "/holdings/acme/administration/technology/resources/policies?tab=events",
            "/holdings/acme/administration/technology/resources/policies#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Policies,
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
            "/holdings/other/administration/technology/resources/policies",
            "/holdings/ACME/administration/technology/resources/policies",
            "/holdings/acme/administration/technology/resources/policies/",
            "/holdings/acme/administration/technology/resources/policies/extra",
            "/holdings/acme/administration/technology/resources/policies/records/iam_assignment/asg-1/overview",
            "/holdings//administration/technology/resources/policies",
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
        assert_eq!(
            super::entry_for(
                "",
                Some("/holdings/acme/administration/technology/resources/policies".to_owned())
            ),
            super::Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/administration/technology/resources",
            "/holdings/acme/administration/technology/resources/Accounts",
            "/holdings/acme/administration/technology/resources/Policies",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/resources/groups",
            "/holdings/acme/administration/technology/resources/tasks",
            "/holdings/acme/administration/technology/resources/packages",
            "/holdings/other/administration/technology/resources/groups",
            "/holdings/other/administration/technology/resources/tasks",
            "/holdings/other/administration/technology/resources/packages",
            "/holdings/acme/administration/technology/resources/groups/",
            "/holdings/acme/administration/technology/resources/packages/extra",
            "/holdings/acme/administration/technology/resources/tasks/records/preparation_task/task-1/overview",
            "/holdings/acme/branches/bangkok/administration/technology/resources/accounts",
            "/holdings/acme/branches/bangkok/administration/technology/resources/groups",
            "/holdings/acme/branches/bangkok/administration/technology/resources/policies",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/resources/packages",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/resources/policies",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/resources/tasks",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/administration/technology/resources/accounts",
            "/holdings/acme/administration/technology/resources/groups",
        ] {
            assert_eq!(super::entry_for("", Some(raw.to_owned())), super::Entry::Unavailable);
        }
    }

    #[test]
    fn holding_resources_groups_iam_group_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview?tab=events",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9#top",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:dn=CN=Ops,OU=Groups/overview",
        ] {
            let id = raw
                .split("/iam_group/")
                .nth(1)
                .expect("id segment")
                .split(['?', '#', '/'])
                .next()
                .expect("id");
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_group".to_owned(), id.to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/resources/groups/records/iam_group",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/g-1/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/:ext-9/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        let wide = format!("{}:ext-9", "c".repeat(200));
        assert_eq!(
            super::entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/administration/technology/resources/groups/records/iam_group/{wide}/overview"
                ))
            ),
            super::Entry::Link("iam_group".to_owned(), wide.clone())
        );
        let too_wide = format!("{}:ext-9", "c".repeat(201));
        assert_eq!(
            super::entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/administration/technology/resources/groups/records/iam_group/{too_wide}/overview"
                ))
            ),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/iam_group/g-1".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/admin/acme/iam_group/conn-1:ext-9".to_owned())
            ),
            super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned())
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/resources/accounts".to_owned())
            ),
            super::Entry::Accounts,
            "accounts sibling unchanged"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
            "iam_assignment sibling opens typed record"
        );
    }

    #[test]
    fn holding_resources_groups_iam_assignment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/overview?tab=events",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment//overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/has space/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/resources/groups".to_owned())
            ),
            super::Entry::Unavailable,
            "groups list unchanged"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview"
                        .to_owned()
                )
            ),
            super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned()),
            "iam_group sibling opens typed record"
        );
    }

    #[test]
    fn holding_resources_groups_iam_assignment_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/resources/groups/records/iam_assignment/asg-1/overview",
            "/holdings/ACME/administration/technology/resources/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/history",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/Overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/ overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment//overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/has space/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/overview/extra",
            "/holdings//administration/technology/resources/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/branches/bangkok/administration/technology/resources/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/departments/sales/administration/technology/resources/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/resources/groups/records/iam_assignment/asg-1/overview",
            "/holdings/other/branches/bangkok/administration/technology/resources/groups/records/iam_assignment/asg-1/overview",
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
                    "/holdings/acme/administration/technology/resources/groups/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_resources_groups_iam_group_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/ACME/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/history",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/Overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/ overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group//overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/has space/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview/extra",
            "/holdings//administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/branches/bangkok/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/other/branches/bangkok/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview",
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
                    "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1:ext-9/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/resources/groups".to_owned())
            ),
            super::Entry::Unavailable,
            "groups list unchanged"
        );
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
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(gate_at < entry_at && entry_at < directory_at);
        assert!(directory_at < accounts_at && accounts_at < screen_at && screen_at < view);
    }

    #[test]
    fn direct_accounts_iam_read_maps_selected_company_and_remounts_on_workspace_change() {
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/resources/accounts".to_owned())
            ),
            super::Entry::Accounts
        );
        let headers = vec![("cookie".to_owned(), "session-secret-a".to_owned())];
        let key = |company: &str, assignment: &str, revision: u64, user: Option<&str>| {
            let context = erpx_client::Context::new(company, assignment, revision, 2, None, None)
                .expect("context");
            super::port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&context),
                user,
            )
        };
        let initial = key("co-acme", "as-7", 4, Some("u-1"));
        assert_ne!(initial, key("co-other", "as-7", 4, Some("u-1")));
        assert_ne!(initial, key("co-acme", "as-9", 4, Some("u-1")));
        assert_ne!(initial, key("co-acme", "as-7", 5, Some("u-1")));
        assert_ne!(initial, key("co-acme", "as-7", 4, Some("u-2")));
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot_at = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bound context");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let context_at = mount.find(".with_context(context)").expect("selected company");
        let rebuild_at = mount
            .find("current.0 != key || current.1.is_none()")
            .expect("rebuild on workspace change");
        let accounts_at = mount
            .find("Entry::Accounts || entry == Entry::Matrix || entry == Entry::Roles")
            .expect("accounts branch");
        let screen_at = mount[accounts_at..]
            .find("IamWorkspaceScreen(port, slug)")
            .expect("iam screen")
            + accounts_at;
        assert!(boot_at < gate_at && gate_at < rebuild_at && rebuild_at < context_at);
        assert!(context_at < accounts_at && accounts_at < screen_at);
        let branch = &mount[accounts_at..screen_at];
        assert!(branch.contains("scope_key(&slug, &port)"), "{branch}");
        assert!(!branch.contains("platform_port"), "{branch}");
    }

    #[test]
    fn holding_matrix_and_roles_links_open_iam_workspace_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/settings/matrix",
            "/holdings/acme/administration/technology/settings/matrix?section=matrix",
            "/holdings/acme/administration/technology/settings/matrix?role=r-1&scope=holding",
            "/holdings/acme/administration/technology/settings/matrix#top",
            "/holdings/acme/erpx-management/iam/matrix",
            "/holdings/acme/erpx-management/iam/matrix?role=r-1&scope=holding",
            "/holdings/acme/branches/bangkok/administration/technology/settings/matrix",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/settings/matrix",
            "/holdings/acme/branches/bangkok/erpx-management/iam/matrix",
            "/holdings/acme/branches/bangkok/departments/sales/erpx-management/iam/matrix",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Matrix,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/settings/roles",
            "/holdings/acme/administration/technology/settings/roles?role=r-1&scope=holding",
            "/holdings/acme/administration/technology/settings/roles#top",
            "/holdings/acme/erpx-management/iam/roles",
            "/holdings/acme/branches/bangkok/administration/technology/settings/roles",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/settings/roles",
            "/holdings/acme/branches/bangkok/erpx-management/iam/roles",
            "/holdings/acme/branches/bangkok/departments/sales/erpx-management/iam/roles",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Roles,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/settings/matrix/records/iam_assignment/asg-1/overview",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_assignment/asg-1",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_assignment/asg-1/overview?tab=events",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_assignment/asg-1",
            "/holdings/acme/branches/bangkok/administration/technology/settings/matrix/records/iam_assignment/asg-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/erpx-management/iam/matrix/records/iam_assignment/asg-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview?tab=events",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview#top",
            "/holdings/acme/branches/bangkok/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/branches/bangkok/departments/sales/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/asg-1/overview?tab=events",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/asg-1/overview#top",
            "/holdings/acme/branches/bangkok/erpx-management/iam/roles/records/iam_assignment/asg-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/erpx-management/iam/roles/records/iam_assignment/asg-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_matrix_and_roles_links_fail_closed_on_wrong_holding_or_invalid_scope() {
        for raw in [
            "/holdings/other/administration/technology/settings/matrix",
            "/holdings/ACME/administration/technology/settings/matrix",
            "/holdings/acme/administration/technology/settings/matrix/",
            "/holdings/acme/administration/technology/settings/matrix/extra",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_group/g-1/overview",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_assignment/asg-1/history",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_assignment/asg-1/Overview",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_assignment/asg-1/",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_assignment//overview",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_assignment/has space/overview",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_assignment/asg-1/overview/extra",
            "/holdings/acme/administration/technology/settings/roles/",
            "/holdings/acme/administration/technology/settings/roles/extra",
            "/holdings/acme/administration/technology/settings/roles/records/iam_assignment/asg-1/overview",
            "/holdings/other/erpx-management/iam/matrix",
            "/holdings/other/erpx-management/iam/roles",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/g-1/overview",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_assignment/asg-1/history",
            "/holdings//administration/technology/settings/matrix",
            "/holdings/acme/departments/sales/administration/technology/settings/matrix",
            "/holdings/acme/departments/sales/administration/technology/settings/roles",
            "/holdings/acme/departments/sales/erpx-management/iam/matrix",
            "/holdings/acme/departments/sales/branches/bangkok/administration/technology/settings/matrix",
            "/holdings/other/branches/bangkok/administration/technology/settings/matrix",
            "/holdings/other/branches/bangkok/erpx-management/iam/roles",
            "/holdings/acme/branches/bangkok/administration/technology/settings/matrix/extra",
            "/holdings/acme/departments/sales/administration/technology/settings/matrix/records/iam_assignment/asg-1/overview",
            "/holdings/acme/departments/sales/administration/technology/settings/matrix/extra",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/settings/matrix/records/iam_group/g-1/overview",
            "/holdings/acme/branches//administration/technology/settings/matrix",
            "/holdings/acme/branches/has space/administration/technology/settings/matrix",
            "/holdings/acme/administration/technology/settings/matrix/records/iam_group/conn-1:ext-9/overview",
            "/holdings/other/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview",
            "/holdings/ACME/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/history",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/Overview",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group//overview",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/has space/overview",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview/extra",
            "/holdings/acme/branches//erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview",
            "/holdings/other/erpx-management/iam/roles/records/iam_assignment/asg-1/overview",
            "/holdings/ACME/erpx-management/iam/roles/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/asg-1/history",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/asg-1/Overview",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/asg-1",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/asg-1/",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment//overview",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/has space/overview",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/asg-1/overview/extra",
            "/holdings/acme/branches//erpx-management/iam/roles/records/iam_assignment/asg-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/settings/matrix",
            "/holdings/acme/administration/technology/settings/roles",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/erpx-management/iam/roles/records/iam_assignment/asg-1/overview",
        ] {
            assert_eq!(
                super::entry_for("", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/settings",
            "/holdings/acme/administration/technology/settings/attributes",
            "/holdings/acme/administration/technology/settings/groups",
            "/holdings/acme/administration/technology/settings/reviews",
            "/holdings/acme/administration/technology/settings/Matrix",
            "/holdings/acme/erpx-management/iam/overview",
            "/holdings/acme/erpx-management/iam/users",
            "/holdings/acme/erpx-management/iam/my-access",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn standalone_mount_dispatches_matrix_and_roles_to_iam_workspace_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::IamWorkspaceScreen"));
        assert!(!mount.contains("TechnologyWorkspaceScreen"));
        assert!(mount.contains("entry == Entry::Matrix"));
        assert!(mount.contains("entry == Entry::Roles"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let accounts_at = mount.find("Entry::Accounts").expect("accounts branch");
        let unavailable_at = mount.find("Entry::Unavailable").expect("unavailable guard");
        let screen_at = mount
            .find("IamWorkspaceScreen(port, slug)")
            .expect("screen");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(gate_at < entry_at && entry_at < accounts_at);
        assert!(unavailable_at < accounts_at && accounts_at < screen_at && screen_at < view);
        assert_eq!(mount.matches("IamWorkspaceScreen(port, slug)").count(), 1);
    }

    #[test]
    fn holding_iam_group_routes_open_typed_record_in_matching_holding() {
        assert!(super::kind_ok("iam_group"));
        assert!(super::iam_group_id_ok("conn-1:dn=CN=Ops,OU=Groups"));
        assert!(!super::iam_group_id_ok("g-1"));
        assert!(!super::iam_group_id_ok("conn-1:ext\t9"));
        for raw in [
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/overview?tab=events",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1:ext-9#top",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1:ext-9",
        ] {
            let id = raw
                .split("/iam_group/")
                .nth(1)
                .expect("id segment")
                .split(['?', '#', '/'])
                .next()
                .expect("id");
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_group".to_owned(), id.to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/erpx-management/iam/groups",
            "/holdings/acme/erpx-management/iam/groups?section=groups",
            "/holdings/acme/erpx-management/iam/groups#top",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/g-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/iam_group/g-1".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/admin/acme/iam_group/conn-1:ext-9".to_owned())
            ),
            super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned())
        );
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/iam_assignment/asg-1".to_owned())),
            super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned())
        );
        for raw in [
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/g-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "g-1".to_owned()),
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
        assert!(!mount.contains("IamGroups"));
        let accounts_at = mount.find("Entry::Accounts").expect("accounts branch");
        let screen_at = mount
            .find("IamWorkspaceScreen(port, slug)")
            .expect("screen");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(entry_at < accounts_at && accounts_at < screen_at && screen_at < view);
    }

    #[test]
    fn holding_iam_group_record_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/iam/groups",
            "/holdings/ACME/erpx-management/iam/groups",
            "/holdings/acme/erpx-management/iam/groups/",
            "/holdings/other/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/ACME/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/history",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/Overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group//overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/has space/overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/overview/extra",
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
                    "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for(
                "",
                Some("/holdings/acme/erpx-management/iam/groups".to_owned())
            ),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn holding_iam_reviews_group_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/iam/reviews/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_group/conn-1:ext-9/overview?tab=events",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_group/conn-1:ext-9/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/iam/reviews/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_group/conn-1:ext-9/history",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_group/conn-1:ext-9",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_group/g-1/overview",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_group/conn-1:ext-9/overview/extra",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_iam_overview_assignment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/iam/overview/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/overview/records/iam_assignment/asg-1/overview?tab=events",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/iam/overview/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/overview/records/iam_assignment/asg-1/history",
            "/holdings/acme/erpx-management/iam/overview/records/iam_assignment/asg-1",
            "/holdings/acme/erpx-management/iam/overview/records/iam_assignment/has space/overview",
            "/holdings/acme/erpx-management/iam/overview/records/iam_assignment/asg-1/overview/extra",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_iam_users_assignment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment/asg-1/overview?tab=events",
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment/asg-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/iam/users/records/iam_assignment/asg-1/overview",
            "/holdings/ACME/erpx-management/iam/users/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment/asg-1/history",
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment/asg-1/Overview",
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment/asg-1",
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment/asg-1/",
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment//overview",
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment/has space/overview",
            "/holdings/acme/erpx-management/iam/users/records/iam_assignment/asg-1/overview/extra",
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
                    "/holdings/acme/erpx-management/iam/users/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/erpx-management/iam/users".to_owned())
            ),
            super::Entry::Nav,
            "users list unchanged"
        );
    }

    #[test]
    fn holding_iam_connections_assignment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/iam/connections/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/connections/records/iam_assignment/asg-1/overview?tab=events",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/iam/connections/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/connections/records/iam_assignment/asg-1/history",
            "/holdings/acme/erpx-management/iam/connections/records/iam_assignment/asg-1",
            "/holdings/acme/erpx-management/iam/connections/records/iam_assignment/has space/overview",
            "/holdings/acme/erpx-management/iam/connections/records/iam_assignment/asg-1/overview/extra",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_iam_connections_link_opens_list_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/iam/connections",
            "/holdings/acme/erpx-management/iam/connections?tab=directory",
            "/holdings/acme/erpx-management/iam/connections#top",
            "/holdings/acme/erpx-management/iam/connections/records/iam_group/g-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_iam_connections_link_fails_closed_on_wrong_holding_or_scope() {
        for raw in [
            "/holdings/other/erpx-management/iam/connections",
            "/holdings/ACME/erpx-management/iam/connections",
            "/holdings/acme/erpx-management/iam/connections/",
            "/holdings/acme/erpx-management/iam/connections/extra",
            "/holdings/acme/erpx-management/iam/connections/foo/bar",
            "/holdings/acme/erpx-management/iam/connections/records",
            "/holdings//erpx-management/iam/connections",
            "/holdings/acme/branches/bangkok/erpx-management/iam/connections",
            "/holdings/acme/departments/sales/erpx-management/iam/connections",
            "/holdings/acme/branches/bangkok/departments/sales/erpx-management/iam/connections",
            "/holdings/other/branches/bangkok/erpx-management/iam/connections",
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
                Some("/holdings/acme/erpx-management/iam/connections".to_owned())
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_billing_source_target_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/billing/target/records/billing_source/src-1/overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_source/src-1/overview?tab=events",
            "/holdings/acme/erpx-management/billing/target/records/billing_source/src-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("billing_source".to_owned(), "src-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/billing/target/records/billing_source/src-1/overview",
            "/holdings/ACME/erpx-management/billing/target/records/billing_source/src-1/overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_source/src-1/history",
            "/holdings/acme/erpx-management/billing/target/records/billing_source/src-1/Overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_source/src-1",
            "/holdings/acme/erpx-management/billing/target/records/billing_source/src-1/",
            "/holdings/acme/erpx-management/billing/target/records/billing_source",
            "/holdings/acme/erpx-management/billing/target/records/billing_source/has space/overview",
            "/holdings/acme/erpx-management/billing/target/records/billing_source/src-1/overview/extra",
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
                    "/holdings/acme/erpx-management/billing/target/records/billing_source/src-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_bare_manage_root_fails_closed() {
        for (slug, raw) in [
            ("acme", "/holdings/acme/erpx-management"),
            ("acme", "/holdings/acme/erpx-management?tab=home"),
            ("acme", "/holdings/acme/erpx-management#top"),
            ("acme", "/holdings/acme/erpx-management/"),
            ("acme", "/holdings/other/erpx-management"),
            ("acme", "/holdings/ACME/erpx-management"),
            ("acme", "/holdings/erpx/erpx-management"),
            ("", "/holdings/acme/erpx-management"),
            ("acme", "/holdings/acme/branches/bangkok/erpx-management"),
            ("acme", "/holdings/acme/branches/bangkok/erpx-management/"),
            ("acme", "/holdings/acme/branches/bangkok/erpx-management?tab=home"),
            ("acme", "/holdings/acme/departments/sales/erpx-management"),
            ("acme", "/holdings/acme/departments/sales/erpx-management/"),
            (
                "acme",
                "/holdings/acme/branches/bangkok/departments/sales/erpx-management",
            ),
            (
                "acme",
                "/holdings/acme/branches/bangkok/departments/sales/erpx-management/",
            ),
            ("acme", "/holdings/other/branches/bangkok/erpx-management"),
            ("", "/holdings/acme/branches/bangkok/erpx-management"),
            ("erpx", "/holdings/erpx/branches/bangkok/erpx-management"),
            ("erpx", "/holdings/erpx/branches/bangkok/erpx-management/"),
            ("erpx", "/holdings/erpx/departments/sales/erpx-management"),
            (
                "erpx",
                "/holdings/erpx/branches/bangkok/departments/sales/erpx-management",
            ),
        ] {
            assert_eq!(
                super::entry_for(slug, Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{slug} {raw}"
            );
        }
        for raw in [
            "/holdings/erpx/erpx-management",
            "/holdings/erpx/erpx-management/",
            "/holdings/erpx/erpx-management?tab=home",
            "/holdings/erpx/erpx-management#top",
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::ManageErpx,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_iam_overview_group_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/overview?tab=events",
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/overview",
            "/holdings/ACME/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/history",
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/Overview",
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1:ext-9",
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/",
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/g-1/overview",
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/has space/overview",
            "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/overview/extra",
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
                    "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1:ext-9/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_iam_groups_assignment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/asg-1/overview?tab=events",
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/asg-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/iam/groups/records/iam_assignment/asg-1/overview",
            "/holdings/ACME/erpx-management/iam/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/asg-1/history",
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/asg-1/Overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/asg-1",
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/asg-1/",
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/has space/overview",
            "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/asg-1/overview/extra",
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
                    "/holdings/acme/erpx-management/iam/groups/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_manage_erpx_lists_fail_closed_on_wrong_holding() {
        for raw in [
            "/holdings/other/erpx-management/billing",
            "/holdings/other/erpx-management/billing/history",
            "/holdings/other/erpx-management/billing/payment",
            "/holdings/other/erpx-management/billing/invoices",
            "/holdings/other/erpx-management/billing/target",
            "/holdings/other/erpx-management/billing/overview",
            "/holdings/other/erpx-management/billing/plans",
            "/holdings/other/erpx-management/billing/usage",
            "/holdings/other/erpx-management/usage",
            "/holdings/other/erpx-management/executive",
            "/holdings/other/branches/bangkok/erpx-management/billing/history",
            "/holdings/other/departments/sales/erpx-management/billing/history",
            "/holdings/other//erpx-management/billing/history",
            "/holdings/other/foo/erpx-management/billing/history",
            "/holdings/other/branches/bangkok/extra/erpx-management/billing/history",
            "/holdings/erpx/erpx-management/billing/history/records/billing_cost/bc-1/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/erpx-management/billing/history",
            "/holdings/acme/erpx-management/usage",
            "/holdings/acme/branches/bangkok/erpx-management/billing/history",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "",
                Some("/holdings/acme/erpx-management/billing/history".to_owned())
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
        assert_eq!(
            super::entry_for(
                "",
                Some("/holdings/other/foo/erpx-management/billing/history".to_owned())
            ),
            super::Entry::Unavailable,
            "empty slug malformed"
        );
        assert_eq!(
            super::entry_for("acme", Some("/holdings/other/erpx-management".to_owned())),
            super::Entry::Unavailable,
            "bare manage root fails closed"
        );
    }

    #[test]
    fn holding_erpx_management_usage_item_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/erpx-management/usage/records/usage_item/co1:2026-06/overview",
            "/holdings/acme/erpx-management/usage/records/usage_item/co1:2026-06/overview?tab=events",
            "/holdings/acme/erpx-management/usage/records/usage_item/co1:2026-06/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("usage_item".to_owned(), "co1:2026-06".to_owned()),
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_erpx_management_usage_item_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/erpx-management/usage/records/usage_item/co1:2026-06/overview",
            "/holdings/ACME/erpx-management/usage/records/usage_item/co1:2026-06/overview",
            "/holdings/acme/erpx-management/usage/records/usage_item/co1:2026-06/history",
            "/holdings/acme/erpx-management/usage/records/usage_item/co1:2026-06/Overview",
            "/holdings/acme/erpx-management/usage/records/usage_item/co1:2026-06",
            "/holdings/acme/erpx-management/usage/records/usage_item/co1:2026-06/",
            "/holdings/acme/erpx-management/usage/records/usage_item//overview",
            "/holdings/acme/erpx-management/usage/records/usage_item/has space/overview",
            "/holdings/acme/erpx-management/usage/records/usage_item/co1:2026-06/overview/extra",
            "/holdings/acme/branches/bangkok/erpx-management/usage/records/usage_item/co1:2026-06/overview",
            "/holdings/acme/departments/sales/erpx-management/usage/records/usage_item/co1:2026-06/overview",
            "/holdings/acme/branches/bangkok/departments/sales/erpx-management/usage/records/usage_item/co1:2026-06/overview",
            "/holdings/other/branches/bangkok/erpx-management/usage/records/usage_item/co1:2026-06/overview",
            "/holdings//erpx-management/usage/records/usage_item/co1:2026-06/overview",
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
                    "/holdings/acme/erpx-management/usage/records/usage_item/co1:2026-06/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_erpx_management_executive_link_opens_list_and_fails_closed_on_malformed_path() {
        for raw in [
            "/holdings/acme/erpx-management/executive",
            "/holdings/acme/erpx-management/executive?tab=metrics",
            "/holdings/acme/erpx-management/executive#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/erpx-management/executive",
            "/holdings/ACME/erpx-management/executive",
            "/holdings/acme/erpx-management/executive/",
            "/holdings/acme/erpx-management/executive/extra",
            "/holdings/acme/erpx-management/executive/records/platform_executive_sources/m-1/overview",
            "/holdings/acme/branches/bangkok/erpx-management/executive",
            "/holdings/acme/departments/sales/erpx-management/executive",
            "/holdings/acme/branches/bangkok/departments/sales/erpx-management/executive",
            "/holdings//erpx-management/executive",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("", Some("/holdings/acme/erpx-management/executive".to_owned())),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_iam_group_record_link_fails_closed_on_scoped_path() {
        for raw in [
            "/holdings/acme/branches/bangkok/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/departments/sales/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/branches/bangkok/departments/sales/erpx-management/iam/groups/records/iam_group/conn-1:ext-9/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_settings_reviews_iam_group_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview?tab=events",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/g-1/overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("acme", Some("/admin/acme/iam_group/g-1".to_owned())),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/admin/acme/iam_group/conn-1:ext-9".to_owned())
            ),
            super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned())
        );
    }

    #[test]
    fn holding_settings_reviews_iam_group_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview",
            "/holdings/ACME/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/history",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/Overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/ overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group//overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/has space/overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview/extra",
            "/holdings//administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview",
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
                    "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/settings/reviews".to_owned())
            ),
            super::Entry::Nav,
            "reviews list unchanged"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
            "iam_assignment sibling opens typed record"
        );
    }

    #[test]
    fn holding_iam_group_encoded_and_scoped_links_decode_or_fail_closed() {
        for (raw, id) in [
            (
                "/admin/acme/iam_group/conn-1%3Aext%209",
                "conn-1:ext 9",
            ),
            (
                "/holdings/acme/erpx-management/iam/groups/records/iam_group/conn-1%3Adn%3DCN%3DOps%2COU%3DGroups/overview",
                "conn-1:dn=CN=Ops,OU=Groups",
            ),
            (
                "/holdings/acme/erpx-management/iam/reviews/records/iam_group/conn-1%3Aext%2F9/overview",
                "conn-1:ext/9",
            ),
            (
                "/holdings/acme/erpx-management/iam/overview/records/iam_group/conn-1%3Acaf%C3%A9/overview",
                "conn-1:caf\u{e9}",
            ),
            (
                "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1%3Aext%209/overview",
                "conn-1:ext 9",
            ),
            (
                "/holdings/acme/administration/technology/settings/reviews/records/iam_group/conn-1%3Aext-9/overview",
                "conn-1:ext-9",
            ),
            (
                "/holdings/acme/erpx-management/iam/matrix/records/iam_group/conn-1%3Aext%209/overview",
                "conn-1:ext 9",
            ),
            (
                "/holdings/acme/branches/bangkok/erpx-management/iam/matrix/records/iam_group/conn-1%3Aext%209/overview",
                "conn-1:ext 9",
            ),
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_group".to_owned(), id.to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/conn-1:dn=CN=Ops,OU=Groups/overview",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/conn-1%3Adn%3DCN%3DOps%2COU%3DGroups/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/branches/bangkok/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/departments/sales/administration/technology/settings/reviews/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/settings/reviews/records/iam_group/conn-1%3Aext-9/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1%3Aext%FF/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1%3Aext%2/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1%3Aext%ZZ/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1%3Aext%099/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/%20conn-1%3Aext-9/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/conn-1%3A/overview",
            "/holdings/acme/administration/technology/resources/groups/records/iam_group/%67-1/overview",
            "/admin/acme/iam_group/conn-1%3Aext%FF",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/has%20space/overview",
            "/holdings/acme/erpx-management/iam/my-access/records/iam_group/%FF/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn synth_route_iam_group_ids_round_trip_entry_for() {
        for id in [
            "conn-1:100%2Fdone",
            "conn-1:100% done",
            "conn-1:100%23done",
            "conn-1:ext/9",
            "conn-1:ext?9#x",
            "conn-1:ext 9",
            "conn-1:dn=CN=Ops,OU=Groups",
            "conn-1:caf\u{e9}",
            "conn-1:ext-9",
        ] {
            let route = super::synth_route("acme", "iam_group", id)
                .unwrap_or_else(|| panic!("route for {id}"));
            assert_eq!(
                super::entry_for("acme", Some(route.clone())),
                super::Entry::Link("iam_group".to_owned(), id.to_owned()),
                "{id} via {route}"
            );
        }
        let route = super::synth_route("acme", "agent_session", "s-1").expect("route");
        assert_eq!(
            super::entry_for("acme", Some(route)),
            super::Entry::Link("agent_session".to_owned(), "s-1".to_owned())
        );
        assert_eq!(super::synth_route("", "iam_group", "conn-1:ext-9"), None);
        assert_eq!(super::synth_route("acme", "bogus", "rec-1"), None);
        assert_eq!(super::synth_route("acme", "iam_group", "g-1"), None);
        assert_eq!(super::synth_route("acme", "agent_session", "has space"), None);
    }

    #[test]
    fn holding_settings_reviews_iam_assignment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview?tab=events",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/asg-1/overview?tab=events",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/asg-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_settings_reviews_iam_assignment_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/ACME/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/history",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/Overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/ overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment//overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/has space/overview",
            "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview/extra",
            "/holdings//administration/technology/settings/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/acme/branches/bangkok/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/acme/departments/sales/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/other/branches/bangkok/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/other/erpx-management/iam/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/ACME/erpx-management/iam/reviews/records/iam_assignment/asg-1/overview",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/asg-1/history",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/asg-1/Overview",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/asg-1",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/asg-1/",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment//overview",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/has space/overview",
            "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/asg-1/overview/extra",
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
                    "/holdings/acme/administration/technology/settings/reviews/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
        assert_eq!(
            super::entry_for(
                "",
                Some(
                    "/holdings/acme/erpx-management/iam/reviews/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug erpx-management"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/settings/reviews".to_owned())
            ),
            super::Entry::Nav,
            "reviews list unchanged"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/settings/reviews/records/iam_group/g-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "iam_group sibling unchanged"
        );
    }

    #[test]
    fn holding_settings_groups_iam_assignment_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/overview?tab=events",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/overview#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/settings/groups".to_owned())
            ),
            super::Entry::Nav,
            "groups list unchanged"
        );
    }

    #[test]
    fn holding_settings_groups_iam_assignment_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/settings/groups/records/iam_assignment/asg-1/overview",
            "/holdings/ACME/administration/technology/settings/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/history",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/Overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/ overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment//overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/has space/overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/overview/extra",
            "/holdings//administration/technology/settings/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/branches/bangkok/administration/technology/settings/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/departments/sales/administration/technology/settings/groups/records/iam_assignment/asg-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/settings/groups/records/iam_assignment/asg-1/overview",
            "/holdings/other/branches/bangkok/administration/technology/settings/groups/records/iam_assignment/asg-1/overview",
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
                    "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_settings_groups_iam_group_link_opens_typed_record_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview?tab=events",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview#top",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1%3Aext-9/overview",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Link("iam_group".to_owned(), "conn-1:ext-9".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/g-1/overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "acme",
                Some("/holdings/acme/administration/technology/settings/groups".to_owned())
            ),
            super::Entry::Nav,
            "groups list unchanged"
        );
        assert_eq!(
            super::entry_for(
                "acme",
                Some(
                    "/holdings/acme/administration/technology/settings/groups/records/iam_assignment/asg-1/overview"
                        .to_owned()
                )
            ),
            super::Entry::Link("iam_assignment".to_owned(), "asg-1".to_owned()),
            "iam_assignment sibling opens typed record"
        );
    }

    #[test]
    fn holding_settings_groups_iam_group_link_fails_closed_on_wrong_holding_or_section() {
        for raw in [
            "/holdings/other/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/ACME/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/history",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/Overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/ overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group//overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/has space/overview",
            "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview/extra",
            "/holdings//administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/branches/bangkok/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/departments/sales/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/settings/groups/records/iam_group/conn-1%3Aext-9/overview",
            "/holdings/acme/branches/bangkok/departments/sales/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview",
            "/holdings/other/branches/bangkok/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview",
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
                    "/holdings/acme/administration/technology/settings/groups/records/iam_group/conn-1:ext-9/overview"
                        .to_owned()
                )
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
    }

    #[test]
    fn holding_stripe_link_opens_provider_payments_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/stripe",
            "/holdings/acme/administration/stripe?tab=settings",
            "/holdings/acme/administration/stripe#top",
            "/holdings/acme/settings/stripe",
            "/holdings/acme/settings/stripe?tab=settings",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Stripe,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_stripe_link_fails_closed_on_wrong_holding_or_invalid_scope() {
        for raw in [
            "/holdings/other/administration/stripe",
            "/holdings/other/settings/stripe",
            "/holdings/ACME/administration/stripe",
            "/holdings/acme/administration/stripe/",
            "/holdings/acme/administration/stripe/extra",
            "/holdings/acme/settings/stripe/extra",
            "/holdings//administration/stripe",
            "/holdings/acme/branches/bangkok/administration/stripe",
            "/holdings/acme/branches/bangkok/settings/stripe",
            "/holdings/acme/departments/sales/administration/stripe",
            "/holdings/acme/branches/bangkok/departments/sales/administration/stripe",
            "/holdings/acme/branches/bangkok/departments/sales/settings/stripe",
            "/holdings/other/branches/bangkok/administration/stripe",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/stripe",
            "/holdings/acme/settings/stripe",
            "/holdings/acme/branches/bangkok/administration/stripe",
        ] {
            assert_eq!(
                super::entry_for("", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration",
            "/holdings/acme/settings",
            "/holdings/acme/administration/technology",
            "/holdings/acme/administration/Stripe",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn standalone_mount_dispatches_stripe_to_provider_payments_after_scope_guard() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("erpx_pos_product_ui::{HttpPosPort, PosPort, ProviderPayments}"));
        assert_eq!(mount.matches("HttpPosPort::new").count(), 1);
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let accounts_at = mount.find("Entry::Accounts").expect("accounts branch");
        let stripe_at = mount.find("Entry::Stripe").expect("stripe branch");
        let guard_at = mount
            .find("ctx.branch().is_none() && ctx.department().is_none()")
            .expect("holding scope guard");
        let port_at = mount.find("HttpPosPort::new").expect("pos port");
        let screen_at = mount
            .find("ProviderPayments(pos_port, slug)")
            .expect("screen");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(gate_at < entry_at && entry_at < accounts_at);
        assert!(accounts_at < stripe_at && stripe_at < guard_at);
        assert!(guard_at < port_at && port_at < screen_at && screen_at < view);
    }

    #[test]
    fn holding_approvals_links_open_approvals_screens_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/approvals",
            "/holdings/acme/administration/approvals?tab=issues",
            "/holdings/acme/administration/approvals#top",
            "/holdings/acme/administration/approvals/issues",
            "/holdings/acme/administration/approvals/issues?tab=issues",
            "/holdings/acme/administration/approvals/issues#top",
            "/holdings/acme/administration/approvals/history",
            "/holdings/acme/administration/approvals/history?tab=history",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Approvals,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/approvals/templates",
            "/holdings/acme/administration/approvals/templates?tab=templates",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::ApprovalsTemplates,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_approvals_links_fail_closed_on_wrong_holding_or_invalid_scope() {
        for raw in [
            "/holdings/other/administration/approvals",
            "/holdings/other/administration/approvals/issues",
            "/holdings/other/administration/approvals/history",
            "/holdings/other/administration/approvals/templates",
            "/holdings/ACME/administration/approvals/issues",
            "/holdings/acme/administration/approvals/",
            "/holdings/acme/administration/approvals/issues/",
            "/holdings/acme/administration/approvals/issues/extra",
            "/holdings/acme/administration/approvals/templates/extra",
            "/holdings/acme/administration/approvals/bogus",
            "/holdings/acme/administration/approvals/Issues",
            "/holdings//administration/approvals/issues",
            "/holdings/acme/branches/bangkok/administration/approvals/issues",
            "/holdings/acme/departments/sales/administration/approvals/issues",
            "/holdings/acme/branches/bangkok/departments/sales/administration/approvals/templates",
            "/holdings/other/branches/bangkok/administration/approvals/issues",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration/approvals",
            "/holdings/acme/administration/approvals/issues",
            "/holdings/acme/administration/approvals/templates",
        ] {
            assert_eq!(
                super::entry_for("", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/administration",
            "/holdings/acme/administration/technology",
            "/holdings/acme/work/approvals",
            "/holdings/acme/pms/approvals",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn standalone_mount_dispatches_approvals_to_approvals_screens() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::ApprovalsScreen"));
        assert!(source.contains("screens::ApprovalsTemplatesScreen"));
        let governance_at = mount.find("Entry::Governance").expect("governance branch");
        let approvals_at = mount.find("Entry::Approvals").expect("approvals branch");
        let screen_at = mount
            .find("ApprovalsScreen(port, slug)")
            .expect("approvals screen");
        let templates_at = mount
            .find("Entry::ApprovalsTemplates")
            .expect("templates branch");
        let templates_screen_at = mount
            .find("ApprovalsTemplatesScreen(port, slug)")
            .expect("templates screen");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(governance_at < approvals_at && approvals_at < screen_at);
        assert!(screen_at < templates_at && templates_at < templates_screen_at);
        assert!(templates_screen_at < view);
    }

    #[test]
    fn holding_business_readiness_link_opens_readiness_in_matching_holding() {
        for raw in [
            "/holdings/acme/administration/business-readiness",
            "/holdings/acme/administration/business-readiness?package=finance",
            "/holdings/acme/administration/business-readiness?q=keep&package=finance",
            "/holdings/acme/administration/business-readiness#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Readiness,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_business_readiness_link_fails_closed_on_wrong_holding_or_scope() {
        for raw in [
            "/holdings/other/administration/business-readiness",
            "/holdings/ACME/administration/business-readiness",
            "/holdings/acme/administration/business-readiness/",
            "/holdings/acme/administration/business-readiness/extra",
            "/holdings//administration/business-readiness",
            "/holdings/acme/branches/bangkok/administration/business-readiness",
            "/holdings/acme/departments/sales/administration/business-readiness",
            "/holdings/acme/branches/bangkok/departments/sales/administration/business-readiness",
            "/holdings/other/branches/bangkok/administration/business-readiness",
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
                Some("/holdings/acme/administration/business-readiness".to_owned())
            ),
            super::Entry::Unavailable,
            "empty slug"
        );
        for raw in [
            "/holdings/acme/administration",
            "/holdings/acme/work/business-readiness",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_knowledge_help_link_opens_feedback_in_matching_holding() {
        for raw in [
            "/holdings/acme/knowledge/help",
            "/holdings/acme/knowledge/help?section=feedback",
            "/holdings/acme/knowledge/help#top",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Feedback,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_knowledge_help_link_fails_closed_on_wrong_holding_or_scope() {
        for raw in [
            "/holdings/other/knowledge/help",
            "/holdings/ACME/knowledge/help",
            "/holdings/acme/knowledge/help/",
            "/holdings/acme/knowledge/help/extra",
            "/holdings//knowledge/help",
            "/holdings/acme/branches/bangkok/knowledge/help",
            "/holdings/acme/departments/sales/knowledge/help",
            "/holdings/acme/branches/bangkok/departments/sales/knowledge/help",
            "/holdings/other/branches/bangkok/knowledge/help",
        ] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for("", Some("/holdings/acme/knowledge/help".to_owned())),
            super::Entry::Unavailable,
            "empty slug"
        );
        for raw in ["/holdings/acme/knowledge", "/holdings/acme/knowledge/guides"] {
            assert_eq!(
                super::entry_for("acme", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn standalone_mount_dispatches_feedback_to_feedback_settings_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::FeedbackSettingsScreen"));
        let readiness_at = mount.find("Entry::Readiness").expect("readiness branch");
        let readiness_screen_at = mount
            .find("ReadinessWorkspaceScreen(port, slug)")
            .expect("readiness screen");
        let feedback_at = mount.find("Entry::Feedback").expect("feedback branch");
        let feedback_screen_at = mount
            .find("FeedbackSettingsScreen(port, slug)")
            .expect("feedback screen");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(readiness_at < readiness_screen_at && readiness_screen_at < feedback_at);
        assert!(feedback_at < feedback_screen_at && feedback_screen_at < view);
    }

    #[test]
    fn standalone_mount_dispatches_readiness_to_readiness_workspace_screen() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(source.contains("screens::ReadinessWorkspaceScreen"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let templates_at = mount
            .find("Entry::ApprovalsTemplates")
            .expect("templates branch");
        let templates_screen_at = mount
            .find("ApprovalsTemplatesScreen(port, slug)")
            .expect("templates screen");
        let readiness_at = mount.find("Entry::Readiness").expect("readiness branch");
        let readiness_screen_at = mount
            .find("ReadinessWorkspaceScreen(port, slug)")
            .expect("readiness screen");
        let view = mount
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
            .expect("view");
        assert!(gate_at < entry_at && entry_at < templates_at);
        assert!(templates_screen_at < readiness_at && readiness_at < readiness_screen_at);
        assert!(readiness_screen_at < view);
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
            assert_eq!(
                super::entry_for(
                    "erpx",
                    Some(format!("{root}?product=backup_recovery"))
                ),
                super::Entry::BackupRecovery,
                "{root}"
            );
            assert_eq!(
                super::entry_for(
                    "acme",
                    Some(format!("{root}?product=backup_recovery"))
                ),
                super::Entry::Unavailable,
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
        ] {
            assert_eq!(
                super::entry_for("erpx", Some(raw.to_owned())),
                super::Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            super::entry_for(
                "erpx",
                Some("/dom/product-entry/extra?product=brand".to_owned())
            ),
            super::Entry::Unavailable
        );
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
            "/holdings/acme/branches/b1/administration/technology/organization",
            "/holdings/acme/branches/b1/departments/d1/administration/technology/organization/team",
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
            (
                "acme",
                "/holdings/acme/branches//administration/technology/organization",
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
    fn standalone_mount_keys_every_entry_return_by_holding_and_port_scope() {
        let source = include_str!("admin.rs");
        let start = source.find("pub fn AdminStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("AdminRoot(port, slug, detail_kind, detail_id)"));
        assert!(!mount.contains("AdminEntry("));
        assert_eq!(mount.matches("div { key: \"{scope}\"").count(), 32);
        assert!(mount.contains("admin-root"));
        assert!(mount.contains("detail_kind.as_deref().unwrap_or_default()"));
        assert!(mount.contains("detail_id.as_deref().unwrap_or_default()"));
        for screen in [
            "CommercialPackagesScreen(platform_port, slug)",
            "DirectoryObjectsScreen(port, slug)",
            "DirectoryWorkScreen(port, slug, connection_id.clone())",
            "IamWorkspaceScreen(port, slug)",
            "BillingWorkspaceScreen(port, slug)",
            "ReadinessWorkspaceScreen(port, slug)",
            "ProviderPayments(pos_port, slug)",
            "AssignmentRecordSection(port, slug",
            "PositionRecord(port, slug",
            "workflow::editor(",
        ] {
            let screen_at = mount.find(screen).expect("screen");
            let key_at = mount[..screen_at]
                .rfind("div { key: \"{scope}\"")
                .expect("keyed root before screen");
            assert!(key_at < screen_at, "{screen}");
        }
        assert!(mount.contains("scope_key(&slug, &port)"));
        assert!(source.contains("AdminRoot,"));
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
            .find("AdminRoot(port, slug, detail_kind, detail_id)")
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
        assert!(!branch.contains("scope_key(&slug, &port)"));
        assert!(!branch.contains("session_stamp"));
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
            super::workflow_key("a", "b", "cd")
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
}
