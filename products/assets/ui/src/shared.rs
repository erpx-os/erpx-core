use std::collections::{BTreeMap, HashMap};

use std::sync::Arc;

use dioxus::prelude::*;

use crate::AssetsPort;

use crate::port::{decimal_cost_ok, valid_date};

use crate::port::{Asset, AssetDetailView, AssetPage, AssetWorkspaceView, AssetsError, FinanceOption, FinancialDetailView, FinancialLink, FinancialPage, LIST_PAGE_SIZE, NodeOption, Work, WorkDetailView, WorkPage};

pub(crate) const CSS: &str = include_str!("assets.css");

pub(crate) const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

pub(crate) const FINANCIAL_SIGN_IN_TEXT: &str =
    "Sign-in required. Sign in to view financial assets, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a AssetsError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, AssetsError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn money(minor: i64, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &AssetsError) -> String {
    match error {
        AssetsError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        AssetsError::Forbidden => {
            "You don't have permission to view assets in this workspace. Ask an administrator if you need access."
                .to_owned()
        }
        AssetsError::NotFound => "That record was not found.".to_owned(),
        AssetsError::Conflict(message) => {
            if message.trim().is_empty() {
                "This record changed since you loaded it. Refresh to load the current record, then try again."
                    .to_owned()
            } else {
                format!("{message} Refresh to load the current record, then try again.")
            }
        }
        AssetsError::Unavailable(message) => message.clone(),
        AssetsError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &AssetsError) -> bool {
    matches!(
        error,
        AssetsError::Unauthorized
            | AssetsError::Forbidden
            | AssetsError::Conflict(_)
            | AssetsError::Unavailable(_)
    )
}

pub fn retry_after_reject(error: &AssetsError) -> bool {
    !matches!(error, AssetsError::Unavailable(_))
}

pub fn sign_in_href(error: &AssetsError) -> Option<&'static str> {
    match error {
        AssetsError::Unauthorized => Some("/login"),
        _ => None,
    }
}

pub(crate) fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn finance_candidate<'a>(
    view: &'a AssetDetailView,
    finance_asset_id: &str,
) -> Option<&'a FinanceOption> {
    view.finance_options
        .iter()
        .find(|option| option.id == finance_asset_id)
}

pub(crate) fn finance_label(option: &FinanceOption) -> String {
    join_bits(&[&option.asset_number, &option.name, &option.currency])
}

pub fn create_finance_options(view: &AssetWorkspaceView) -> Vec<&FinanceOption> {
    view.finance_options
        .iter()
        .filter(|option| {
            option.status == "in_service"
                && option
                    .activation_journal_id
                    .as_deref()
                    .is_some_and(|journal| !journal.trim().is_empty())
        })
        .collect()
}

pub fn shown_count(total: usize, shown: usize) -> usize {
    let want = if shown == 0 { LIST_PAGE_SIZE } else { shown };
    want.min(total)
}

pub fn has_next_page(total: usize, shown: usize) -> bool {
    shown_count(total, shown) < total
}

pub fn next_shown(total: usize, shown: usize) -> usize {
    shown_count(total, shown)
        .saturating_add(LIST_PAGE_SIZE)
        .min(total)
}

pub fn kept_pick(picked: &Option<String>, rows: &[Row], ready: bool) -> Option<String> {
    if !ready {
        return picked.clone();
    }
    picked
        .as_ref()
        .filter(|id| rows.iter().any(|row| &row.id == *id))
        .cloned()
}

pub(crate) fn pick_after_detail<T>(
    picked: &Option<String>,
    detail: Option<&Result<Option<T>, AssetsError>>,
) -> Option<String> {
    match detail {
        Some(Err(error)) if record_unavailable(error) => None,
        Some(Ok(None)) => None,
        _ => picked.clone(),
    }
}

pub(crate) fn selected_detail<'a, T>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<T>, AssetsError>>,
    id: impl Fn(&T) -> &str,
) -> Option<&'a T> {
    let want = picked.as_ref()?;
    match detail {
        Some(Err(error)) if record_unavailable(error) => None,
        Some(Ok(Some(view))) if id(view) == want.as_str() => Some(view),
        _ => None,
    }
}

