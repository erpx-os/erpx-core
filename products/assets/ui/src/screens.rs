use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AccountOption, Asset, AssetDetailView, AssetPage, AssetWorkspaceView, AssetsError,
    AssetsPort, ChartOption, CompleteRequest, ConditionRequest, Consumption, CreatePlanRequest,
    CreateRequest, CreateWorkRequest, FinanceOption, FinancialAsset, FinancialDepreciation,
    FinancialDetailView, FinancialDisposal, FinancialEvent, FinancialLink, FinancialPage,
    FinancialPrerequisites, IssuePartRequest, LinkFinanceRequest, LotAllocation, NodeOption,
    PeriodOption, Plan, PlanChangeRequest, PlanDetailView, PlanPage, PlaceRequest, RateOption,
    RetireRequest, RevisePlanRequest, ScheduleRequest, SpareLotOption, SpareStockOption, Work,
    WorkAssetOption, WorkChangeRequest, WorkDetailView, WorkPage, WorkWorkspaceView,
    decimal_cost_ok, valid_date,
};

const CSS: &str = include_str!("assets.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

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
        AssetsError::Unavailable(message) => message.clone(),
        AssetsError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &AssetsError) -> bool {
    matches!(
        error,
        AssetsError::Unauthorized | AssetsError::Forbidden | AssetsError::Unavailable(_)
    )
}

pub fn asset_row(asset: &Asset) -> Row {
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.code, &asset.name]),
        sub: join_bits(&[&asset.category, &asset.state]),
        amount: money(asset.cost_minor, &asset.currency),
    }
}

pub fn work_row(work: &Work) -> Row {
    Row {
        id: work.id.clone(),
        title: work.title.clone(),
        sub: join_bits(&[&work.asset_code, &work.asset_name, &work.priority, &work.state]),
        amount: String::new(),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn asset_rows(page: &AssetPage) -> Vec<Row> {
    page.items.iter().map(asset_row).collect()
}

pub fn work_rows(page: &WorkPage) -> Vec<Row> {
    page.items.iter().map(work_row).collect()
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

pub fn custody_label(asset: &Asset) -> String {
    if named(asset) {
        format!("Custodian named · {}", asset.custodian.trim())
    } else {
        "No custodian named".to_owned()
    }
}

pub fn custody_counts(page: &AssetPage) -> (usize, usize) {
    let named_count = page.items.iter().filter(|asset| named(asset)).count();
    (named_count, page.items.len() - named_count)
}

pub fn custody_assets<'a>(page: &'a AssetPage, filter: Custody) -> Vec<&'a Asset> {
    page.items
        .iter()
        .filter(|asset| match filter {
            Custody::All => true,
            Custody::Named => named(asset),
            Custody::Unnamed => !named(asset),
        })
        .collect()
}

pub fn named_detail(view: &AssetDetailView) -> bool {
    !view.custodian_id.trim().is_empty() || named(&view.asset)
}

pub fn place_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to assign custody in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to assign against. Refresh and try again."
                .to_owned(),
        );
    }
    if view.asset.condition == "unsafe" {
        return Some(
            "Resolve the unsafe condition before placing this asset.".to_owned(),
        );
    }
    if !matches!(view.asset.state.as_str(), "registered" | "in_service") {
        return Some(format!(
            "Only available assets can be placed. This asset is {}.",
            view.asset.state
        ));
    }
    if view.asset.cost_minor > 0 && view.finance_asset_id.trim().is_empty() {
        return Some(
            "Link a Finance asset before placing this cost-bearing asset.".to_owned(),
        );
    }
    if view.people.is_empty() {
        return Some("No active people are available to assign as custodian.".to_owned());
    }
    None
}

pub fn place_input_error(
    placement: &str,
    custodian_id: &str,
    reason: &str,
) -> Option<&'static str> {
    if custodian_id.trim().is_empty() {
        Some("Choose a custodian.")
    } else if !(2..=200).contains(&placement.trim().chars().count()) {
        Some("Enter a placement between 2 and 200 characters.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn place_key(
    asset_id: &str,
    expected_version: i64,
    placement: &str,
    custodian_id: &str,
    reason: &str,
) -> String {
    let version = expected_version.to_string();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in [
        asset_id,
        version.as_str(),
        placement.trim(),
        custodian_id.trim(),
        reason.trim(),
    ] {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("assets-place-{hash:016x}")
}

pub fn place_intent_error(
    held: &PlaceRequest,
    placement: &str,
    custodian_id: &str,
    reason: &str,
    expected_version: i64,
) -> Option<&'static str> {
    if held.placement.trim() != placement.trim()
        || held.custodian_id.trim() != custodian_id.trim()
        || held.reason.trim() != reason.trim()
        || held.expected_version != expected_version
    {
        Some("Retry the submitted custody assignment first, or refresh the record to start again.")
    } else {
        None
    }
}

pub fn retire_renewable(view: &AssetDetailView) -> bool {
    view.asset.state == "retirement_pending"
        && !view.actor_id.trim().is_empty()
        && view.retire_requester == view.actor_id
}

pub fn retire_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to request retirement in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if matches!(view.asset.state.as_str(), "registered" | "in_service") {
        return None;
    }
    if view.asset.state == "retirement_pending" {
        if retire_renewable(view) {
            return None;
        }
        return Some(
            "Only the original retirement requester can review and renew this pending request."
                .to_owned(),
        );
    }
    Some(format!(
        "Retirement cannot be requested for this asset. This asset is {}.",
        view.asset.state
    ))
}

pub fn approve_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to approve retirement in this workspace.".to_owned(),
        );
    }
    if !view.can_review {
        return Some(
            "You don't have permission to review retirements in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if view.asset.state != "retirement_pending" {
        return Some("Retirement is not awaiting review for this asset.".to_owned());
    }
    if !view.actor_id.trim().is_empty()
        && !view.retire_requester.trim().is_empty()
        && view.retire_requester == view.actor_id
    {
        return Some("A different reviewer must approve this retirement.".to_owned());
    }
    None
}

pub fn retire_input_error(reason: &str) -> Option<&'static str> {
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn retire_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-retire-{nonce}"))
    } else {
        None
    }
}

pub fn condition_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to record condition in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if view.asset.state == "retired" {
        return Some("A retired asset cannot receive a current condition.".to_owned());
    }
    None
}

pub fn condition_input_error(condition: &str, reason: &str) -> Option<&'static str> {
    if !matches!(condition, "good" | "degraded" | "unsafe") {
        Some("Choose a condition.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn condition_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-condition-{nonce}"))
    } else {
        None
    }
}

pub fn finance_candidate<'a>(
    view: &'a AssetDetailView,
    finance_asset_id: &str,
) -> Option<&'a FinanceOption> {
    view.finance_options
        .iter()
        .find(|option| option.id == finance_asset_id)
}

pub fn link_candidates(view: &AssetDetailView) -> Vec<&FinanceOption> {
    view.finance_options
        .iter()
        .filter(|option| {
            option.currency == view.asset.currency
                && option.cost_minor == view.asset.cost_minor
                && (option.status == "in_service"
                    || (option.status == "retired"
                        && view.asset.state == "retirement_pending"))
        })
        .collect()
}

fn finance_label(option: &FinanceOption) -> String {
    join_bits(&[&option.asset_number, &option.name, &option.currency])
}

pub fn link_blocker(view: &AssetDetailView) -> Option<String> {
    if !view.can_link_finance {
        return Some(
            "You don't have permission to link a Finance asset in this workspace.".to_owned(),
        );
    }
    if view.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if !view.finance_asset_id.trim().is_empty() {
        return Some("The recorded Finance asset cannot be replaced.".to_owned());
    }
    if link_candidates(view).is_empty() {
        return Some("No recognized Finance asset is available to link.".to_owned());
    }
    None
}

pub fn link_input_error(
    finance_asset_id: &str,
    finance_asset_version: i64,
    reason: &str,
) -> Option<&'static str> {
    if finance_asset_id.trim().is_empty() || finance_asset_version < 1 {
        Some("Choose a Finance asset.")
    } else if !(3..=2000).contains(&reason.trim().chars().count()) {
        Some("Enter a reason between 3 and 2000 characters.")
    } else {
        None
    }
}

pub fn link_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-link-finance-{nonce}"))
    } else {
        None
    }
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
        .filter(|node| {
            node.kind == "department"
                && node.branch_id.as_deref() == Some(branch_id)
        })
        .collect()
}

pub fn create_finance_options(view: &AssetWorkspaceView) -> Vec<&FinanceOption> {
    view.finance_options
        .iter()
        .filter(|option| option.status == "in_service")
        .collect()
}

pub fn create_blocker(view: &AssetWorkspaceView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to register assets in this workspace.".to_owned(),
        );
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

pub fn work_is_owner(view: &WorkDetailView) -> bool {
    !view.actor_id.trim().is_empty() && view.work.owner_id == view.actor_id
}

pub fn work_can_act(view: &WorkDetailView) -> bool {
    view.can_create
        && (view.work.can_review || (work_is_owner(view) && view.work.owner_eligible))
}

pub fn work_allowed_actions(state: &str) -> Vec<&'static str> {
    match state {
        "open" | "scheduled" => vec!["schedule", "start", "cancel"],
        "in_progress" => vec!["block", "issue-part", "complete", "cancel"],
        "blocked" => vec!["resume", "cancel"],
        _ => Vec::new(),
    }
}

pub fn work_after_status(action: &str) -> &'static str {
    match action {
        "schedule" => "scheduled",
        "start" | "resume" | "issue-part" => "in_progress",
        "block" => "blocked",
        "complete" => "completed",
        "cancel" => "cancelled",
        _ => "",
    }
}

pub fn work_action_label(action: &str) -> &'static str {
    match action {
        "schedule" => "Schedule work",
        "start" => "Start work",
        "block" => "Block work",
        "resume" => "Resume work",
        "issue-part" => "Issue spare parts",
        "complete" => "Complete work",
        "cancel" => "Cancel work",
        _ => "Record action",
    }
}

pub fn work_action_blocker(view: &WorkDetailView, action: &str) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to change work in this workspace.".to_owned(),
        );
    }
    if view.work.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if !work_can_act(view) {
        return Some(
            "Only the current owner or an eligible reviewer can perform this action."
                .to_owned(),
        );
    }
    if !work_allowed_actions(&view.work.state).contains(&action) {
        return Some(format!(
            "Work in state {} cannot be {}. Refresh to review the current work.",
            view.work.state, action
        ));
    }
    None
}

pub fn work_blocker(view: &WorkDetailView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to change work in this workspace.".to_owned(),
        );
    }
    if view.work.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if !work_can_act(view) {
        return Some(
            "Only the current owner or an eligible reviewer can perform this action."
                .to_owned(),
        );
    }
    if work_allowed_actions(&view.work.state).is_empty() {
        return Some(format!(
            "This work is {} and cannot change further.",
            view.work.state
        ));
    }
    None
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

pub fn complete_input_error(
    condition: &str,
    evidence: &str,
    reason: &str,
) -> Option<&'static str> {
    if !matches!(condition, "good" | "degraded" | "unsafe") {
        Some("Choose a resulting condition.")
    } else if !(3..=4000).contains(&evidence.trim().chars().count()) {
        Some("Enter completion evidence between 3 and 4000 characters.")
    } else {
        work_reason_error(reason)
    }
}

pub fn work_key(action: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-work-{action}-{nonce}"))
    } else {
        None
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
    let ms = ((days_from_civil(year, month, day) * 24 + hour) * 60 + minute) * 60_000
        + second * 1000;
    (ms >= 1).then_some(ms)
}

pub fn quantity_milli_of(value: &str) -> Option<i64> {
    const MAX_QUANTITY: i64 = 9_007_199_254_740_991;
    let text = value.trim();
    let (whole_text, fraction_text) = match text.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (text, None),
    };
    if whole_text.is_empty() || !whole_text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let whole: i64 = whole_text.parse().ok()?;
    let fraction: i64 = match fraction_text {
        None => 0,
        Some(fraction) => {
            if fraction.is_empty() || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            if fraction.len() > 3 && fraction[3..].bytes().any(|byte| byte != b'0') {
                return None;
            }
            let mut padded = fraction[..fraction.len().min(3)].to_owned();
            while padded.len() < 3 {
                padded.push('0');
            }
            padded.parse().ok()?
        }
    };
    let milli = whole.checked_mul(1000)?.checked_add(fraction)?;
    (1..=MAX_QUANTITY).contains(&milli).then_some(milli)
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

pub fn spare_choices(view: &WorkDetailView) -> Vec<&SpareStockOption> {
    view.stock
        .iter()
        .filter(|choice| choice.available_milli > 0)
        .collect()
}

pub fn spare_lots_for<'a>(
    view: &'a WorkDetailView,
    choice: &SpareStockOption,
) -> Vec<&'a SpareLotOption> {
    view.lots
        .iter()
        .filter(|lot| {
            lot.warehouse_id == choice.warehouse_id && lot.product_id == choice.product_id
        })
        .collect()
}

pub fn spare_choice_label(choice: &SpareStockOption) -> String {
    join_bits(&[
        &choice.sku,
        &choice.product_name,
        &choice.warehouse_name,
    ]) + &format!(" · {} {}", milli_text(choice.available_milli), choice.unit)
}