pub(crate) fn record_heading(label: &str, id: &str, ok: bool) -> String {
    if ok {
        format!("{label} {id}")
    } else {
        label.to_owned()
    }
}

pub const PLAN_OVERLAY_CSS: &str = ".ast-plan-scrim{position:fixed;inset:0;z-index:40;border:0;padding:0;background:rgba(10,16,24,.45);cursor:pointer}.ast-plan-overlay{position:fixed;top:0;right:0;bottom:0;z-index:41;width:min(560px,100vw);overflow-y:auto;box-sizing:border-box;margin:0;border-radius:0}@media (prefers-reduced-motion:reduce){.ast-plan-scrim,.ast-plan-overlay{transition:none!important;animation:none!important}}";

pub fn plan_overlay_id(want: &Option<String>, open: &Option<String>) -> Option<String> {
    match (want, open) {
        (Some(want), Some(open)) if want == open => Some(want.clone()),
        _ => None,
    }
}

pub fn plan_focus_after_close(picked: &Option<String>, open: &Option<String>) -> Option<String> {
    match open {
        Some(id) if picked.as_ref() == Some(id) => Some(id.clone()),
        _ => picked.clone(),
    }
}

pub fn plan_row_dom_id(id: &str) -> String {
    format!("ast-plan-row-{id}")
}

pub fn plan_focus_script(id: &str) -> String {
    format!(
        "document.getElementById({:?})?.focus();",
        plan_row_dom_id(id)
    )
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn focus_plan_row(id: &str) {
    document::eval(&plan_focus_script(id));
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn focus_plan_row(_id: &str) {}

pub fn assign_dirty(placement: &str, custodian: &str, reason: &str, held: bool) -> bool {
    held || !placement.trim().is_empty() || !custodian.trim().is_empty() || !reason.trim().is_empty()
}

pub fn condition_dirty(current: &str, initial: &str, reason: &str, held: bool) -> bool {
    held || current != initial || !reason.trim().is_empty()
}

pub fn link_dirty(finance: &str, reason: &str, held: bool) -> bool {
    held || !finance.trim().is_empty() || !reason.trim().is_empty()
}

pub fn reason_dirty(reason: &str, held: bool) -> bool {
    held || !reason.trim().is_empty()
}

pub fn revise_dirty(
    title: &str,
    initial_title: &str,
    priority: &str,
    initial_priority: &str,
    owner: &str,
    initial_owner: &str,
    interval: &str,
    initial_interval: &str,
    due: &str,
    initial_due: &str,
    zone: &str,
    initial_zone: &str,
    lead: &str,
    initial_lead: &str,
    reason: &str,
    held: bool,
) -> bool {
    held || title != initial_title || priority != initial_priority || owner != initial_owner || interval != initial_interval || due != initial_due || zone != initial_zone || lead != initial_lead || !reason.trim().is_empty()
}

pub fn plan_action_dirty(action: &str, initial_action: &str, reason: &str, held: bool) -> bool {
    held || action != initial_action || !reason.trim().is_empty()
}

pub fn docs_dirty(
    purpose: &str,
    first_purpose: &str,
    caption: &str,
    reason: &str,
    has_file: bool,
    held: bool,
) -> bool {
    held
        || has_file
        || purpose != first_purpose
        || !caption.trim().is_empty()
        || !reason.trim().is_empty()
}

pub fn work_dirty(
    action: &str,
    first_action: &str,
    owner: &str,
    when: &str,
    condition: &str,
    evidence: &str,
    spare: &str,
    quantity: &str,
    entry_date: &str,
    lots: &HashMap<String, String>,
    reason: &str,
    held: bool,
) -> bool {
    held
        || action != first_action
        || !owner.trim().is_empty()
        || !when.trim().is_empty()
        || condition != "good"
        || !evidence.trim().is_empty()
        || !spare.trim().is_empty()
        || !quantity.trim().is_empty()
        || !entry_date.trim().is_empty()
        || lots.values().any(|value| !value.trim().is_empty())
        || !reason.trim().is_empty()
}

pub fn same_pick(picked: &Option<String>, target: &Option<String>) -> bool {
    picked == target
}

pub fn discard_clears(picked: &Option<String>, target: &Option<String>) -> bool {
    picked != target
}

pub fn drawer_dirty(panels: &BTreeMap<String, bool>) -> bool {
    panels.values().any(|dirty| *dirty)
}

pub fn guard_close(dirty: bool, target: Option<String>) -> Option<Option<String>> {
    if dirty {
        Some(target)
    } else {
        None
    }
}

pub fn kept_drawer_pick(
    picked: &Option<String>,
    rows: &[Row],
    ready: bool,
    dirty: bool,
    detail_confirms: bool,
) -> Option<String> {
    let kept = kept_pick(picked, rows, ready);
    if kept.is_some() || !dirty || !detail_confirms {
        return kept;
    }
    picked.clone()
}

pub fn ctx_scope(holding_slug: &str, port: usize, id: &str) -> String {
    format!("{holding_slug}\u{1f}{port:x}\u{1f}{id}")
}

pub(crate) fn scoped_key(holding_slug: &str, stamp: &str, id: &str) -> String {
    format!("{holding_slug}\u{1f}{stamp}\u{1f}{id}")
}

pub fn port_scope(holding_slug: &str, port: &Arc<dyn AssetsPort>, id: &str) -> String {
    let stamp = port.scope_stamp();
    if stamp.is_empty() {
        return ctx_scope(holding_slug, Arc::as_ptr(port) as *const () as usize, id);
    }
    scoped_key(holding_slug, &stamp, id)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Custody {
    #[default]
    All,
    Named,
    Unnamed,
}

pub fn named(asset: &Asset) -> bool {
    !asset.custodian.trim().is_empty()
}

pub(crate) fn distinct_texts(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let text = value.trim().to_owned();
        if !text.is_empty() && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

pub fn named_detail(view: &AssetDetailView) -> bool {
    !view.custodian_id.trim().is_empty() || named(&view.asset)
}

pub fn create_branches(view: &AssetWorkspaceView) -> Vec<&NodeOption> {
    view.nodes
        .iter()
        .filter(|node| matches!(node.kind.as_str(), "branch" | "headquarters"))
        .collect()
}

pub fn create_departments<'a>(
    view: &'a AssetWorkspaceView,
    branch_id: &str,
) -> Vec<&'a NodeOption> {
    let branch_id = branch_id.trim();
    if branch_id.is_empty() {
        return Vec::new();
    }
    view.nodes
        .iter()
        .filter(|node| node.kind == "department" && node.branch_id.as_deref() == Some(branch_id))
        .collect()
}

pub fn create_blocker(view: &AssetWorkspaceView) -> Option<String> {
    if !view.can_create {
        return Some("You don't have permission to register assets in this workspace.".to_owned());
    }
    if create_branches(view).is_empty() {
        return Some("No branch is available to register this asset under.".to_owned());
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn create_input_error(
    branch_id: &str,
    code: &str,
    name: &str,
    category: &str,
    currency: &str,
    cost: &str,
    acquired_date: &str,
    warranty_end: &str,
    finance_asset_id: &str,
    finance_asset_version: i64,
) -> Option<&'static str> {
    if branch_id.trim().is_empty() {
        Some("Choose a branch.")
    } else if !(1..=80).contains(&code.trim().chars().count()) {
        Some("Enter an asset code of at most 80 characters.")
    } else if !(2..=160).contains(&name.trim().chars().count()) {
        Some("Enter an asset name between 2 and 160 characters.")
    } else if !(2..=80).contains(&category.trim().chars().count()) {
        Some("Enter an asset category between 2 and 80 characters.")
    } else if currency.trim().chars().count() != 3 {
        Some("Use a three-letter ISO currency.")
    } else if !decimal_cost_ok(cost.trim()) {
        Some("Enter a valid acquisition cost.")
    } else if !valid_date(acquired_date.trim()) {
        Some("Enter a real date in YYYY-MM-DD form.")
    } else if !warranty_end.trim().is_empty() && !valid_date(warranty_end.trim()) {
        Some("Enter a real date in YYYY-MM-DD form.")
    } else if finance_asset_id.trim().is_empty() != (finance_asset_version < 1) {
        Some("Choose a Finance asset.")
    } else {
        None
    }
}

pub fn create_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-create-{nonce}"))
    } else {
        None
    }
}

pub fn work_reason_error(reason: &str) -> Option<&'static str> {
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn retained_block_reason(view: &WorkDetailView) -> Option<String> {
    view.history
        .iter()
        .rev()
        .find(|event| event.action == "block")
        .map(|event| event.reason.trim())
        .filter(|reason| !reason.is_empty())
        .map(str::to_owned)
}

pub fn blocked_reason_text(view: &WorkDetailView) -> Option<String> {
    if view.work.state != "blocked" {
        return None;
    }
    let field = view.work.blocked_reason.trim();
    if !field.is_empty() {
        return Some(field.to_owned());
    }
    retained_block_reason(view)
}

pub fn linked_asset_status(view: &WorkDetailView) -> Option<(String, String)> {
    let asset = view
        .assets
        .iter()
        .find(|asset| asset.id == view.work.asset_id)?;
    let condition = asset.condition.trim();
    let lifecycle = asset.lifecycle_status.trim();
    if condition.is_empty() && lifecycle.is_empty() {
        return None;
    }
    Some((condition.to_owned(), lifecycle.to_owned()))
}

pub fn schedule_input_error(
    owner_id: &str,
    scheduled_at: i64,
    reason: &str,
) -> Option<&'static str> {
    if owner_id.trim().is_empty() {
        Some("Choose an owner.")
    } else if scheduled_at < 1 {
        Some("Enter a valid scheduled time.")
    } else {
        work_reason_error(reason)
    }
}