pub fn lot_label(lot: &SpareLotOption, unit: &str) -> String {
    let face = if !lot.serial_number.trim().is_empty() {
        lot.serial_number.trim()
    } else if !lot.lot_code.trim().is_empty() {
        lot.lot_code.trim()
    } else {
        lot.lot_id.trim()
    };
    format!("{face} · available {} {unit}", milli_text(lot.quantity_milli))
}

pub fn consumption_row(consumption: &Consumption) -> Row {
    Row {
        id: consumption.id.clone(),
        title: join_bits(&[
            &consumption.product_name,
            &milli_text(consumption.quantity_milli),
        ]),
        sub: consumption.journal_status.clone(),
        amount: money(consumption.value_minor, &consumption.currency),
    }
}

pub fn issue_blocker(view: &WorkDetailView) -> Option<String> {
    if let Some(blocker) = work_action_blocker(view, "issue-part") {
        return Some(blocker);
    }
    if spare_choices(view).is_empty() {
        return Some(
            "No available spare stock. Receive or reserve the required parts before issuing them."
                .to_owned(),
        );
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn issue_input_error(
    view: &WorkDetailView,
    warehouse_id: &str,
    product_id: &str,
    quantity: &str,
    entry_date: &str,
    allocations: &[(String, String)],
    reason: &str,
) -> Option<&'static str> {
    let choice = view.stock.iter().find(|choice| {
        choice.warehouse_id == warehouse_id.trim() && choice.product_id == product_id.trim()
    });
    let Some(choice) = choice else {
        return Some("Choose a spare part and warehouse.");
    };
    if choice.available_milli < 1 {
        return Some("Choose an available spare part and warehouse.");
    }
    let Some(amount) = quantity_milli_of(quantity) else {
        return Some("Enter a quantity greater than zero.");
    };
    if amount > choice.available_milli {
        return Some("The quantity exceeds available spare stock.");
    }
    if !valid_date(entry_date.trim()) {
        return Some("Enter a real date in YYYY-MM-DD form.");
    }
    if allocations.len() > 200 {
        return Some("Allocate at most 200 lots.");
    }
    let mut allocated: i64 = 0;
    for (index, (lot_id, lot_quantity)) in allocations.iter().enumerate() {
        if lot_quantity.trim().is_empty() {
            continue;
        }
        let lot_id = lot_id.trim();
        if allocations[..index]
            .iter()
            .any(|(seen, _)| seen.trim() == lot_id)
        {
            return Some("Allocate each lot once.");
        }
        let Some(lot) = view.lots.iter().find(|lot| {
            lot.lot_id == lot_id
                && lot.warehouse_id == choice.warehouse_id
                && lot.product_id == choice.product_id
        }) else {
            return Some("Choose lots from the selected warehouse and product.");
        };
        let Some(lot_amount) = quantity_milli_of(lot_quantity) else {
            return Some("Enter a lot quantity greater than zero, or leave it empty.");
        };
        if lot_amount > lot.quantity_milli {
            return Some("A lot quantity exceeds the available lot balance.");
        }
        allocated += lot_amount;
    }
    if choice.tracking_mode != "none" {
        if spare_lots_for(view, choice).is_empty() {
            return Some("No eligible lot or serial is available for the selected part.");
        }
        if allocated != amount {
            return Some("Allocate the full issued quantity to the selected lots or serials.");
        }
    }
    work_reason_error(reason)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkIntent {
    Change(&'static str, WorkChangeRequest),
    Schedule(ScheduleRequest),
    Complete(CompleteRequest),
    IssuePart(IssuePartRequest),
}

impl WorkIntent {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Change(action, _) => action,
            Self::Schedule(_) => "schedule",
            Self::Complete(_) => "complete",
            Self::IssuePart(_) => "issue-part",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Change(_, request) => request.expected_version,
            Self::Schedule(request) => request.expected_version,
            Self::Complete(request) => request.expected_version,
            Self::IssuePart(request) => request.expected_version,
        }
    }
}

pub fn same_work_intent(held: &WorkIntent, candidate: &WorkIntent) -> bool {
    match (held, candidate) {
        (WorkIntent::Change(a1, r1), WorkIntent::Change(a2, r2)) => {
            a1 == a2
                && r1.expected_version == r2.expected_version
                && r1.reason.trim() == r2.reason.trim()
        }
        (WorkIntent::Schedule(r1), WorkIntent::Schedule(r2)) => {
            r1.expected_version == r2.expected_version
                && r1.owner_id.trim() == r2.owner_id.trim()
                && r1.scheduled_at == r2.scheduled_at
                && r1.reason.trim() == r2.reason.trim()
        }
        (WorkIntent::Complete(r1), WorkIntent::Complete(r2)) => {
            r1.expected_version == r2.expected_version
                && r1.resulting_condition == r2.resulting_condition
                && r1.evidence.trim() == r2.evidence.trim()
                && r1.reason.trim() == r2.reason.trim()
        }
        (WorkIntent::IssuePart(r1), WorkIntent::IssuePart(r2)) => {
            r1.expected_version == r2.expected_version
                && r1.warehouse_id.trim() == r2.warehouse_id.trim()
                && r1.product_id.trim() == r2.product_id.trim()
                && r1.quantity_milli == r2.quantity_milli
                && r1.entry_date.trim() == r2.entry_date.trim()
                && r1.reason.trim() == r2.reason.trim()
                && r1.allocations.len() == r2.allocations.len()
                && r1.allocations.iter().zip(r2.allocations.iter()).all(|(a, b)| {
                    a.lot_id.trim() == b.lot_id.trim()
                        && a.quantity_milli == b.quantity_milli
                        && a.balance_version == b.balance_version
                })
        }
        _ => false,
    }
}

pub fn create_work_blocker(view: &WorkWorkspaceView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to open work in this workspace.".to_owned(),
        );
    }
    if view.assets.is_empty() {
        return Some("No available asset can take new work right now.".to_owned());
    }
    if view.people.is_empty() {
        return Some("No active people are available as work owner.".to_owned());
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn create_work_input_error(
    asset_id: &str,
    asset_version: i64,
    title: &str,
    priority: &str,
    owner_id: &str,
    scheduled_text: &str,
    reason: &str,
) -> Option<&'static str> {
    if asset_id.trim().is_empty() || asset_version < 1 {
        Some("Choose an asset.")
    } else if !(3..=160).contains(&title.trim().chars().count()) {
        Some("Enter a title between 3 and 160 characters.")
    } else if !matches!(priority, "normal" | "high" | "critical") {
        Some("Choose a priority.")
    } else if owner_id.trim().is_empty() {
        Some("Choose an owner.")
    } else if !scheduled_text.trim().is_empty() && work_datetime_ms(scheduled_text).is_none() {
        Some("Enter a valid scheduled time, or leave it empty.")
    } else {
        work_reason_error(reason)
    }
}

pub fn same_create_work(held: &CreateWorkRequest, candidate: &CreateWorkRequest) -> bool {
    held.asset_id.trim() == candidate.asset_id.trim()
        && held.asset_version == candidate.asset_version
        && held.title.trim() == candidate.title.trim()
        && held.priority == candidate.priority
        && held.owner_id.trim() == candidate.owner_id.trim()
        && held.scheduled_at == candidate.scheduled_at
        && held.reason.trim() == candidate.reason.trim()
}

pub fn work_asset_label(option: &WorkAssetOption) -> String {
    join_bits(&[&option.code, &option.name])
}

pub fn plan_row(plan: &Plan) -> Row {
    Row {
        id: plan.id.clone(),
        title: join_bits(&[&plan.asset_code, &plan.title]),
        sub: join_bits(&[
            "Preventive",
            &format!("every {} days", plan.interval_days),
            &plan.time_zone,
            &plan.priority,
            &plan.state,
        ]),
        amount: String::new(),
    }
}

pub fn plan_rows(page: &PlanPage) -> Vec<Row> {
    page.items.iter().map(plan_row).collect()
}

pub fn plan_is_owner(view: &PlanDetailView) -> bool {
    !view.actor_id.trim().is_empty() && view.plan.owner_id == view.actor_id
}

pub fn plan_allowed_actions(view: &PlanDetailView) -> Vec<&'static str> {
    if !view.can_write || view.plan.state == "cancelled" {
        return Vec::new();
    }
    let mut actions = Vec::new();
    let actor_known = !view.actor_id.trim().is_empty();
    if view.can_review
        && matches!(view.plan.state.as_str(), "draft" | "paused")
        && actor_known
        && view.plan.edited_by != view.actor_id
        && view.plan.owner_eligible
    {
        actions.push("activate");
    }
    if view.plan.state == "active" && (plan_is_owner(view) || view.can_review) {
        actions.push("generate");
    }
    if view.can_review && view.plan.state == "active" {
        actions.push("pause");
    }
    if view.can_review {
        actions.push("cancel");
    }
    actions
}

pub fn plan_after_status(action: &str) -> &'static str {
    match action {
        "activate" | "generate" => "active",
        "pause" => "paused",
        "cancel" => "cancelled",
        _ => "",
    }
}

pub fn plan_action_label(action: &str) -> &'static str {
    match action {
        "activate" => "Review and activate",
        "generate" => "Generate due work",
        "pause" => "Pause for revision",
        "cancel" => "Cancel future occurrences",
        _ => "Record action",
    }
}

pub fn plan_action_blocker(view: &PlanDetailView, action: &str) -> Option<String> {
    if !view.can_write {
        return Some(
            "You don't have permission to change preventive plans in this workspace.".to_owned(),
        );
    }
    if view.plan.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if plan_allowed_actions(view).contains(&action) {
        return None;
    }
    Some(match action {
        "activate" => {
            "Only an eligible reviewer other than the editor can activate this plan, and the assigned owner must still be eligible."
                .to_owned()
        }
        "generate" => {
            "Only the assigned owner or an eligible reviewer can generate due work from an active plan."
                .to_owned()
        }
        "pause" => "Only an eligible reviewer can pause an active plan.".to_owned(),
        "cancel" => "Only an eligible reviewer can cancel this plan.".to_owned(),
        _ => format!(
            "Plan in state {} cannot be {}. Refresh to review the current plan.",
            view.plan.state, action
        ),
    })
}

pub fn plan_blocker(view: &PlanDetailView) -> Option<String> {
    if !view.can_write {
        return Some(
            "You don't have permission to change preventive plans in this workspace.".to_owned(),
        );
    }
    if view.plan.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if view.plan.state == "cancelled" {
        return Some("This plan is cancelled and cannot change further.".to_owned());
    }
    if plan_allowed_actions(view).is_empty() {
        return Some(
            "No plan action is available for your role in the plan's current state.".to_owned(),
        );
    }
    None
}

pub fn revise_blocker(view: &PlanDetailView) -> Option<String> {
    if !view.can_write {
        return Some(
            "You don't have permission to revise preventive plans in this workspace.".to_owned(),
        );
    }
    if view.plan.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again."
                .to_owned(),
        );
    }
    if !matches!(view.plan.state.as_str(), "draft" | "paused") {
        return Some(
            "Only a draft or paused plan can be revised. Pause this plan before revising its definition."
                .to_owned(),
        );
    }
    let actor_known = !view.actor_id.trim().is_empty();
    if !((actor_known && view.plan.created_by == view.actor_id) || view.can_review) {
        return Some(
            "Only the plan requester or an eligible reviewer can revise this plan.".to_owned(),
        );
    }
    if !view.asset_version.is_some_and(|version| version >= 1) {
        return Some(
            "This plan has no current asset version to revise against. Refresh and try again."
                .to_owned(),
        );
    }
    None
}

pub fn create_plan_blocker(view: &WorkWorkspaceView) -> Option<String> {
    if !view.can_create {
        return Some(
            "You don't have permission to create preventive plans in this workspace.".to_owned(),
        );
    }
    if view.assets.is_empty() {
        return Some("No available asset can take a preventive plan right now.".to_owned());
    }
    if view.people.is_empty() {
        return Some("No active people are available as plan owner.".to_owned());
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn plan_save_input_error(
    asset_id: &str,
    asset_version: i64,
    title: &str,
    priority: &str,
    owner_id: &str,
    interval_text: &str,
    first_due_text: &str,
    time_zone: &str,
    lead_text: &str,
    reason: &str,
) -> Option<&'static str> {
    if asset_id.trim().is_empty() || asset_version < 1 {
        Some("Choose an asset.")
    } else if !(3..=160).contains(&title.trim().chars().count()) {
        Some("Enter a title between 3 and 160 characters.")
    } else if !matches!(priority, "normal" | "high" | "critical") {
        Some("Choose a priority.")
    } else if owner_id.trim().is_empty() {
        Some("Choose an owner.")
    } else if !matches!(interval_text.trim().parse::<i64>(), Ok(value) if (1..=3650).contains(&value)) {
        Some("Enter a repeat interval between 1 and 3650 days.")
    } else if work_datetime_ms(first_due_text).is_none() {
        Some("Enter a valid first due time.")
    } else if !(1..=80).contains(&time_zone.trim().chars().count()) {
        Some("Enter a plan time zone.")
    } else if !matches!(lead_text.trim().parse::<i64>(), Ok(value) if (0..=60).contains(&value)) {
        Some("Enter a planning window between 0 and 60 days.")
    } else {
        work_reason_error(reason)
    }
}

pub fn plan_key(action: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-plan-{action}-{nonce}"))
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanIntent {
    Change(&'static str, PlanChangeRequest),
}

impl PlanIntent {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Change(action, _) => action,
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Change(_, request) => request.expected_version,
        }
    }
}

pub fn same_plan_intent(held: &PlanIntent, candidate: &PlanIntent) -> bool {
    match (held, candidate) {
        (PlanIntent::Change(a1, r1), PlanIntent::Change(a2, r2)) => {
            a1 == a2
                && r1.expected_version == r2.expected_version
                && r1.reason.trim() == r2.reason.trim()
        }
    }
}

pub fn same_create_plan(
    held: &CreatePlanRequest,
    candidate: &CreatePlanRequest,
) -> bool {
    held.asset_id.trim() == candidate.asset_id.trim()
        && held.asset_version == candidate.asset_version
        && held.title.trim() == candidate.title.trim()
        && held.priority == candidate.priority
        && held.owner_id.trim() == candidate.owner_id.trim()
        && held.interval_days == candidate.interval_days
        && held.first_due_at == candidate.first_due_at
        && held.time_zone.trim() == candidate.time_zone.trim()
        && held.lead_days == candidate.lead_days
        && held.reason.trim() == candidate.reason.trim()
}

pub fn same_revise_plan(
    held: &RevisePlanRequest,
    candidate: &RevisePlanRequest,
) -> bool {
    held.expected_version == candidate.expected_version
        && held.asset_id.trim() == candidate.asset_id.trim()
        && held.asset_version == candidate.asset_version
        && held.title.trim() == candidate.title.trim()
        && held.priority == candidate.priority
        && held.owner_id.trim() == candidate.owner_id.trim()
        && held.interval_days == candidate.interval_days
        && held.first_due_at == candidate.first_due_at
        && held.time_zone.trim() == candidate.time_zone.trim()
        && held.lead_days == candidate.lead_days
        && held.reason.trim() == candidate.reason.trim()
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
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}", tod / 3600, (tod % 3600) / 60)
}