pub fn complete_input_error(condition: &str, evidence: &str, reason: &str) -> Option<&'static str> {
    if !matches!(condition, "good" | "degraded" | "unsafe") {
        Some("Choose a resulting condition.")
    } else if !(3..=4000).contains(&evidence.trim().chars().count()) {
        Some("Enter completion evidence between 3 and 4000 characters.")
    } else {
        work_reason_error(reason)
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn work_datetime_ms(value: &str) -> Option<i64> {
    let text = value.trim();
    let bytes = text.as_bytes();
    if !matches!(bytes.len(), 16 | 19)
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || (bytes.len() == 19 && bytes[16] != b':')
    {
        return None;
    }
    for (index, byte) in bytes.iter().enumerate() {
        if !matches!(index, 4 | 7 | 10 | 13 | 16) && !byte.is_ascii_digit() {
            return None;
        }
    }
    if !valid_date(&text[0..10]) {
        return None;
    }
    let hour: i64 = text[11..13].parse().ok()?;
    let minute: i64 = text[14..16].parse().ok()?;
    let second: i64 = if bytes.len() == 19 {
        text[17..19].parse().ok()?
    } else {
        0
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    let ms =
        ((days_from_civil(year, month, day) * 24 + hour) * 60 + minute) * 60_000 + second * 1000;
    (ms >= 1).then_some(ms)
}

pub fn milli_text(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let absolute = milli.unsigned_abs();
    let whole = absolute / 1000;
    let fraction = absolute % 1000;
    if fraction == 0 {
        format!("{sign}{whole}")
    } else {
        let mut text = format!("{fraction:03}");
        while text.ends_with('0') {
            text.pop();
        }
        format!("{sign}{whole}.{text}")
    }
}

pub fn journal_href(holding_slug: &str, journal_id: &str) -> Option<String> {
    let slug = holding_slug.trim();
    if slug.is_empty()
        || slug.len() > 180
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    let id = journal_id.trim();
    if id.is_empty()
        || id.len() > 180
        || !id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
    {
        return None;
    }
    Some(format!("/holdings/{slug}/finance/accounting/journals/{id}"))
}

pub fn register_href(holding_slug: &str, id: Option<&str>) -> Option<String> {
    let slug = holding_slug.trim();
    if slug.is_empty()
        || slug.len() > 180
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    match id {
        None => Some(format!("/holdings/{slug}/services/assets/register")),
        Some(value) => {
            let id = value.trim();
            if id.is_empty()
                || matches!(id, "." | "..")
                || id.len() > 180
                || !id.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
                })
            {
                return None;
            }
            let mut encoded = String::with_capacity(id.len());
            for byte in id.bytes() {
                if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_') {
                    encoded.push(byte as char);
                } else {
                    encoded.push_str(&format!("%{byte:02X}"));
                }
            }
            Some(format!("/holdings/{slug}/services/assets/register/{encoded}"))
        }
    }
}

fn pct_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte == b' ' {
            out.push('+');
        } else if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn filter_part_ok(value: &str) -> bool {
    !value.contains('%')
        && !value.contains('\\')
        && !value.contains("//")
        && !value
            .chars()
            .any(|ch| ch != ' ' && (ch.is_control() || ch.is_whitespace()))
}

pub(crate) fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                let decoded = bytes
                    .get(index + 1..index + 3)
                    .and_then(|pair| std::str::from_utf8(pair).ok())
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok());
                match decoded {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
                        out.push(b'%');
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

pub fn register_href_filtered(
    holding_slug: &str,
    id: Option<&str>,
    query: &crate::port::AssetQuery,
    unit: &str,
) -> Option<String> {
    query.suffix().ok()?;
    let unit = unit.trim();
    if unit.chars().count() > 200 {
        return None;
    }
    if !filter_part_ok(query.term.trim())
        || !filter_part_ok(query.category.trim())
        || !filter_part_ok(query.status.trim())
        || !filter_part_ok(unit)
    {
        return None;
    }
    let mut href = register_href(holding_slug, id)?;
    let mut parts = Vec::new();
    let term = query.term.trim();
    if !term.is_empty() {
        parts.push(format!("q={}", pct_encode(term)));
    }
    let category = query.category.trim();
    if !category.is_empty() {
        parts.push(format!("category={}", pct_encode(category)));
    }
    let status = query.status.trim();
    if !status.is_empty() {
        parts.push(format!("status={}", pct_encode(status)));
    }
    if !unit.is_empty() {
        parts.push(format!("unit={}", pct_encode(unit)));
    }
    if !parts.is_empty() {
        href.push('?');
        href.push_str(&parts.join("&"));
    }
    Some(href)
}

pub fn linked_register_rows(holding_slug: &str, links: &[FinancialLink]) -> Vec<Row> {
    links
        .iter()
        .map(|link| Row {
            id: link.id.clone(),
            title: join_bits(&[&link.code, &link.name, &link.status]),
            sub: format!("v{}", link.version),
            amount: register_href(holding_slug, Some(&link.id)).unwrap_or_default(),
        })
        .collect()
}

pub fn register_prompt_visible(can_register_physical: bool, view: &FinancialDetailView) -> bool {
    can_register_physical && view.detail.status == "in_service" && view.physical_links.is_empty()
}

pub fn register_prompt_trusted(page: Option<&FinancialPage>, view: &FinancialDetailView) -> bool {
    let Some(page) = page else {
        return false;
    };
    if !page.available || !page.can_register_physical || !view.can_register_physical {
        return false;
    }
    let (Some(page_key), Some(view_key)) = (
        page.context_key.as_deref().map(str::trim),
        view.context_key.as_deref().map(str::trim),
    ) else {
        return false;
    };
    !page_key.is_empty()
        && page_key == view_key
        && register_prompt_visible(page.can_register_physical, view)
}

pub fn register_prompt_detail(view: &FinancialDetailView) -> bool {
    register_prompt_visible(view.can_register_physical, view)
}

pub fn support_issue_href(holding_slug: &str, path: &str) -> Option<String> {
    let slug = holding_slug.trim();
    if slug.is_empty()
        || slug.len() > 180
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return None;
    }
    if !path.starts_with("/support?")
        || path
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || matches!(ch, '#' | '"' | '<'))
    {
        return None;
    }
    Some(format!("/holdings/{slug}{path}"))
}

pub fn datetime_input_text(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}",
        tod / 3600,
        (tod % 3600) / 60
    )
}

pub fn home_work_retry_visible(got: &Option<Result<WorkPage, AssetsError>>) -> bool {
    matches!(view(got.as_ref()), View::Fail(error) if retryable(error))
}

pub fn home_entry_block(
    assets: Option<&Result<AssetPage, AssetsError>>,
    work: Option<&Result<WorkPage, AssetsError>>,
    workspace: Option<&Result<AssetWorkspaceView, AssetsError>>,
) -> Option<AssetsError> {
    fn denied<T>(value: Option<&Result<T, AssetsError>>) -> Option<AssetsError> {
        match value {
            Some(Err(error))
                if matches!(error, AssetsError::Unauthorized | AssetsError::Forbidden) =>
            {
                Some(error.clone())
            }
            _ => None,
        }
    }
    if let Some(error) = denied(workspace)
        .or_else(|| denied(assets))
        .or_else(|| denied(work))
    {
        return Some(error);
    }
    match workspace {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    }
}