pub fn custody_row(asset: &Asset) -> Row {
    let label = custody_label(asset);
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.code, &asset.name]),
        sub: join_bits(&[&label, &asset.placement, &asset.state]),
        amount: String::new(),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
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

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "ast-head",
            p { class: "ast-eyebrow", "Assets · {slug}" }
            h1 { class: "ast-title", "{title}" }
        }
    }
}

fn fail_block(error: &AssetsError, retry: Callback<()>) -> Element {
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
                p { class: "ast-muted", "{SIGN_IN_TEXT}" }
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

fn custody_detail(asset: &Asset) -> Element {
    let status = if named(asset) {
        "Custodian named"
    } else {
        "No custodian named"
    };
    let who = if named(asset) {
        asset.custodian.trim()
    } else {
        "Not named on this record"
    };
    let placed = if asset.placement.trim().is_empty() {
        "Not placed"
    } else {
        asset.placement.trim()
    };
    rsx! {
        div { class: "ast-custody", aria_label: "Custody and assignment",
            h3 { class: "ast-h3", "Custody and assignment" }
            span {
                class: if named(asset) { "ast-badge" } else { "ast-badge ast-badge-open" },
                "{status}"
            }
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Custodian" } dd { "{who}" } }
                div { class: "ast-field", dt { "Placement" } dd { "{placed}" } }
                div { class: "ast-field", dt { "State" } dd { "{asset.state}" } }
            }
        }
    }
}

fn custody_detail_view(view: &AssetDetailView) -> Element {
    let asset = &view.asset;
    let has = named_detail(view);
    let status = if has {
        "Custodian named"
    } else {
        "No custodian named"
    };
    let who = if !asset.custodian.trim().is_empty() {
        asset.custodian.trim()
    } else if has {
        "Custodian recorded — name unavailable"
    } else {
        "Not named on this record"
    };
    let finance = if view.finance_asset_id.trim().is_empty() {
        "Not linked"
    } else {
        view.finance_asset_id.trim()
    };
    let placed = if asset.placement.trim().is_empty() {
        "Not placed"
    } else {
        asset.placement.trim()
    };
    rsx! {
        div { class: "ast-custody", aria_label: "Custody and assignment",
            h3 { class: "ast-h3", "Custody and assignment" }
            span {
                class: if has { "ast-badge" } else { "ast-badge ast-badge-open" },
                "{status}"
            }
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Custodian" } dd { "{who}" } }
                div { class: "ast-field", dt { "Placement" } dd { "{placed}" } }
                div { class: "ast-field", dt { "State" } dd { "{asset.state}" } }
                div { class: "ast-field", dt { "Finance asset" } dd { "{finance}" } }
                div { class: "ast-field", dt { "Version" } dd { "{view.version}" } }
            }
        }
    }
}

fn asset_detail_view(view: &AssetDetailView) -> Element {
    let asset = &view.asset;
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Code" } dd { "{asset.code}" } }
                div { class: "ast-field", dt { "Name" } dd { "{asset.name}" } }
                div { class: "ast-field", dt { "Category" } dd { "{asset.category}" } }
                div { class: "ast-field", dt { "Condition" } dd { "{asset.condition}" } }
                div { class: "ast-field", dt { "Cost" } dd { "{money(asset.cost_minor, &asset.currency)}" } }
            }
            {custody_detail_view(view)}
        }
    }
}

#[derive(Clone)]
struct AssignPort(Arc<dyn AssetsPort>);