pub(crate) fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

pub(crate) fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "ast-head",
            p { class: "ast-eyebrow", "Assets · {slug}" }
            h1 { class: "ast-title", "{title}" }
        }
    }
}

pub(crate) fn fail_block(error: &AssetsError, retry: Callback<()>) -> Element {
    fail_block_as(error, retry, SIGN_IN_TEXT)
}

pub(crate) fn fail_block_as(error: &AssetsError, retry: Callback<()>, sign_in_text: &str) -> Element {
    if *error == AssetsError::Forbidden {
        rsx! {
            div { class: "ast-signin", role: "alert",
                p { class: "ast-signin-title", "No permission" }
                p { class: "ast-muted", "{error_line(error)}" }
                button {
                    class: "ast-btn ast-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else if *error == AssetsError::Unauthorized {
        rsx! {
            div { class: "ast-signin", role: "alert",
                p { class: "ast-signin-title", "Sign-in required" }
                p { class: "ast-muted", "{sign_in_text}" }
                if let Some(href) = sign_in_href(error) {
                    a { class: "ast-btn", href: "{href}", "Sign in" }
                }
                button {
                    class: "ast-btn ast-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "ast-load-error",
                p { class: "ast-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "ast-btn ast-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

pub(crate) fn record_unavailable_block() -> Element {
    rsx! {
        div { class: "ast-empty", role: "alert",
            p { class: "ast-empty-title", "{RECORD_UNAVAILABLE_TEXT}" }
            p { class: "ast-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[derive(Clone)]
pub(crate) struct AssignPort(pub(crate) Arc<dyn AssetsPort>);

impl PartialEq for AssignPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub fn scheduled_text(scheduled_at: Option<i64>) -> String {
    let Some(ms) = scheduled_at else {
        return "Not scheduled".to_owned();
    };
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        tod / 3600,
        (tod % 3600) / 60
    )
}

pub fn scheduled_label(work: &Work) -> String {
    scheduled_text(work.scheduled_at)
}

pub fn minor_decimal(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

pub(crate) fn rows_view(title: &str, rows: Vec<Row>, empty: &str) -> Element {
    rsx! {
        h3 { class: "ast-h3", "{title}" }
        if rows.is_empty() {
            p { class: "ast-muted", "{empty}" }
        }
        div { class: "ast-rows",
            for row in rows.clone() {
                div { key: "{row.id}", class: "ast-row",
                    span {
                        span { class: "ast-row-title", "{row.title}" }
                        span { class: "ast-row-sub", "{row.sub}" }
                    }
                    span { class: "ast-row-amount", "{row.amount}" }
                }
            }
        }
    }
}

pub(crate) fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "ast-empty",
            p { class: "ast-empty-title", "{title}" }
            p { class: "ast-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

pub fn holding_slug_ok(holding_slug: &str) -> bool {
    !holding_slug.is_empty()
        && holding_slug.len() <= 128
        && holding_slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

pub const RECORD_UNAVAILABLE_TEXT: &str =
    "This record is unavailable in your current work scope.";

pub fn record_sections(kind: &str) -> Vec<&'static str> {
    match kind {
        "asset" | "maintenance" | "maintenance_plan" => vec!["overview"],
        _ => Vec::new(),
    }
}

pub fn record_section(kind: &str, requested: Option<&str>) -> Option<&'static str> {
    let sections = record_sections(kind);
    if sections.is_empty() {
        return None;
    }
    let picked = requested.map(str::trim).filter(|value| !value.is_empty());
    match picked {
        None => Some("overview"),
        Some(value) => sections.into_iter().find(|section| *section == value),
    }
}

pub fn record_id_ok(id: &str) -> bool {
    !id.trim().is_empty()
}

pub fn record_unavailable(error: &AssetsError) -> bool {
    matches!(error, AssetsError::Forbidden | AssetsError::NotFound)
}