impl PartialEq for AssignPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn AssignCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    AssignCustody(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn AssignCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    let mut placement = use_signal(String::new);
    let mut custodian = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PlaceRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.place_asset(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == view.asset.id && held.expected_version.checked_add(1) == Some(done.version) && done.status == "in_service" => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let placement_now = placement.read().clone();
    let custodian_now = custodian.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        placement.set(String::new());
        custodian.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = place_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Assign custody",
                h3 { class: "ast-h3", "Assign custody" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Assign custody",
            h3 { class: "ast-h3", "Assign custody" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Assignment recorded" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated custody detail." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Placing this asset records the custodian and placement. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-placement",
                    "Placement"
                    input {
                        id: "ast-placement",
                        class: "ast-input",
                        value: "{placement_now}",
                        oninput: move |event| placement.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-custodian",
                    "Custodian"
                    select {
                        id: "ast-custodian",
                        class: "ast-input",
                        value: "{custodian_now}",
                        onchange: move |event| custodian.set(event.value()),
                        option { value: "", "Choose a custodian" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-reason",
                    "Reason"
                    textarea {
                        id: "ast-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let placement_text = placement.read().clone();
                        let custodian_text = custodian.read().clone();
                        let reason_text = reason.read().clone();
                        match place_input_error(&placement_text, &custodian_text, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    match place_intent_error(
                                        &held,
                                        &placement_text,
                                        &custodian_text,
                                        &reason_text,
                                        view_for_submit.version,
                                    ) {
                                        Some(message) => {
                                            validation.set(Some(message.to_owned()))
                                        }
                                        None => {
                                            validation.set(None);
                                            let mut s = submit;
                                            s.restart();
                                        }
                                    }
                                } else {
                                    validation.set(None);
                                    let request = PlaceRequest {
                                        expected_version: view_for_submit.version,
                                        placement: placement_text.trim().to_owned(),
                                        custodian_id: custodian_text.trim().to_owned(),
                                        reason: reason_text.trim().to_owned(),
                                        idempotency_key: place_key(
                                            &view_for_submit.asset.id,
                                            view_for_submit.version,
                                            &placement_text,
                                            &custodian_text,
                                            &reason_text,
                                        ),
                                    };
                                    intent.set(Some(request));
                                    let mut s = submit;
                                    s.restart();
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record assignment" }
                }
            }
        }
    }
}

#[component]
fn RetireCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    approve: bool,
    on_saved: Callback<()>,
) -> Element {
    RetireCustody(port.0, view, approve, on_saved)
}

#[allow(non_snake_case)]
fn RetireCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    approve: bool,
    on_saved: Callback<()>,
) -> Element {
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<RetireRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => {
                    if approve {
                        p.approve_retirement(&submit_id, &request).await.map(Some)
                    } else {
                        p.request_retirement(&submit_id, &request).await.map(Some)
                    }
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == view.asset.id && held.expected_version.checked_add(1) == Some(done.version) && done.status == if approve { "retired" } else { "retirement_pending" } => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let pending = view.asset.state == "retirement_pending";
    let title = if approve {
        "Approve retirement"
    } else if pending {
        "Review updated retirement request"
    } else {
        "Request retirement"
    };
    let intro = if approve {
        "Approving retirement retires this asset and clears its placement and custodian. For assets with cost, Finance disposal must already be posted. Your permission is checked again when it is recorded."
    } else if pending {
        "Review the current asset before renewing. Enter the current reason and evidence. A different authorized reviewer must approve the renewed request."
    } else {
        "Requesting retirement starts review of this asset. The custodian stays named until a reviewer approves. Your permission is checked again when it is recorded."
    };
    let view_for_submit = view.clone();
    let reason_id = if approve {
        "ast-approve-reason"
    } else {
        "ast-retire-reason"
    };
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let blocker = if approve {
        approve_blocker(&view)
    } else {
        retire_blocker(&view)
    };
    if let Some(blocker) = &blocker {
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "{title}",
            h3 { class: "ast-h3", "{title}" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", if approve { "Retirement approved" } else { "Retirement requested" } }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "{intro}" }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_id}",
                    "Reason and evidence"
                    textarea {
                        id: "{reason_id}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        match retire_input_error(&reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted retirement change first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match retire_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(RetireRequest {
                                                expected_version: view_for_submit.version,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting {
                        "Recording…"
                    } else if approve {
                        "Approve retirement"
                    } else if pending {
                        "Send updated request"
                    } else {
                        "Send retirement request"
                    }
                }
            }
        }
    }
}

#[component]
fn ConditionCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    ConditionCustody(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn ConditionCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    let initial = if matches!(view.asset.condition.as_str(), "good" | "degraded" | "unsafe") {
        view.asset.condition.clone()
    } else {
        "good".to_owned()
    };
    let mut condition = use_signal(move || initial.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<ConditionRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.record_condition(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == view.asset.id && held.expected_version.checked_add(1) == Some(done.version) && done.status == view.asset.state => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let condition_now = condition.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = condition_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Record condition",
                h3 { class: "ast-h3", "Record condition" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Record condition",
            h3 { class: "ast-h3", "Record condition" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Condition recorded" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Recording condition updates this asset's condition without changing its custodian or placement. Marking an asset unsafe blocks custody assignment until its condition is resolved. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-condition",
                    "Condition"
                    select {
                        id: "ast-condition",
                        class: "ast-input",
                        value: "{condition_now}",
                        onchange: move |event| condition.set(event.value()),
                        option { value: "good", "Good" }
                        option { value: "degraded", "Degraded" }
                        option { value: "unsafe", "Unsafe" }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-condition-reason",
                    "Reason and evidence"
                    textarea {
                        id: "ast-condition-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let condition_text = condition.read().clone();
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        match condition_input_error(&condition_text, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.condition != condition_text
                                        || held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted condition change first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match condition_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(ConditionRequest {
                                                expected_version: view_for_submit.version,
                                                condition: condition_text,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record condition" }
                }
            }
        }
    }
}


#[component]
fn LinkCustodyPanel(
    port: AssignPort,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    LinkCustody(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn LinkCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetDetailView,
    on_saved: Callback<()>,
) -> Element {
    let mut finance = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<LinkFinanceRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.asset.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.link_finance(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == view.asset.id && held.expected_version.checked_add(1) == Some(done.version) && done.status == view.asset.state => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let finance_now = finance.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        finance.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = link_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Link Finance asset",
                h3 { class: "ast-h3", "Link Finance asset" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    let candidates = link_candidates(&view);
    rsx! {
        div { class: "ast-assign", aria_label: "Link Finance asset",
            h3 { class: "ast-h3", "Link Finance asset" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Finance asset linked" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated record." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Linking records a recognized Finance asset against this physical asset. The recorded Finance asset cannot be replaced. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-finance-asset",
                    "Finance asset"
                    select {
                        id: "ast-finance-asset",
                        class: "ast-input",
                        value: "{finance_now}",
                        onchange: move |event| finance.set(event.value()),
                        option { value: "", "Choose a Finance asset" }
                        for option in candidates.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{finance_label(option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-link-reason",
                    "Reason and evidence"
                    textarea {
                        id: "ast-link-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let finance_text = finance.read().clone();
                        let reason_text = reason.read().clone();
                        let trimmed = reason_text.trim().to_owned();
                        let candidate = finance_candidate(&view_for_submit, &finance_text);
                        let candidate_id = candidate
                            .map(|option| option.id.clone())
                            .unwrap_or_default();
                        let candidate_version =
                            candidate.map(|option| option.version).unwrap_or(0);
                        match link_input_error(&candidate_id, candidate_version, &reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                if let Some(held) = intent.read().clone() {
                                    if held.finance_asset_id != candidate_id
                                        || held.finance_asset_version != candidate_version
                                        || held.reason.trim() != trimmed
                                        || held.expected_version != view_for_submit.version
                                    {
                                        validation.set(Some(
                                            "Retry the submitted Finance link first, or refresh the record to start again.".to_owned(),
                                        ));
                                    } else {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    }
                                } else {
                                    match link_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(LinkFinanceRequest {
                                                expected_version: view_for_submit.version,
                                                finance_asset_id: candidate_id,
                                                finance_asset_version: candidate_version,
                                                reason: trimmed,
                                                idempotency_key: key,
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the record and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Link Finance asset" }
                }
            }
        }
    }
}

#[component]
fn RegisterCustodyPanel(
    port: AssignPort,
    view: AssetWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    RegisterCustody(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn RegisterCustody(
    port: Arc<dyn AssetsPort>,
    view: AssetWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut branch = use_signal(String::new);
    let mut department = use_signal(String::new);
    let mut code = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut category = use_signal(String::new);
    let mut currency = use_signal(|| "THB".to_owned());
    let mut cost = use_signal(|| "0.00".to_owned());
    let mut finance = use_signal(String::new);
    let mut acquired = use_signal(String::new);
    let mut warranty = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_asset(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == format!("asset-{}", held.idempotency_key) && done.version == 1 && done.status == "registered" => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "asset command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let branches = create_branches(&view);
    let branch_now = branch.read().clone();
    let departments = create_departments(&view, &branch_now);
    let finance_options = create_finance_options(&view);
    let department_now = department.read().clone();
    let code_now = code.read().clone();
    let name_now = name.read().clone();
    let category_now = category.read().clone();
    let currency_now = currency.read().clone();
    let cost_now = cost.read().clone();
    let finance_now = finance.read().clone();
    let acquired_now = acquired.read().clone();
    let warranty_now = warranty.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let branch_id = format!("{prefix}-branch");
    let department_id = format!("{prefix}-department");
    let code_id = format!("{prefix}-code");
    let name_id = format!("{prefix}-name");
    let category_id = format!("{prefix}-category");
    let currency_id = format!("{prefix}-currency");
    let cost_id = format!("{prefix}-cost");
    let finance_id = format!("{prefix}-finance");
    let acquired_id = format!("{prefix}-acquired");
    let warranty_id = format!("{prefix}-warranty");
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        branch.set(String::new());
        department.set(String::new());
        code.set(String::new());
        name.set(String::new());
        category.set(String::new());
        currency.set("THB".to_owned());
        cost.set("0.00".to_owned());
        finance.set(String::new());
        acquired.set(String::new());
        warranty.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = create_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Register asset",
                h3 { class: "ast-h3", "Register asset" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Register asset",
            h3 { class: "ast-h3", "Register asset" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Asset registered" }
                    p { class: "ast-muted", "Asset {done.id} is now version {done.version} ({done.status}). Reload to review the updated register." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Registering creates the asset in the selected branch. A chosen Finance asset must already be recognized and in service with the same cost and currency. Your permission is checked again when it is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh register"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{branch_id}",
                    "Branch"
                    select {
                        id: "{branch_id}",
                        class: "ast-input",
                        value: "{branch_now}",
                        onchange: move |event| {
                            branch.set(event.value());
                            department.set(String::new());
                        },
                        option { value: "", "Choose a branch" }
                        for node in branches.clone() {
                            option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{department_id}",
                    "Department"
                    select {
                        id: "{department_id}",
                        class: "ast-input",
                        value: "{department_now}",
                        onchange: move |event| department.set(event.value()),
                        option { value: "", "No department" }
                        for node in departments.clone() {
                            option { key: "{node.id}", value: "{node.id}", "{node.display_name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{code_id}",
                    "Asset code"
                    input {
                        id: "{code_id}",
                        class: "ast-input",
                        value: "{code_now}",
                        oninput: move |event| code.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{name_id}",
                    "Name"
                    input {
                        id: "{name_id}",
                        class: "ast-input",
                        value: "{name_now}",
                        oninput: move |event| name.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{category_id}",
                    "Category"
                    input {
                        id: "{category_id}",
                        class: "ast-input",
                        value: "{category_now}",
                        oninput: move |event| category.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{currency_id}",
                    "Currency"
                    input {
                        id: "{currency_id}",
                        class: "ast-input",
                        value: "{currency_now}",
                        oninput: move |event| currency.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{cost_id}",
                    "Acquisition cost"
                    input {
                        id: "{cost_id}",
                        class: "ast-input",
                        value: "{cost_now}",
                        oninput: move |event| cost.set(event.value()),
                    }
                }
                if view.can_link_finance {
                    label { class: "ast-form-label", r#for: "{finance_id}",
                        "Recognized Finance asset (optional)"
                        select {
                            id: "{finance_id}",
                            class: "ast-input",
                            value: "{finance_now}",
                            onchange: move |event| finance.set(event.value()),
                            option { value: "", "Link after registration" }
                            for option in finance_options.clone() {
                                option { key: "{option.id}", value: "{option.id}", "{finance_label(option)}" }
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{acquired_id}",
                    "Acquired date"
                    input {
                        id: "{acquired_id}",
                        class: "ast-input",
                        type: "date",
                        value: "{acquired_now}",
                        oninput: move |event| acquired.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{warranty_id}",
                    "Warranty end (optional)"
                    input {
                        id: "{warranty_id}",
                        class: "ast-input",
                        type: "date",
                        value: "{warranty_now}",
                        oninput: move |event| warranty.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let branch_text = branch.read().clone();
                        let department_text = department.read().clone().trim().to_owned();
                        let code_text = code.read().clone();
                        let name_text = name.read().clone();
                        let category_text = category.read().clone();
                        let currency_text = currency.read().clone();
                        let cost_text = cost.read().clone();
                        let finance_text = finance.read().clone();
                        let acquired_text = acquired.read().clone();
                        let warranty_text = warranty.read().clone();
                        let candidate = view_for_submit
                            .finance_options
                            .iter()
                            .find(|option| option.id == finance_text.trim());
                        let candidate_id = candidate
                            .map(|option| option.id.clone())
                            .unwrap_or_default();
                        let candidate_version =
                            candidate.map(|option| option.version).unwrap_or(0);
                        match create_input_error(
                            &branch_text,
                            &code_text,
                            &name_text,
                            &category_text,
                            &currency_text,
                            &cost_text,
                            &acquired_text,
                            &warranty_text,
                            &candidate_id,
                            candidate_version,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let next = CreateRequest {
                                    branch_id: branch_text.trim().to_owned(),
                                    department_id: (!department_text.is_empty())
                                        .then_some(department_text.clone()),
                                    code: code_text.trim().to_owned(),
                                    name: name_text.trim().to_owned(),
                                    category: category_text.trim().to_owned(),
                                    currency: currency_text.trim().to_owned(),
                                    cost: cost_text.trim().to_owned(),
                                    acquired_date: acquired_text.trim().to_owned(),
                                    warranty_end: (!warranty_text.trim().is_empty())
                                        .then_some(warranty_text.trim().to_owned()),
                                    finance_asset_id: (!candidate_id.is_empty())
                                        .then_some(candidate_id.clone()),
                                    finance_asset_version: (candidate_version >= 1)
                                        .then_some(candidate_version),
                                    idempotency_key: String::new(),
                                };
                                if let Some(held) = intent.read().clone() {
                                    let same = held.branch_id == next.branch_id
                                        && held.department_id == next.department_id
                                        && held.code == next.code
                                        && held.name == next.name
                                        && held.category == next.category
                                        && held.currency == next.currency
                                        && held.cost == next.cost
                                        && held.acquired_date == next.acquired_date
                                        && held.warranty_end == next.warranty_end
                                        && held.finance_asset_id == next.finance_asset_id
                                        && held.finance_asset_version
                                            == next.finance_asset_version;
                                    if same {
                                        validation.set(None);
                                        let mut s = submit;
                                        s.restart();
                                    } else {
                                        validation.set(Some(
                                            "Retry the submitted registration first, or refresh the register to start again.".to_owned(),
                                        ));
                                    }
                                } else {
                                    match create_key() {
                                        Some(key) => {
                                            validation.set(None);
                                            intent.set(Some(CreateRequest {
                                                idempotency_key: key,
                                                ..next
                                            }));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        None => validation.set(Some(
                                            "This action could not be prepared securely. Refresh the register and try again.".to_owned(),
                                        )),
                                    }
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Register asset" }
                }
            }
        }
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
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", tod / 3600, (tod % 3600) / 60)
}

pub fn scheduled_label(work: &Work) -> String {
    scheduled_text(work.scheduled_at)
}

fn work_detail_view(view: &WorkDetailView) -> Element {
    let work = &view.work;
    let asset_label = join_bits(&[&work.asset_code, &work.asset_name]);
    let owner_label = if work.owner.trim().is_empty() {
        work.owner_id.trim()
    } else {
        work.owner.trim()
    };
    let scheduled = scheduled_text(work.scheduled_at);
    let consumption_rows: Vec<Row> = view.consumptions.iter().map(consumption_row).collect();
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Title" } dd { "{work.title}" } }
                div { class: "ast-field", dt { "Asset" } dd { "{asset_label}" } }
                div { class: "ast-field", dt { "Priority" } dd { "{work.priority}" } }
                div { class: "ast-field", dt { "State" } dd { "{work.state}" } }
                div { class: "ast-field", dt { "Owner" } dd { "{owner_label}" } }
                div { class: "ast-field", dt { "Scheduled" } dd { "{scheduled}" } }
                div { class: "ast-field", dt { "Version" } dd { "{work.version}" } }
            }
            h3 { class: "ast-h3", "History" }
            if view.history.is_empty() {
                p { class: "ast-muted", "No history yet." }
            }
            div { class: "ast-rows",
                for event in view.history.clone() {
                    div { key: "work-event-{event.version}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{event.action} · {event.status}" }
                            span { class: "ast-row-sub", "{event.reason}" }
                        }
                        span { class: "ast-row-amount", "v{event.version}" }
                    }
                }
            }
            h3 { class: "ast-h3", "Spare parts issued" }
            if consumption_rows.is_empty() {
                p { class: "ast-muted", "No spare parts issued yet." }
            }
            div { class: "ast-rows",
                for row in consumption_rows.clone() {
                    div { key: "consumption-{row.id}", class: "ast-row",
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
}

fn spare_key(choice: &SpareStockOption) -> String {
    format!("{}\u{1f}{}", choice.warehouse_id, choice.product_id)
}

fn spare_ids(key: &str) -> (String, String) {
    match key.split_once('\u{1f}') {
        Some((warehouse_id, product_id)) => (warehouse_id.to_owned(), product_id.to_owned()),
        None => (String::new(), String::new()),
    }
}

#[component]
fn WorkActionPanel(
    port: AssignPort,
    view: WorkDetailView,
    on_saved: Callback<()>,
) -> Element {
    WorkActions(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn WorkActions(
    port: Arc<dyn AssetsPort>,
    view: WorkDetailView,
    on_saved: Callback<()>,
) -> Element {
    let allowed = work_allowed_actions(&view.work.state);
    let first_action = allowed.first().copied().unwrap_or("").to_owned();
    let mut action = use_signal(|| first_action);
    let mut owner = use_signal(String::new);
    let mut when_text = use_signal(String::new);
    let mut condition = use_signal(|| "good".to_owned());
    let mut evidence = use_signal(String::new);
    let mut spare = use_signal(String::new);
    let mut quantity = use_signal(String::new);
    let mut entry_date = use_signal(String::new);
    let mut lot_quantity = use_signal(HashMap::<String, String>::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<WorkIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.work.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(WorkIntent::Change("start", request)) => {
                    p.start_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Change("block", request)) => {
                    p.block_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Change("resume", request)) => {
                    p.resume_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Change("cancel", request)) => {
                    p.cancel_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Change(_, _)) => {
                    Err(AssetsError::Invalid("Choose an action.".to_owned()))
                }
                Some(WorkIntent::Schedule(request)) => {
                    p.schedule_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::Complete(request)) => {
                    p.complete_work(&submit_id, &request).await.map(Some)
                }
                Some(WorkIntent::IssuePart(request)) => {
                    p.issue_part(&submit_id, &request).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == view.work.id && held.expected_version().checked_add(1) == Some(done.version) && done.status == work_after_status(held.action()) => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "work command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let action_now = action.read().clone();
    let owner_now = owner.read().clone();
    let when_now = when_text.read().clone();
    let condition_now = condition.read().clone();
    let evidence_now = evidence.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let spare_now = spare.read().clone();
    let quantity_now = quantity.read().clone();
    let entry_date_now = entry_date.read().clone();
    let choices = spare_choices(&view);
    let chosen = choices
        .iter()
        .find(|choice| spare_key(choice) == spare_now)
        .or_else(|| choices.first())
        .map(|choice| (*choice).clone());
    let chosen_key = chosen.as_ref().map(spare_key).unwrap_or_default();
    let chosen_unit = chosen
        .as_ref()
        .map(|choice| choice.unit.clone())
        .unwrap_or_default();
    let chosen_lots: Vec<SpareLotOption> = chosen
        .as_ref()
        .map(|choice| {
            spare_lots_for(&view, choice)
                .iter()
                .map(|lot| (*lot).clone())
                .collect()
        })
        .unwrap_or_default();
    let lot_quantity_now = lot_quantity.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        owner.set(String::new());
        when_text.set(String::new());
        condition.set("good".to_owned());
        evidence.set(String::new());
        spare.set(String::new());
        quantity.set(String::new());
        entry_date.set(String::new());
        lot_quantity.set(HashMap::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = work_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Work actions",
                h3 { class: "ast-h3", "Work actions" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Work actions",
            h3 { class: "ast-h3", "Work actions" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Work updated" }
                    p { class: "ast-muted", "Work {done.id} is now version {done.version} ({done.status}). Reload to review the updated work order." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Only the current owner or an eligible reviewer can record these actions. Your permission is checked again when the action is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh work order"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-work-action",
                    "Action"
                    select {
                        id: "ast-work-action",
                        class: "ast-input",
                        value: "{action_now}",
                        onchange: move |event| action.set(event.value()),
                        for name in allowed.clone() {
                            option { key: "{name}", value: "{name}", "{work_action_label(name)}" }
                        }
                    }
                }
                if action_now == "schedule" {
                    label { class: "ast-form-label", r#for: "ast-work-owner",
                        "Owner"
                        select {
                            id: "ast-work-owner",
                            class: "ast-input",
                            value: "{owner_now}",
                            onchange: move |event| owner.set(event.value()),
                            option { value: "", "Choose an owner" }
                            for person in view.people.clone() {
                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-work-when",
                        "Scheduled time (UTC)"
                        input {
                            id: "ast-work-when",
                            class: "ast-input",
                            r#type: "datetime-local",
                            value: "{when_now}",
                            oninput: move |event| when_text.set(event.value()),
                        }
                    }
                }
                if action_now == "complete" {
                    label { class: "ast-form-label", r#for: "ast-work-condition",
                        "Resulting condition"
                        select {
                            id: "ast-work-condition",
                            class: "ast-input",
                            value: "{condition_now}",
                            onchange: move |event| condition.set(event.value()),
                            option { value: "good", "Good" }
                            option { value: "degraded", "Degraded" }
                            option { value: "unsafe", "Unsafe" }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-work-evidence",
                        "Completion evidence"
                        textarea {
                            id: "ast-work-evidence",
                            class: "ast-input",
                            rows: 3,
                            value: "{evidence_now}",
                            oninput: move |event| evidence.set(event.value()),
                        }
                    }
                }
                if action_now == "issue-part" {
                    if choices.is_empty() {
                        p { class: "ast-muted", "No available spare stock. Receive or reserve the required parts before issuing them." }
                    } else {
                        label { class: "ast-form-label", r#for: "ast-spare-choice",
                            "Spare and warehouse"
                            select {
                                id: "ast-spare-choice",
                                class: "ast-input",
                                value: "{chosen_key}",
                                onchange: move |event| spare.set(event.value()),
                                for choice in choices.clone() {
                                    option { key: "{spare_key(choice)}", value: "{spare_key(choice)}", "{spare_choice_label(choice)}" }
                                }
                            }
                        }
                        label { class: "ast-form-label", r#for: "ast-spare-quantity",
                            "Quantity"
                            input {
                                id: "ast-spare-quantity",
                                class: "ast-input",
                                value: "{quantity_now}",
                                oninput: move |event| quantity.set(event.value()),
                            }
                        }
                        label { class: "ast-form-label", r#for: "ast-spare-entry-date",
                            "Used on"
                            input {
                                id: "ast-spare-entry-date",
                                class: "ast-input",
                                r#type: "date",
                                value: "{entry_date_now}",
                                oninput: move |event| entry_date.set(event.value()),
                            }
                        }
                        if chosen.as_ref().is_some_and(|choice| choice.tracking_mode != "none") {
                            div {
                                if chosen_lots.is_empty() {
                                    p { class: "ast-muted", "No eligible lot or serial is available." }
                                }
                                for lot in chosen_lots.clone() {
                                    label { class: "ast-form-label", r#for: "ast-lot-{lot.lot_id}",
                                        "{lot_label(&lot, &chosen_unit)}"
                                        input {
                                            id: "ast-lot-{lot.lot_id}",
                                            class: "ast-input",
                                            value: "{lot_quantity_now.get(&lot.lot_id).cloned().unwrap_or_default()}",
                                            oninput: move |event| {
                                                let mut next = lot_quantity.read().clone();
                                                next.insert(lot.lot_id.clone(), event.value());
                                                lot_quantity.set(next);
                                            },
                                        }
                                    }
                                }
                            }
                        }
                        p { class: "ast-muted", "Finance reviews the spare cost before this work can close." }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-work-reason",
                    "Reason"
                    textarea {
                        id: "ast-work-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let chosen = action.read().clone();
                        let reason_text = reason.read().clone();
                        let owner_text = owner.read().clone();
                        let at = work_datetime_ms(&when_text.read()).unwrap_or(0);
                        let condition_text = condition.read().clone();
                        let evidence_text = evidence.read().clone();
                        let version = view_for_submit.work.version;
                        let input_error = match chosen.as_str() {
                            "schedule" => schedule_input_error(&owner_text, at, &reason_text),
                            "complete" => {
                                complete_input_error(&condition_text, &evidence_text, &reason_text)
                            }
                            "issue-part" => {
                                let requested = spare_ids(&spare.read().clone());
                                let effective = view_for_submit
                                    .stock
                                    .iter()
                                    .find(|choice| {
                                        choice.warehouse_id == requested.0
                                            && choice.product_id == requested.1
                                    })
                                    .or_else(|| {
                                        spare_choices(&view_for_submit).first().copied()
                                    });
                                let (warehouse_id, product_id) = effective
                                    .map(|choice| {
                                        (
                                            choice.warehouse_id.clone(),
                                            choice.product_id.clone(),
                                        )
                                    })
                                    .unwrap_or(requested);
                                let lots_now = view_for_submit
                                    .stock
                                    .iter()
                                    .find(|choice| {
                                        choice.warehouse_id == warehouse_id
                                            && choice.product_id == product_id
                                    })
                                    .map(|choice| {
                                        spare_lots_for(&view_for_submit, choice)
                                            .iter()
                                            .map(|lot| (*lot).clone())
                                            .collect::<Vec<SpareLotOption>>()
                                    })
                                    .unwrap_or_default();
                                let raw_allocations: Vec<(String, String)> = lots_now
                                    .iter()
                                    .filter_map(|lot| {
                                        let text = lot_quantity
                                            .read()
                                            .get(&lot.lot_id)
                                            .cloned()
                                            .unwrap_or_default();
                                        (!text.trim().is_empty())
                                            .then(|| (lot.lot_id.clone(), text))
                                    })
                                    .collect();
                                issue_input_error(
                                    &view_for_submit,
                                    &warehouse_id,
                                    &product_id,
                                    &quantity.read().clone(),
                                    &entry_date.read().clone(),
                                    &raw_allocations,
                                    &reason_text,
                                )
                            }
                            _ => work_reason_error(&reason_text),
                        };
                        match input_error {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = match chosen.as_str() {
                                    "schedule" => work_key("schedule").map(|key| {
                                        WorkIntent::Schedule(ScheduleRequest {
                                            expected_version: version,
                                            owner_id: owner_text.trim().to_owned(),
                                            scheduled_at: at,
                                            reason: reason_text.trim().to_owned(),
                                            idempotency_key: key,
                                        })
                                    }),
                                    "complete" => work_key("complete").map(|key| {
                                        WorkIntent::Complete(CompleteRequest {
                                            expected_version: version,
                                            resulting_condition: condition_text.clone(),
                                            evidence: evidence_text.trim().to_owned(),
                                            reason: reason_text.trim().to_owned(),
                                            idempotency_key: key,
                                        })
                                    }),
                                    "issue-part" => work_key("issue-part").map(|key| {
                                        let requested = spare_ids(&spare.read().clone());
                                        let effective = view_for_submit
                                            .stock
                                            .iter()
                                            .find(|choice| {
                                                choice.warehouse_id == requested.0
                                                    && choice.product_id == requested.1
                                            })
                                            .or_else(|| {
                                                spare_choices(&view_for_submit)
                                                    .first()
                                                    .copied()
                                            });
                                        let (warehouse_id, product_id) = effective
                                            .map(|choice| {
                                                (
                                                    choice.warehouse_id.clone(),
                                                    choice.product_id.clone(),
                                                )
                                            })
                                            .unwrap_or(requested);
                                        let lots_now = view_for_submit
                                            .stock
                                            .iter()
                                            .find(|choice| {
                                                choice.warehouse_id == warehouse_id
                                                    && choice.product_id == product_id
                                            })
                                            .map(|choice| {
                                                spare_lots_for(&view_for_submit, choice)
                                                    .iter()
                                                    .map(|lot| (*lot).clone())
                                                    .collect::<Vec<SpareLotOption>>()
                                            })
                                            .unwrap_or_default();
                                        let allocations = lots_now
                                            .iter()
                                            .filter_map(|lot| {
                                                let text = lot_quantity
                                                    .read()
                                                    .get(&lot.lot_id)
                                                    .cloned()
                                                    .unwrap_or_default();
                                                if text.trim().is_empty() {
                                                    None
                                                } else {
                                                    Some(LotAllocation {
                                                        lot_id: lot.lot_id.clone(),
                                                        quantity_milli: quantity_milli_of(&text)
                                                            .unwrap_or(0),
                                                        balance_version: lot.version,
                                                    })
                                                }
                                            })
                                            .collect();
                                        WorkIntent::IssuePart(IssuePartRequest {
                                            expected_version: version,
                                            warehouse_id: warehouse_id.trim().to_owned(),
                                            product_id: product_id.trim().to_owned(),
                                            quantity_milli: quantity_milli_of(
                                                &quantity.read().clone(),
                                            )
                                            .unwrap_or(0),
                                            entry_date: entry_date.read().trim().to_owned(),
                                            allocations,
                                            reason: reason_text.trim().to_owned(),
                                            idempotency_key: key,
                                        })
                                    }),
                                    "start" => work_key("start").map(|key| {
                                        WorkIntent::Change(
                                            "start",
                                            WorkChangeRequest {
                                                expected_version: version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    }),
                                    "block" => work_key("block").map(|key| {
                                        WorkIntent::Change(
                                            "block",
                                            WorkChangeRequest {
                                                expected_version: version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    }),
                                    "resume" => work_key("resume").map(|key| {
                                        WorkIntent::Change(
                                            "resume",
                                            WorkChangeRequest {
                                                expected_version: version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    }),
                                    "cancel" => work_key("cancel").map(|key| {
                                        WorkIntent::Change(
                                            "cancel",
                                            WorkChangeRequest {
                                                expected_version: version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    }),
                                    _ => None,
                                };
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_work_intent(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted work action first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "{work_action_label(&action_now)}" }
                }
            }
        }
    }
}

#[component]
fn OpenWorkPanel(
    port: AssignPort,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    OpenWork(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn OpenWork(
    port: Arc<dyn AssetsPort>,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut asset = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut priority = use_signal(|| "normal".to_owned());
    let mut owner = use_signal(String::new);
    let mut when_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateWorkRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_work(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == format!("maintenance-{}", held.idempotency_key) && done.version == 1 && done.status == if held.scheduled_at.is_some() { "scheduled" } else { "open" } => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "work command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let asset_now = asset.read().clone();
    let title_now = title.read().clone();
    let priority_now = priority.read().clone();
    let owner_now = owner.read().clone();
    let when_now = when_text.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let asset_field = format!("{prefix}-work-asset");
    let title_field = format!("{prefix}-work-title");
    let priority_field = format!("{prefix}-work-priority");
    let owner_field = format!("{prefix}-work-owner");
    let when_field = format!("{prefix}-work-when");
    let reason_field = format!("{prefix}-work-reason");
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        asset.set(String::new());
        title.set(String::new());
        priority.set("normal".to_owned());
        owner.set(String::new());
        when_text.set(String::new());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = create_work_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Open work order",
                h3 { class: "ast-h3", "Open work order" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Open work order",
            h3 { class: "ast-h3", "Open work order" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Work opened" }
                    p { class: "ast-muted", "Work {done.id} is now version {done.version} ({done.status}). Reload to review the updated work list." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Opening work assigns an owner and optionally schedules the first visit. The asset must have no active work. Your permission is checked again when the work is opened." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh work list"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{asset_field}",
                    "Asset"
                    select {
                        id: "{asset_field}",
                        class: "ast-input",
                        value: "{asset_now}",
                        onchange: move |event| asset.set(event.value()),
                        option { value: "", "Choose an asset" }
                        for option in view.assets.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{work_asset_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{title_field}",
                    "Title"
                    input {
                        id: "{title_field}",
                        class: "ast-input",
                        value: "{title_now}",
                        oninput: move |event| title.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{priority_field}",
                    "Priority"
                    select {
                        id: "{priority_field}",
                        class: "ast-input",
                        value: "{priority_now}",
                        onchange: move |event| priority.set(event.value()),
                        option { value: "normal", "Normal" }
                        option { value: "high", "High" }
                        option { value: "critical", "Critical" }
                    }
                }
                label { class: "ast-form-label", r#for: "{owner_field}",
                    "Owner"
                    select {
                        id: "{owner_field}",
                        class: "ast-input",
                        value: "{owner_now}",
                        onchange: move |event| owner.set(event.value()),
                        option { value: "", "Choose an owner" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{when_field}",
                    "Scheduled time (UTC, optional)"
                    input {
                        id: "{when_field}",
                        class: "ast-input",
                        r#type: "datetime-local",
                        value: "{when_now}",
                        oninput: move |event| when_text.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_field}",
                    "Reason"
                    textarea {
                        id: "{reason_field}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let asset_text = asset.read().clone();
                        let asset_version = view_for_submit
                            .assets
                            .iter()
                            .find(|option| option.id == asset_text.trim())
                            .map(|option| option.version)
                            .unwrap_or(0);
                        let title_text = title.read().clone();
                        let priority_text = priority.read().clone();
                        let owner_text = owner.read().clone();
                        let when_raw = when_text.read().clone();
                        let reason_text = reason.read().clone();
                        match create_work_input_error(
                            &asset_text,
                            asset_version,
                            &title_text,
                            &priority_text,
                            &owner_text,
                            &when_raw,
                            &reason_text,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = work_key("create").map(|key| CreateWorkRequest {
                                    asset_id: asset_text.trim().to_owned(),
                                    asset_version,
                                    title: title_text.trim().to_owned(),
                                    priority: priority_text.clone(),
                                    owner_id: owner_text.trim().to_owned(),
                                    scheduled_at: if when_raw.trim().is_empty() {
                                        None
                                    } else {
                                        work_datetime_ms(&when_raw)
                                    },
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: key,
                                });
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_create_work(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted work order first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Opening…" } else { "Open work order" }
                }
            }
        }
    }
}

fn plan_detail_view(view: &PlanDetailView) -> Element {
    let plan = &view.plan;
    let asset_label = join_bits(&[&plan.asset_code, &plan.asset_name]);
    let owner_label = if plan.owner.trim().is_empty() {
        plan.owner_id.trim()
    } else {
        plan.owner.trim()
    };
    let next_due = scheduled_text(Some(plan.next_due_at));
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Title" } dd { "{plan.title}" } }
                div { class: "ast-field", dt { "Asset" } dd { "{asset_label}" } }
                div { class: "ast-field", dt { "Priority" } dd { "{plan.priority}" } }
                div { class: "ast-field", dt { "State" } dd { "{plan.state}" } }
                div { class: "ast-field", dt { "Owner" } dd { "{owner_label}" } }
                div { class: "ast-field", dt { "Repeat" } dd { "Every {plan.interval_days} days" } }
                div { class: "ast-field", dt { "Time zone" } dd { "{plan.time_zone}" } }
                div { class: "ast-field", dt { "Next due" } dd { "{plan.next_due_local} · {next_due}" } }
                div { class: "ast-field", dt { "Planning window" } dd { "{plan.lead_days} days" } }
                div { class: "ast-field", dt { "Version" } dd { "{plan.version}" } }
            }
            h3 { class: "ast-h3", "History" }
            if view.history.is_empty() {
                p { class: "ast-muted", "No history yet." }
            }
            div { class: "ast-rows",
                for event in view.history.clone() {
                    div { key: "plan-event-{event.version}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{event.action}" }
                            span { class: "ast-row-sub", "{event.reason}" }
                        }
                        span { class: "ast-row-amount", "v{event.version}" }
                    }
                }
            }
            h3 { class: "ast-h3", "Generated work" }
            if view.occurrences.is_empty() {
                p { class: "ast-muted", "No work generated yet." }
            }
            div { class: "ast-rows",
                for occurrence in view.occurrences.clone() {
                    div { key: "plan-occurrence-{occurrence.id}", class: "ast-row",
                        span {
                            span { class: "ast-row-title", "{occurrence.due_local} · {occurrence.status}" }
                            span { class: "ast-row-sub", "{scheduled_text(Some(occurrence.due_at))}" }
                        }
                        span { class: "ast-row-amount", "{occurrence.work_order_id}" }
                    }
                }
            }
        }
    }
}

#[component]
fn CreatePlanPanel(
    port: AssignPort,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    CreatePlan(port.0, view, prefix, on_saved)
}

#[allow(non_snake_case)]
fn CreatePlan(
    port: Arc<dyn AssetsPort>,
    view: WorkWorkspaceView,
    prefix: &'static str,
    on_saved: Callback<()>,
) -> Element {
    let mut asset = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut priority = use_signal(|| "normal".to_owned());
    let mut owner = use_signal(String::new);
    let mut interval = use_signal(|| "30".to_owned());
    let mut due = use_signal(String::new);
    let mut zone = use_signal(|| "Asia/Bangkok".to_owned());
    let mut lead = use_signal(|| "7".to_owned());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreatePlanRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_plan(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == format!("maintenance-plan-{}", held.idempotency_key) && done.version == 1 && done.status == "draft" => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let asset_now = asset.read().clone();
    let title_now = title.read().clone();
    let priority_now = priority.read().clone();
    let owner_now = owner.read().clone();
    let interval_now = interval.read().clone();
    let due_now = due.read().clone();
    let zone_now = zone.read().clone();
    let lead_now = lead.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let asset_field = format!("{prefix}-plan-asset");
    let title_field = format!("{prefix}-plan-title");
    let priority_field = format!("{prefix}-plan-priority");
    let owner_field = format!("{prefix}-plan-owner");
    let interval_field = format!("{prefix}-plan-interval");
    let due_field = format!("{prefix}-plan-due");
    let zone_field = format!("{prefix}-plan-zone");
    let lead_field = format!("{prefix}-plan-lead");
    let reason_field = format!("{prefix}-plan-reason");
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        asset.set(String::new());
        title.set(String::new());
        priority.set("normal".to_owned());
        owner.set(String::new());
        interval.set("30".to_owned());
        due.set(String::new());
        zone.set("Asia/Bangkok".to_owned());
        lead.set("7".to_owned());
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = create_plan_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Create preventive plan",
                h3 { class: "ast-h3", "Create preventive plan" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Create preventive plan",
            h3 { class: "ast-h3", "Create preventive plan" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Preventive plan created" }
                    p { class: "ast-muted", "Plan {done.id} is now version {done.version} ({done.status}). Reload to review the updated plans." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload plans"
                    }
                }
            } else {
                p { class: "ast-muted", "The schedule keeps its local time in the plan time zone. A new plan starts as a draft; a different reviewer must activate it before work can be generated. Your permission is checked again when the plan is created." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh plans"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{asset_field}",
                    "Asset"
                    select {
                        id: "{asset_field}",
                        class: "ast-input",
                        value: "{asset_now}",
                        onchange: move |event| asset.set(event.value()),
                        option { value: "", "Choose an asset" }
                        for option in view.assets.clone() {
                            option { key: "{option.id}", value: "{option.id}", "{work_asset_label(&option)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{title_field}",
                    "Inspection or service"
                    input {
                        id: "{title_field}",
                        class: "ast-input",
                        value: "{title_now}",
                        oninput: move |event| title.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{priority_field}",
                    "Priority"
                    select {
                        id: "{priority_field}",
                        class: "ast-input",
                        value: "{priority_now}",
                        onchange: move |event| priority.set(event.value()),
                        option { value: "normal", "Normal" }
                        option { value: "high", "High" }
                        option { value: "critical", "Critical" }
                    }
                }
                label { class: "ast-form-label", r#for: "{owner_field}",
                    "Assigned owner"
                    select {
                        id: "{owner_field}",
                        class: "ast-input",
                        value: "{owner_now}",
                        onchange: move |event| owner.set(event.value()),
                        option { value: "", "Choose an owner" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "{interval_field}",
                    "Repeat every days"
                    input {
                        id: "{interval_field}",
                        class: "ast-input",
                        r#type: "number",
                        value: "{interval_now}",
                        oninput: move |event| interval.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{due_field}",
                    "First due time"
                    input {
                        id: "{due_field}",
                        class: "ast-input",
                        r#type: "datetime-local",
                        value: "{due_now}",
                        oninput: move |event| due.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{zone_field}",
                    "Plan time zone"
                    input {
                        id: "{zone_field}",
                        class: "ast-input",
                        value: "{zone_now}",
                        oninput: move |event| zone.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{lead_field}",
                    "Planning window in days"
                    input {
                        id: "{lead_field}",
                        class: "ast-input",
                        r#type: "number",
                        value: "{lead_now}",
                        oninput: move |event| lead.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "{reason_field}",
                    "Reason"
                    textarea {
                        id: "{reason_field}",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let asset_text = asset.read().clone();
                        let asset_version = view_for_submit
                            .assets
                            .iter()
                            .find(|option| option.id == asset_text.trim())
                            .map(|option| option.version)
                            .unwrap_or(0);
                        let title_text = title.read().clone();
                        let priority_text = priority.read().clone();
                        let owner_text = owner.read().clone();
                        let interval_text = interval.read().clone();
                        let due_text = due.read().clone();
                        let zone_text = zone.read().clone();
                        let lead_text = lead.read().clone();
                        let reason_text = reason.read().clone();
                        match plan_save_input_error(
                            &asset_text,
                            asset_version,
                            &title_text,
                            &priority_text,
                            &owner_text,
                            &interval_text,
                            &due_text,
                            &zone_text,
                            &lead_text,
                            &reason_text,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = plan_key("create").map(|key| CreatePlanRequest {
                                    asset_id: asset_text.trim().to_owned(),
                                    asset_version,
                                    title: title_text.trim().to_owned(),
                                    priority: priority_text.clone(),
                                    owner_id: owner_text.trim().to_owned(),
                                    interval_days: interval_text.trim().parse().unwrap_or(0),
                                    first_due_at: work_datetime_ms(&due_text).unwrap_or(0),
                                    time_zone: zone_text.trim().to_owned(),
                                    lead_days: lead_text.trim().parse().unwrap_or(0),
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: key,
                                });
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_create_plan(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted preventive plan first, or refresh the plans to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Creating…" } else { "Create plan" }
                }
            }
        }
    }
}

#[component]
fn RevisePlanPanel(
    port: AssignPort,
    view: PlanDetailView,
    on_saved: Callback<()>,
) -> Element {
    RevisePlan(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn RevisePlan(
    port: Arc<dyn AssetsPort>,
    view: PlanDetailView,
    on_saved: Callback<()>,
) -> Element {
    let initial_title = view.plan.title.clone();
    let initial_priority = view.plan.priority.clone();
    let initial_owner = view.plan.owner_id.clone();
    let initial_interval = view.plan.interval_days.to_string();
    let initial_due = datetime_input_text(view.plan.next_due_at);
    let initial_zone = view.plan.time_zone.clone();
    let initial_lead = view.plan.lead_days.to_string();
    let mut title = use_signal(move || initial_title.clone());
    let mut priority = use_signal(move || initial_priority.clone());
    let mut owner = use_signal(move || initial_owner.clone());
    let mut interval = use_signal(move || initial_interval.clone());
    let mut due = use_signal(move || initial_due.clone());
    let mut zone = use_signal(move || initial_zone.clone());
    let mut lead = use_signal(move || initial_lead.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<RevisePlanRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.plan.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.revise_plan(&submit_id, &request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == view.plan.id && held.expected_version.checked_add(1) == Some(done.version) && done.status == view.plan.state => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let title_now = title.read().clone();
    let priority_now = priority.read().clone();
    let owner_now = owner.read().clone();
    let interval_now = interval.read().clone();
    let due_now = due.read().clone();
    let zone_now = zone.read().clone();
    let lead_now = lead.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let asset_label = join_bits(&[&view.plan.asset_code, &view.plan.asset_name]);
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = revise_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Revise preventive definition",
                h3 { class: "ast-h3", "Revise preventive definition" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Revise preventive definition",
            h3 { class: "ast-h3", "Revise preventive definition" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Preventive definition revised" }
                    p { class: "ast-muted", "Plan {done.id} is now version {done.version} ({done.status}). Reload to review the updated plan." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Only a draft or paused plan can be revised, and only for the same asset. The schedule keeps its local time in the plan time zone. Your permission is checked again when the revision is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh record"
                            }
                        }
                    }
                }
                p { class: "ast-muted", "Asset: {asset_label}" }
                label { class: "ast-form-label", r#for: "ast-plan-revise-title",
                    "Inspection or service"
                    input {
                        id: "ast-plan-revise-title",
                        class: "ast-input",
                        value: "{title_now}",
                        oninput: move |event| title.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-priority",
                    "Priority"
                    select {
                        id: "ast-plan-revise-priority",
                        class: "ast-input",
                        value: "{priority_now}",
                        onchange: move |event| priority.set(event.value()),
                        option { value: "normal", "Normal" }
                        option { value: "high", "High" }
                        option { value: "critical", "Critical" }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-owner",
                    "Assigned owner"
                    select {
                        id: "ast-plan-revise-owner",
                        class: "ast-input",
                        value: "{owner_now}",
                        onchange: move |event| owner.set(event.value()),
                        option { value: "", "Choose an owner" }
                        for person in view.people.clone() {
                            option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-interval",
                    "Repeat every days"
                    input {
                        id: "ast-plan-revise-interval",
                        class: "ast-input",
                        r#type: "number",
                        value: "{interval_now}",
                        oninput: move |event| interval.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-due",
                    "Next first due time"
                    input {
                        id: "ast-plan-revise-due",
                        class: "ast-input",
                        r#type: "datetime-local",
                        value: "{due_now}",
                        oninput: move |event| due.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-zone",
                    "Plan time zone"
                    input {
                        id: "ast-plan-revise-zone",
                        class: "ast-input",
                        value: "{zone_now}",
                        oninput: move |event| zone.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-lead",
                    "Planning window in days"
                    input {
                        id: "ast-plan-revise-lead",
                        class: "ast-input",
                        r#type: "number",
                        value: "{lead_now}",
                        oninput: move |event| lead.set(event.value()),
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-revise-reason",
                    "Reason"
                    textarea {
                        id: "ast-plan-revise-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let asset_version = view_for_submit.asset_version.unwrap_or(0);
                        let title_text = title.read().clone();
                        let priority_text = priority.read().clone();
                        let owner_text = owner.read().clone();
                        let interval_text = interval.read().clone();
                        let due_text = due.read().clone();
                        let zone_text = zone.read().clone();
                        let lead_text = lead.read().clone();
                        let reason_text = reason.read().clone();
                        match plan_save_input_error(
                            &view_for_submit.plan.asset_id,
                            asset_version,
                            &title_text,
                            &priority_text,
                            &owner_text,
                            &interval_text,
                            &due_text,
                            &zone_text,
                            &lead_text,
                            &reason_text,
                        ) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = plan_key("revise").map(|key| RevisePlanRequest {
                                    expected_version: view_for_submit.plan.version,
                                    asset_id: view_for_submit.plan.asset_id.clone(),
                                    asset_version,
                                    title: title_text.trim().to_owned(),
                                    priority: priority_text.clone(),
                                    owner_id: owner_text.trim().to_owned(),
                                    interval_days: interval_text.trim().parse().unwrap_or(0),
                                    first_due_at: work_datetime_ms(&due_text).unwrap_or(0),
                                    time_zone: zone_text.trim().to_owned(),
                                    lead_days: lead_text.trim().parse().unwrap_or(0),
                                    reason: reason_text.trim().to_owned(),
                                    idempotency_key: key,
                                });
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_revise_plan(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted revision first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Save definition" }
                }
            }
        }
    }
}

#[component]
fn PlanActionPanel(
    port: AssignPort,
    view: PlanDetailView,
    on_saved: Callback<()>,
) -> Element {
    PlanActions(port.0, view, on_saved)
}

#[allow(non_snake_case)]
fn PlanActions(
    port: Arc<dyn AssetsPort>,
    view: PlanDetailView,
    on_saved: Callback<()>,
) -> Element {
    let allowed = plan_allowed_actions(&view);
    let first_action = allowed.first().copied().unwrap_or("").to_owned();
    let mut action = use_signal(|| first_action);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PlanIntent>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit_id = view.plan.id.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        let submit_id = submit_id.clone();
        async move {
            match intent.read().clone() {
                Some(PlanIntent::Change("activate", request)) => {
                    p.activate_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change("generate", request)) => {
                    p.generate_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change("pause", request)) => {
                    p.pause_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change("cancel", request)) => {
                    p.cancel_plan(&submit_id, &request).await.map(Some)
                }
                Some(PlanIntent::Change(_, _)) => {
                    Err(AssetsError::Invalid("Choose an action.".to_owned()))
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if done.id == view.plan.id && held.expected_version().checked_add(1) == Some(done.version) && done.status == plan_after_status(held.action()) => (Some(done.clone()), None),
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "plan command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let action_now = action.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let view_for_submit = view.clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        reason.set(String::new());
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    if let Some(blocker) = plan_blocker(&view) {
        return rsx! {
            div { class: "ast-assign", aria_label: "Plan actions",
                h3 { class: "ast-h3", "Plan actions" }
                p { class: "ast-muted", role: "status", "{blocker}" }
            }
        };
    }
    rsx! {
        div { class: "ast-assign", aria_label: "Plan actions",
            h3 { class: "ast-h3", "Plan actions" }
            if let Some(done) = &receipt {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Plan updated" }
                    p { class: "ast-muted", "Plan {done.id} is now version {done.version} ({done.status}). Reload to review the updated preventive plan." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else {
                p { class: "ast-muted", "Activation requires a different reviewer than the editor. Generation requires the assigned owner or a reviewer and a due occurrence inside the planning window. Your permission is checked again when the action is recorded." }
                if let Some(error) = &submit_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| retry_same.call(()),
                                "Try again"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh.call(()),
                                "Refresh plan"
                            }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-action",
                    "Action"
                    select {
                        id: "ast-plan-action",
                        class: "ast-input",
                        value: "{action_now}",
                        onchange: move |event| action.set(event.value()),
                        for name in allowed.clone() {
                            option { key: "{name}", value: "{name}", "{plan_action_label(name)}" }
                        }
                    }
                }
                label { class: "ast-form-label", r#for: "ast-plan-action-reason",
                    "Review evidence"
                    textarea {
                        id: "ast-plan-action-reason",
                        class: "ast-input",
                        rows: 3,
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                button {
                    class: "ast-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        let chosen = action.read().clone();
                        let reason_text = reason.read().clone();
                        let chosen_static = match chosen.as_str() {
                            "activate" => "activate",
                            "generate" => "generate",
                            "pause" => "pause",
                            "cancel" => "cancel",
                            _ => "",
                        };
                        match work_reason_error(&reason_text) {
                            Some(message) => validation.set(Some(message.to_owned())),
                            None => {
                                let candidate = if chosen_static.is_empty() {
                                    None
                                } else {
                                    plan_key(chosen_static).map(|key| {
                                        PlanIntent::Change(
                                            chosen_static,
                                            PlanChangeRequest {
                                                expected_version: view_for_submit.plan.version,
                                                reason: reason_text.trim().to_owned(),
                                                idempotency_key: key,
                                            },
                                        )
                                    })
                                };
                                match candidate {
                                    Some(candidate) => {
                                        if let Some(held) = intent.read().clone() {
                                            if same_plan_intent(&held, &candidate) {
                                                validation.set(None);
                                                let mut s = submit;
                                                s.restart();
                                            } else {
                                                validation.set(Some(
                                                    "Retry the submitted plan action first, or refresh the record to start again.".to_owned(),
                                                ));
                                            }
                                        } else {
                                            validation.set(None);
                                            intent.set(Some(candidate));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                    }
                                    None => validation.set(Some(
                                        "Use a valid command key for this action.".to_owned(),
                                    )),
                                }
                            }
                        }
                    },
                    if submitting { "Recording…" } else { "Record action" }
                }
            }
        }
    }
}

pub fn financial_row(asset: &FinancialAsset) -> Row {
    Row {
        id: asset.id.clone(),
        title: join_bits(&[&asset.asset_number, &asset.name]),
        sub: join_bits(&[&asset.status, &asset.currency]),
        amount: money(asset.book_value_minor, &asset.currency),
    }
}

pub fn financial_rows(page: &FinancialPage) -> Vec<Row> {
    if !page.available {
        return Vec::new();
    }
    page.items.iter().map(financial_row).collect()
}

pub fn financial_create_blocker(page: &FinancialPage) -> Option<String> {
    if !page.available {
        return Some(
            page.unavailable_reason
                .clone()
                .unwrap_or_else(|| "Financial assets are unavailable right now.".to_owned()),
        );
    }
    if !page.can_create {
        return Some(
            "You don't have permission to prepare financial assets in this workspace."
                .to_owned(),
        );
    }
    None
}

pub fn financial_action_blocker(view: &FinancialDetailView, action: &str) -> Option<String> {
    let detail = &view.detail;
    match action {
        "edit" if detail.can_edit => None,
        "edit" => Some(
            "Only a preparer with Finance write permission can edit this draft.".to_owned(),
        ),
        "cancel" if detail.can_cancel => None,
        "cancel" => Some("This financial asset can no longer be cancelled.".to_owned()),
        "recognize" if detail.can_recognize => None,
        "recognize" => Some(
            "Only a different authorised Finance approver can recognise this draft.".to_owned(),
        ),
        "prepare-disposal" if detail.can_prepare_disposal => None,
        "prepare-disposal" => Some(
            "Only an in-service recognised asset without a draft disposal can take a new disposal."
                .to_owned(),
        ),
        _ => Some("That action is not available for this financial asset.".to_owned()),
    }
}

pub fn disposal_blocker(disposal: &FinancialDisposal, action: &str) -> Option<String> {
    match action {
        "post" if disposal.can_post => None,
        "post" => Some(
            "Only a different authorised Finance approver can post this disposal.".to_owned(),
        ),
        "cancel" if disposal.can_cancel => None,
        "cancel" => Some("This disposal can no longer be cancelled.".to_owned()),
        _ => Some("That action is not available for this disposal.".to_owned()),
    }
}

pub fn prerequisites_blocker(prerequisites: &FinancialPrerequisites) -> Option<String> {
    if !prerequisites.available {
        return Some(
            prerequisites
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Posting setup is unavailable right now.".to_owned()),
        );
    }
    None
}

pub fn chart_row(chart: &ChartOption) -> Row {
    Row {
        id: chart.id.clone(),
        title: join_bits(&[&chart.name, &chart.base_currency]),
        sub: "Chart".to_owned(),
        amount: String::new(),
    }
}

pub fn account_row(account: &AccountOption) -> Row {
    Row {
        id: account.id.clone(),
        title: join_bits(&[&account.code, &account.name]),
        sub: join_bits(&[&account.category, account.control_kind.as_deref().unwrap_or("")]),
        amount: account.currency.clone().unwrap_or_default(),
    }
}

pub fn period_row(period: &PeriodOption) -> Row {
    Row {
        id: period.id.clone(),
        title: join_bits(&[&period.name, &period.state]),
        sub: join_bits(&[&period.start_date, &period.end_date]),
        amount: String::new(),
    }
}

pub fn rate_row(rate: &RateOption) -> Row {
    Row {
        id: rate.id.clone(),
        title: join_bits(&[&rate.currency, &rate.effective_date]),
        sub: rate.currency_per_usd.clone(),
        amount: String::new(),
    }
}

pub fn disposal_row(disposal: &FinancialDisposal) -> Row {
    Row {
        id: disposal.id.clone(),
        title: join_bits(&[&disposal.status, &disposal.entry_date]),
        sub: String::new(),
        amount: money(disposal.proceeds_minor, ""),
    }
}

pub fn depreciation_row(depreciation: &FinancialDepreciation) -> Row {
    Row {
        id: depreciation.id.clone(),
        title: join_bits(&[&depreciation.month, &depreciation.journal_id]),
        sub: depreciation.entry_date.clone(),
        amount: money(depreciation.amount_minor, ""),
    }
}

pub fn financial_event_row(event: &FinancialEvent) -> Row {
    Row {
        id: event.id.clone(),
        title: event.action.clone(),
        sub: String::new(),
        amount: format!("v{}", event.asset_version),
    }
}

pub fn financial_link_row(link: &FinancialLink) -> Row {
    Row {
        id: link.id.clone(),
        title: join_bits(&[&link.code, &link.name]),
        sub: link.status.clone(),
        amount: format!("v{}", link.version),
    }
}

fn rows_view(title: &str, rows: Vec<Row>, empty: &str) -> Element {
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

fn prerequisites_view(prerequisites: &FinancialPrerequisites) -> Element {
    if let Some(blocker) = prerequisites_blocker(prerequisites) {
        return rsx! {
            div { class: "ast-empty",
                p { class: "ast-empty-title", "Posting setup unavailable" }
                p { class: "ast-muted", "{blocker}" }
            }
        };
    }
    rsx! {
        div {
            {rows_view(
                "Charts of accounts",
                prerequisites.charts.iter().map(chart_row).collect(),
                "No active chart is available.",
            )}
            {rows_view(
                "Accounts",
                prerequisites.accounts.iter().map(account_row).collect(),
                "No active account is available.",
            )}
            {rows_view(
                "Periods",
                prerequisites.periods.iter().map(period_row).collect(),
                "No period is available.",
            )}
            {rows_view(
                "Exchange rates",
                prerequisites.rates.iter().map(rate_row).collect(),
                "No exchange rate is available.",
            )}
        }
    }
}

fn financial_detail_view(view: &FinancialDetailView) -> Element {
    let detail = &view.detail;
    rsx! {
        div {
            dl { class: "ast-fields",
                div { class: "ast-field", dt { "Asset number" } dd { "{detail.asset_number}" } }
                div { class: "ast-field", dt { "Name" } dd { "{detail.name}" } }
                div { class: "ast-field", dt { "Status" } dd { "{detail.status}" } }
                div { class: "ast-field", dt { "Cost" } dd { "{money(detail.cost_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Book value" } dd { "{money(detail.book_value_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Residual" } dd { "{money(detail.residual_minor, &detail.currency)}" } }
                div { class: "ast-field", dt { "Useful life" } dd { "{detail.useful_life_months} months" } }
                div { class: "ast-field", dt { "In service" } dd { "{detail.in_service_date}" } }
                div { class: "ast-field", dt { "Version" } dd { "{detail.version}" } }
            }
            for action in ["edit", "cancel", "recognize", "prepare-disposal"] {
                if let Some(blocker) = financial_action_blocker(view, action) {
                    p { key: "fin-block-{action}", class: "ast-muted", "{blocker}" }
                }
            }
            {rows_view(
                "Disposals",
                view.disposals.iter().map(disposal_row).collect(),
                "No disposals yet.",
            )}
            div { class: "ast-rows",
                for disposal in view.disposals.clone() {
                    if let Some(blocker) = disposal_blocker(&disposal, "post") {
                        p { key: "disp-post-{disposal.id}", class: "ast-muted", "{blocker}" }
                    }
                    if let Some(blocker) = disposal_blocker(&disposal, "cancel") {
                        p { key: "disp-cancel-{disposal.id}", class: "ast-muted", "{blocker}" }
                    }
                }
            }
            {rows_view(
                "Depreciation history",
                view.depreciations.iter().map(depreciation_row).collect(),
                "No depreciation posted yet.",
            )}
            {rows_view(
                "Physical register",
                view.physical_links.iter().map(financial_link_row).collect(),
                "No physical asset is linked in this workspace.",
            )}
            {rows_view(
                "History",
                view.events.iter().map(financial_event_row).collect(),
                "No history yet.",
            )}
            {prerequisites_view(&view.prerequisites)}
        }
    }
}

#[allow(non_snake_case)]
pub fn FinancialList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_financial().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_financial_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error, create_blocker) = match view((*got).as_ref()) {
        View::Ready(page) => (
            financial_rows(page),
            None,
            financial_create_blocker(page),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Financial assets", &holding_slug)}
            section { class: "ast-card", aria_label: "Financial assets",
                h2 { class: "ast-h2", "Financial assets" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() {
                    if let Some(blocker) = &create_blocker {
                        p { class: "ast-muted", "{blocker}" }
                    }
                    if rows.is_empty() && create_blocker.is_none() {
                        div { class: "ast-empty",
                            p { class: "ast-empty-title", "No financial assets yet" }
                            p { class: "ast-muted", "Prepared financial assets will appear here as soon as they arrive." }
                        }
                    }
                    div { class: "ast-rows",
                        for row in rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    match view((*got).as_ref()) {
                        View::Ready(page) => rsx! { {prerequisites_view(&page.prerequisites)} },
                        _ => rsx! {},
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "ast-card", aria_label: "Financial asset record",
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "Financial asset {id}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| picked.set(None),
                            "Clear"
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {financial_detail_view(detail)}
                        },
                        View::Ready(None) => not_found("Financial asset not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FinancialRecord(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_financial_detail(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Financial asset", &holding_slug)}
            section { class: "ast-card", aria_label: "Financial asset record",
                h2 { class: "ast-h2", "Financial asset {id}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {financial_detail_view(detail)}
                    },
                    View::Ready(None) => not_found("Financial asset not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetsHome(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let assets = use_resource(move || {
        let p = first.clone();
        async move { p.list_assets().await }
    });
    let second = port.clone();
    let work = use_resource(move || {
        let p = second.clone();
        async move { p.list_work().await }
    });
    let third = port.clone();
    let workspace = use_resource(move || {
        let p = third.clone();
        async move { p.get_workspace().await }
    });
    let register_port = port.clone();
    let mut picked = use_signal(|| None::<String>);
    let board_port = port.clone();
    let board = use_resource(move || {
        let p = board_port.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_asset(&id).await,
                None => Ok(None),
            }
        }
    });
    let got_assets = assets.read();
    let (ast_value, ast_caption) = tile(view((*got_assets).as_ref()), |page: &AssetPage| {
        (page.items.len(), false)
    });
    let (cus_value, cus_caption) = match view((*got_assets).as_ref()) {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (_, unnamed_count) = custody_counts(page);
            (
                custody_counts(page).0.to_string(),
                format!("{unnamed_count} with no custodian named"),
            )
        }
    };
    let got_work = work.read();
    let (wrk_value, wrk_caption) = tile(view((*got_work).as_ref()), |page: &WorkPage| {
        (page.items.len(), false)
    });
    let (named_rows, unnamed_rows, board_waiting, board_error) =
        match view((*got_assets).as_ref()) {
            View::Ready(page) => (
                custody_assets(page, Custody::Named)
                    .iter()
                    .map(|asset| custody_row(*asset))
                    .collect::<Vec<Row>>(),
                custody_assets(page, Custody::Unnamed)
                    .iter()
                    .map(|asset| custody_row(*asset))
                    .collect::<Vec<Row>>(),
                false,
                None,
            ),
            View::Fail(error) => (Vec::new(), Vec::new(), false, Some(error.clone())),
            View::Wait => (Vec::new(), Vec::new(), true, None),
        };
    let want = picked.read().clone();
    let got_board = board.read();
    let retry_board = Callback::new(move |_: ()| {
        let mut r = board;
        r.restart();
    });
    let retry_assets = Callback::new(move |_: ()| {
        let mut r = assets;
        r.restart();
    });
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_home = Callback::new(move |_: ()| {
        let mut a = assets;
        a.restart();
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Assets home", &holding_slug)}
            section { class: "ast-tiles", aria_label: "Assets summary",
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Register" }
                    span { class: "ast-tile-value", "{ast_value}" }
                    span { class: "ast-tile-caption", "{ast_caption}" }
                }
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Custody" }
                    span { class: "ast-tile-value", "{cus_value}" }
                    span { class: "ast-tile-caption", "{cus_caption}" }
                }
                div { class: "ast-tile",
                    span { class: "ast-tile-label", "Maintenance work" }
                    span { class: "ast-tile-value", "{wrk_value}" }
                    span { class: "ast-tile-caption", "{wrk_caption}" }
                }
            }
            section { class: "ast-card", aria_label: "Custody board",
                h2 { class: "ast-h2", "Custody board" }
                if board_waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &board_error {
                    {fail_block(error, retry_assets)}
                }
                if !board_waiting && board_error.is_none() {
                    p { class: "ast-muted", "Assets with no custodian named need assignment follow-up. Open one to review its custody detail." }
                    h3 { class: "ast-h3", "No custodian named" }
                    if unnamed_rows.is_empty() {
                        p { class: "ast-muted", "None — every listed asset names a custodian." }
                    }
                    div { class: "ast-rows",
                        for row in unnamed_rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    h3 { class: "ast-h3", "Custodian named" }
                    if named_rows.is_empty() {
                        p { class: "ast-muted", "None yet — no listed asset names a custodian." }
                    }
                    div { class: "ast-rows",
                        for row in named_rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                                aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(row.id.clone())),
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                span { class: "ast-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    if let Some(_id) = &want {
                        match view((*got_board).as_ref()) {
                            View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry_board),
                            View::Ready(Some(asset)) => custody_detail(asset),
                            View::Ready(None) => not_found("Asset not found"),
                        }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Register asset",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        RegisterCustodyPanel {
                            port: AssignPort(register_port.clone()),
                            view: workspace.clone(),
                            prefix: "home",
                            on_saved: refresh_home,
                        }
                    },
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "ast-empty",
            p { class: "ast-empty-title", "{title}" }
            p { class: "ast-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_assets().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut filter = use_signal(|| Custody::All);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_asset_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let assign_port = port.clone();
    let third = port.clone();
    let workspace = use_resource(move || {
        let p = third.clone();
        async move { p.get_workspace().await }
    });
    let got = list.read();
    let want_filter = *filter.read();
    let (rows, list_error, counts) = match view((*got).as_ref()) {
        View::Ready(page) => (
            custody_assets(page, want_filter)
                .iter()
                .map(|asset| asset_row(*asset))
                .collect::<Vec<Row>>(),
            None,
            (page.items.len(), custody_counts(page)),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), (0, (0, 0))),
        View::Wait => (Vec::new(), None, (0, (0, 0))),
    };
    let (total, (named_count, unnamed_count)) = counts;
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_register = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Register", &holding_slug)}
            section { class: "ast-card", aria_label: "Register",
                h2 { class: "ast-h2", "Register" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() {
                    div { class: "ast-chips", aria_label: "Custody filter",
                        button {
                            class: if want_filter == Custody::All { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::All { "true" } else { "false" },
                            onclick: move |_| filter.set(Custody::All),
                            "All · {total}"
                        }
                        button {
                            class: if want_filter == Custody::Named { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::Named { "true" } else { "false" },
                            onclick: move |_| filter.set(Custody::Named),
                            "Custodian named · {named_count}"
                        }
                        button {
                            class: if want_filter == Custody::Unnamed { "ast-chip ast-chip-on" } else { "ast-chip" },
                            aria_pressed: if want_filter == Custody::Unnamed { "true" } else { "false" },
                            onclick: move |_| filter.set(Custody::Unnamed),
                            "No custodian named · {unnamed_count}"
                        }
                    }
                }
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No assets yet" }
                        p { class: "ast-muted", "Registered assets will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && rows.is_empty() {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No assets match this custody filter" }
                        p { class: "ast-muted", "Try another custody filter." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Register asset",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        RegisterCustodyPanel {
                            port: AssignPort(assign_port.clone()),
                            view: workspace.clone(),
                            prefix: "list",
                            on_saved: refresh_register,
                        }
                    },
                }
            }
            if let Some(id) = &want {
                section { class: "ast-card", aria_label: "Asset record",
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "Asset {id}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| picked.set(None),
                            "Clear"
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {asset_detail_view(detail)}
                            AssignCustodyPanel {
                                key: "assign-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                            }
                            ConditionCustodyPanel {
                                key: "condition-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                            }
                            LinkCustodyPanel {
                                key: "link-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                            }
                            RetireCustodyPanel {
                                key: "retire-request-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                approve: false,
                                on_saved: refresh_record,
                            }
                            if detail.asset.state == "retirement_pending" {
                                RetireCustodyPanel {
                                    key: "retire-approve-{detail.asset.id}",
                                    port: AssignPort(assign_port.clone()),
                                    view: detail.clone(),
                                    approve: true,
                                    on_saved: refresh_record,
                                }
                            }
                        },
                        View::Ready(None) => not_found("Asset not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetRecord(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_asset_detail(&want).await }
    });
    let assign_port = port.clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Asset", &holding_slug)}
            section { class: "ast-card", aria_label: "Asset record",
                h2 { class: "ast-h2", "Asset {id}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {asset_detail_view(detail)}
                        AssignCustodyPanel {
                            key: "assign-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                        }
                        ConditionCustodyPanel {
                            key: "condition-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                        }
                        LinkCustodyPanel {
                            key: "link-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                        }
                        RetireCustodyPanel {
                            key: "retire-request-{detail.asset.id}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            approve: false,
                            on_saved: refresh_record,
                        }
                        if detail.asset.state == "retirement_pending" {
                            RetireCustodyPanel {
                                key: "retire-approve-{detail.asset.id}",
                                port: AssignPort(assign_port.clone()),
                                view: detail.clone(),
                                approve: true,
                                on_saved: refresh_record,
                            }
                        }
                    },
                    View::Ready(None) => not_found("Asset not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WorkList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_work().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_work_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let open_port = port.clone();
    let third = port.clone();
    let workspace = use_resource(move || {
        let p = third.clone();
        async move { p.get_work_workspace().await }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (work_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    });
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_open = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Maintenance", &holding_slug)}
            section { class: "ast-card", aria_label: "Maintenance",
                h2 { class: "ast-h2", "Maintenance" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No work yet" }
                        p { class: "ast-muted", "Opened work orders will appear here as soon as they arrive." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Open work order",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        OpenWorkPanel {
                            port: AssignPort(open_port.clone()),
                            view: workspace.clone(),
                            prefix: "work-list",
                            on_saved: refresh_open,
                        }
                    },
                }
            }
            if let Some(id) = &want {
                section { class: "ast-card", aria_label: "Work record",
                    h2 { class: "ast-h2", "Work {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {work_detail_view(detail)}
                            WorkActionPanel {
                                key: "work-actions-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(open_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                            }
                        },
                        View::Ready(None) => not_found("Work not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WorkRecord(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_work_detail(&want).await }
    });
    let assign_port = port.clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Work", &holding_slug)}
            section { class: "ast-card", aria_label: "Work record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {work_detail_view(detail)}
                        WorkActionPanel {
                            key: "work-actions-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                        }
                    },
                    View::Ready(None) => not_found("Work not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PlanList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_plans().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_plan_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let create_port = port.clone();
    let third = port.clone();
    let workspace = use_resource(move || {
        let p = third.clone();
        async move { p.get_work_workspace().await }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (plan_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    });
    let got_workspace = workspace.read();
    let retry_workspace = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let refresh_create = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut w = workspace;
        w.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Preventive plans", &holding_slug)}
            section { class: "ast-card", aria_label: "Preventive plans",
                h2 { class: "ast-h2", "Preventive plans" }
                if waiting {
                    p { class: "ast-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No preventive plans yet" }
                        p { class: "ast-muted", "Created plans will appear here as soon as they arrive." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            section { class: "ast-card", aria_label: "Create preventive plan",
                match view((*got_workspace).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_workspace),
                    View::Ready(workspace) => rsx! {
                        CreatePlanPanel {
                            port: AssignPort(create_port.clone()),
                            view: workspace.clone(),
                            prefix: "plan-list",
                            on_saved: refresh_create,
                        }
                    },
                }
            }
            if let Some(id) = &want {
                section { class: "ast-card", aria_label: "Preventive plan record",
                    h2 { class: "ast-h2", "Plan {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {plan_detail_view(detail)}
                            RevisePlanPanel {
                                key: "plan-revise-{detail.plan.id}-v{detail.plan.version}",
                                port: AssignPort(create_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                            }
                            PlanActionPanel {
                                key: "plan-actions-{detail.plan.id}-v{detail.plan.version}",
                                port: AssignPort(create_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                            }
                        },
                        View::Ready(None) => not_found("Preventive plan not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PlanRecord(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_plan_detail(&want).await }
    });
    let assign_port = port.clone();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Preventive plan", &holding_slug)}
            section { class: "ast-card", aria_label: "Preventive plan record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {plan_detail_view(detail)}
                        RevisePlanPanel {
                            key: "plan-revise-{detail.plan.id}-v{detail.plan.version}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                        }
                        PlanActionPanel {
                            key: "plan-actions-{detail.plan.id}-v{detail.plan.version}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                        }
                    },
                    View::Ready(None) => not_found("Preventive plan not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssetsStandalone(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    rsx! {
        div {
            { AssetsHome(port.clone(), holding_slug.clone()) }
            { AssetList(port.clone(), holding_slug.clone()) }
            { WorkList(port.clone(), holding_slug.clone()) }
            { PlanList(port.clone(), holding_slug.clone()) }
            { FinancialList(port.clone(), holding_slug.clone()) }
        }
    }
}
