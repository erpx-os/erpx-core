use std::collections::{BTreeMap, HashMap};

use std::sync::Arc;

use dioxus::prelude::*;

use crate::AssetsPort;

use crate::port::valid_date;

use crate::port::{AssetDetailView, AssetsError, CompleteRequest, Consumption, CreateWorkRequest, DowntimePage, DowntimeQuery, IssuePartRequest, LIST_PAGE_SIZE, LotAllocation, MaintenanceReference, ScheduleRequest, SpareLotOption, SpareStockOption, Work, WorkAssetOption, WorkChangeRequest, WorkDetailView, WorkEvent, WorkJournalView, WorkOutcome, WorkPage, WorkWorkspaceView};

use crate::docs::{DocPanel};

use crate::downtime::{downtime_default_from, downtime_input_error, downtime_next_cursor, downtime_row, downtime_window, downtime_work_id, openable_downtime};

use crate::shared::{AssignPort, CSS, Row, SIGN_IN_TEXT, View, blocked_reason_text, complete_input_error, datetime_input_text, discard_clears, distinct_texts, drawer_dirty, error_line, fail_block, guard_close, has_next_page, head, holding_slug_ok, join_bits, journal_href, kept_drawer_pick, linked_asset_status, milli_text, money, next_shown, not_found, pick_after_detail, port_scope, record_heading, record_unavailable, record_unavailable_block, retained_block_reason, retry_after_reject, same_pick, schedule_input_error, scheduled_label, scheduled_text, selected_detail, shown_count, support_issue_href, view, work_datetime_ms, work_dirty, work_reason_error};

pub fn work_row(work: &Work) -> Row {
    let scheduled = if work.scheduled_at.is_some() {
        scheduled_label(work)
    } else {
        String::new()
    };
    Row {
        id: work.id.clone(),
        title: work.title.clone(),
        sub: join_bits(&[
            &work.asset_code,
            &work.asset_name,
            &work.priority,
            &work.state,
            &scheduled,
        ]),
        amount: String::new(),
    }
}

pub fn work_rows(page: &WorkPage) -> Vec<Row> {
    page.items.iter().map(work_row).collect()
}

pub fn work_pick_after_detail(
    picked: &Option<String>,
    detail: Option<&Result<Option<WorkDetailView>, AssetsError>>,
) -> Option<String> {
    pick_after_detail(picked, detail)
}

pub fn selected_work_detail<'a>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<WorkDetailView>, AssetsError>>,
) -> Option<&'a WorkDetailView> {
    selected_detail(picked, detail, |view| view.work.id.as_str())
}

pub fn kept_work_drawer_pick(
    picked: &Option<String>,
    rows: &[Row],
    ready: bool,
    dirty: bool,
    detail: Option<&WorkDetailView>,
) -> Option<String> {
    let confirms = detail.is_some_and(|view| picked.as_ref() == Some(&view.work.id));
    let resumed = detail.is_some_and(|view| {
        view.work.blocked_reason.trim().is_empty()
            && maintenance_resumed_event(view).is_some()
            && maintenance_retained_block_event(view).is_some()
    });
    kept_drawer_pick(picked, rows, ready, dirty, confirms).or_else(|| {
        if confirms && resumed {
            picked.clone()
        } else {
            None
        }
    })
}

pub fn work_page_rows(page: &WorkPage, shown: usize) -> Vec<Row> {
    let all = work_rows(page);
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn work_matches(work: &Work, term: &str, state: &str, priority: &str) -> bool {
    let want = term.trim().to_lowercase();
    let found = want.is_empty()
        || [
            work.title.as_str(),
            work.asset_code.as_str(),
            work.asset_name.as_str(),
            work.priority.as_str(),
            work.state.as_str(),
            work.owner.as_str(),
        ]
        .iter()
        .any(|text| text.to_lowercase().contains(&want));
    found
        && (state.trim().is_empty() || work.state.trim() == state.trim())
        && (priority.trim().is_empty() || work.priority.trim() == priority.trim())
}

pub fn matching_work<'a>(
    page: &'a WorkPage,
    term: &str,
    state: &str,
    priority: &str,
) -> Vec<&'a Work> {
    page.items
        .iter()
        .filter(|work| work_matches(work, term, state, priority))
        .collect()
}

pub fn work_states(page: &WorkPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|work| work.state.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn work_priorities(page: &WorkPage) -> Vec<String> {
    distinct_texts(
        &page
            .items
            .iter()
            .map(|work| work.priority.clone())
            .collect::<Vec<String>>(),
    )
}

pub fn work_page_rows_filtered(
    page: &WorkPage,
    term: &str,
    state: &str,
    priority: &str,
    shown: usize,
) -> Vec<Row> {
    let all: Vec<Row> = matching_work(page, term, state, priority)
        .iter()
        .map(|work| work_row(*work))
        .collect();
    let count = shown_count(all.len(), shown);
    all.into_iter().take(count).collect()
}

pub fn completion_outcome(view: &WorkDetailView) -> Option<(String, String)> {
    let condition = view.work.resulting_condition.trim();
    if condition.is_empty() {
        return None;
    }
    Some((
        condition.to_owned(),
        view.work.completion_evidence.trim().to_owned(),
    ))
}

pub fn work_done_matches(done: &WorkOutcome, held: &WorkIntent, work_id: &str) -> bool {
    done.id == work_id
        && held.expected_version().checked_add(1) == Some(done.version)
        && done.status == work_after_status(held.action())
}

pub fn resume_closed(
    fresh: &WorkDetailView,
    request: &WorkChangeRequest,
    done: &WorkOutcome,
) -> bool {
    fresh.work.id == done.id
        && fresh.work.version == done.version
        && request.expected_version.checked_add(1) == Some(done.version)
        && done.status == "in_progress"
        && fresh.work.state == "in_progress"
        && fresh.work.blocked_reason.trim().is_empty()
        && blocked_reason_text(fresh).is_none()
        && retained_block_reason(fresh).is_some()
        && maintenance_retained_block_event(fresh).is_some()
        && fresh
            .history
            .iter()
            .rev()
            .find(|event| event.action == "resume")
            .is_some_and(|event| {
                event.version == done.version
                    && event.status == "in_progress"
                    && event.reason.trim() == request.reason.trim()
                    && !event.reason.trim().is_empty()
            })
}

pub fn work_is_owner(view: &WorkDetailView) -> bool {
    !view.actor_id.trim().is_empty() && view.work.owner_id == view.actor_id
}

pub fn work_can_act(view: &WorkDetailView) -> bool {
    view.can_create && (view.work.can_review || (work_is_owner(view) && view.work.owner_eligible))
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
        return Some("You don't have permission to change work in this workspace.".to_owned());
    }
    if view.work.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if !work_can_act(view) {
        return Some(
            "Only the current owner or an eligible reviewer can perform this action.".to_owned(),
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
        return Some("You don't have permission to change work in this workspace.".to_owned());
    }
    if view.work.version < 1 {
        return Some(
            "This record has no current version to act against. Refresh and try again.".to_owned(),
        );
    }
    if !work_can_act(view) {
        return Some(
            "Only the current owner or an eligible reviewer can perform this action.".to_owned(),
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

pub fn work_key(action: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-work-{action}-{nonce}"))
    } else {
        None
    }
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
    join_bits(&[&choice.sku, &choice.product_name, &choice.warehouse_name])
        + &format!(" · {} {}", milli_text(choice.available_milli), choice.unit)
}

pub fn lot_label(lot: &SpareLotOption, unit: &str) -> String {
    let face = if !lot.serial_number.trim().is_empty() {
        lot.serial_number.trim()
    } else if !lot.lot_code.trim().is_empty() {
        lot.lot_code.trim()
    } else {
        lot.lot_id.trim()
    };
    format!(
        "{face} · available {} {unit}",
        milli_text(lot.quantity_milli)
    )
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

pub fn spare_journal_links(holding_slug: &str, view: &WorkJournalView) -> Vec<Row> {
    if !view.can_read_finance {
        return Vec::new();
    }
    view.journals
        .iter()
        .filter_map(|journal| {
            let href = journal_href(holding_slug, &journal.journal_id)?;
            Some(Row {
                id: journal.consumption_id.clone(),
                title: "Review accounting".to_owned(),
                sub: journal.journal_id.clone(),
                amount: href,
            })
        })
        .collect()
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
                && r1
                    .allocations
                    .iter()
                    .zip(r2.allocations.iter())
                    .all(|(a, b)| {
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
        return Some("You don't have permission to open work in this workspace.".to_owned());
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

pub fn maintenance_reference_row(reference: &MaintenanceReference) -> Row {
    Row {
        id: reference.id.clone(),
        title: reference.title.clone(),
        sub: join_bits(&[&reference.status, &reference.priority]),
        amount: scheduled_text(reference.scheduled_at),
    }
}

pub fn maintenance_work_id(reference: &MaintenanceReference) -> String {
    reference.id.trim().to_owned()
}

pub fn openable_maintenance<'a>(view: &'a AssetDetailView) -> Vec<&'a MaintenanceReference> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out: Vec<&MaintenanceReference> = Vec::new();
    for reference in &view.maintenance {
        let work_id = reference.id.trim();
        if work_id.is_empty() || seen.contains(&work_id) {
            continue;
        }
        seen.push(work_id);
        out.push(reference);
    }
    out
}

pub fn work_linked(view: &WorkDetailView, asset_id: &str) -> bool {
    !asset_id.trim().is_empty() && view.work.asset_id.trim() == asset_id.trim()
}

pub fn picked_maintenance<'a>(
    view: &'a AssetDetailView,
    picked: &Option<String>,
) -> Option<&'a MaintenanceReference> {
    let want = picked.as_deref()?.trim();
    if want.is_empty() {
        return None;
    }
    openable_maintenance(view)
        .into_iter()
        .find(|reference| maintenance_work_id(reference) == want)
}

pub fn maintenance_detail_matches(reference: &MaintenanceReference, view: &WorkDetailView) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.status.trim() == view.work.state.trim()
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version == view.work.version
}

pub fn selected_maintenance_detail<'a>(
    view: &'a AssetDetailView,
    picked: &Option<String>,
    detail: Option<&'a Result<Option<WorkDetailView>, AssetsError>>,
) -> Option<&'a WorkDetailView> {
    let reference = picked_maintenance(view, picked)?;
    let selected = selected_work_detail(picked, detail)?;
    (work_linked(selected, &view.asset.id) && maintenance_detail_matches(reference, selected))
        .then_some(selected)
}

pub fn maintenance_terminal_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    let state = view.work.state.trim();
    let action = match state {
        "completed" => "complete",
        "cancelled" => "cancel",
        _ => return None,
    };
    if state == "completed"
        && (view.work.resulting_condition.trim().is_empty()
            || view.work.completion_evidence.trim().is_empty())
    {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == action && event.status == state && event.version == view.work.version
    })
}

pub fn maintenance_terminal_readback(
    reference: &MaintenanceReference,
    view: &WorkDetailView,
) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version < view.work.version
        && maintenance_terminal_event(view).is_some()
}

pub fn maintenance_blocked_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    if view.work.state.trim() != "blocked" {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == "block"
            && event.status == "blocked"
            && event.version == view.work.version
            && !event.reason.trim().is_empty()
    })
}

pub fn maintenance_blocked_readback(
    reference: &MaintenanceReference,
    view: &WorkDetailView,
) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version < view.work.version
        && maintenance_blocked_event(view).is_some_and(|event| {
            blocked_reason_text(view).as_deref() == Some(event.reason.trim())
        })
}

pub fn maintenance_resumed_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    if view.work.state.trim() != "in_progress" {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == "resume"
            && event.status == "in_progress"
            && event.version == view.work.version
            && !event.reason.trim().is_empty()
    })
}

pub fn maintenance_retained_block_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    view.history.iter().rev().find(|event| {
        event.action == "block"
            && event.status == "blocked"
            && event.version < view.work.version
            && !event.reason.trim().is_empty()
    })
}

pub fn maintenance_resumed_readback(
    reference: &MaintenanceReference,
    view: &WorkDetailView,
) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version < view.work.version
        && view.work.blocked_reason.trim().is_empty()
        && blocked_reason_text(view).is_none()
        && maintenance_resumed_event(view).is_some()
        && maintenance_retained_block_event(view).is_some()
}

pub fn maintenance_started_event(view: &WorkDetailView) -> Option<&WorkEvent> {
    if view.work.state.trim() != "in_progress" {
        return None;
    }
    view.history.iter().rev().find(|event| {
        event.action == "start"
            && event.status == "in_progress"
            && event.version == view.work.version
            && !event.reason.trim().is_empty()
    })
}

pub fn maintenance_started_readback(
    reference: &MaintenanceReference,
    view: &WorkDetailView,
) -> bool {
    maintenance_work_id(reference) == view.work.id.trim()
        && reference.title == view.work.title
        && reference.priority == view.work.priority
        && reference.owner_id == view.work.owner_id
        && reference.scheduled_at == view.work.scheduled_at
        && reference.version < view.work.version
        && matches!(reference.status.trim(), "open" | "scheduled")
        && view.work.blocked_reason.trim().is_empty()
        && maintenance_started_event(view).is_some()
}

pub fn selected_maintenance_history<'a>(
    view: &'a AssetDetailView,
    picked: &Option<String>,
    detail: Option<&'a Result<Option<WorkDetailView>, AssetsError>>,
) -> Option<&'a WorkDetailView> {
    let reference = picked_maintenance(view, picked)?;
    let selected = selected_work_detail(picked, detail)?;
    (work_linked(selected, &view.asset.id)
        && (maintenance_detail_matches(reference, selected)
            || maintenance_terminal_readback(reference, selected)
            || maintenance_blocked_readback(reference, selected)
            || maintenance_resumed_readback(reference, selected)
            || maintenance_started_readback(reference, selected)))
        .then_some(selected)
}

pub(crate) fn work_detail_view(view: &WorkDetailView) -> Element {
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
            if let Some(reason) = blocked_reason_text(view) {
                p { class: "ast-muted", "Blocked: {reason}" }
            }
            if let Some((condition, evidence)) = completion_outcome(view) {
                p { class: "ast-muted", "Resulting condition: {condition}" }
                if !evidence.is_empty() {
                    p { class: "ast-muted", "Completion evidence: {evidence}" }
                }
            }
            if let Some(window) = downtime_window(view) {
                p { class: "ast-muted", "Downtime: {window}" }
            }
            if let Some((condition, lifecycle)) = linked_asset_status(view) {
                if !condition.is_empty() {
                    p { class: "ast-muted", "Equipment condition: {condition}" }
                }
                if !lifecycle.is_empty() {
                    p { class: "ast-muted", "Equipment status: {lifecycle}" }
                }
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
pub(crate) fn WorkActionPanel(
    port: AssignPort,
    view: WorkDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    WorkActions(port.0, view, on_saved, on_dirty)
}

#[component]
pub(crate) fn SpareJournalPanel(port: AssignPort, holding_slug: String, work_id: String) -> Element {
    SpareJournals(port.0, holding_slug, work_id)
}

#[allow(non_snake_case)]
fn SpareJournals(port: Arc<dyn AssetsPort>, holding_slug: String, work_id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = work_id.clone();
    let journals = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_work_journals(&want).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut j = journals;
        j.restart();
    }
    let got = journals.read();
    let waiting = (*got).is_none();
    let (links, failure) = match view((*got).as_ref()) {
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Ready(journal_view) => (spare_journal_links(&holding_slug, journal_view), None),
        View::Wait => (Vec::new(), None),
    };
    let retry = Callback::new(move |_: ()| {
        let mut resource = journals;
        resource.restart();
    });
    rsx! {
        div {
            if let Some(error) = &failure {
                {fail_block(error, retry)}
            }
            if !waiting && failure.is_none() && !links.is_empty() {
                div { class: "ast-assign", aria_label: "Spare part accounting",
                    h3 { class: "ast-h3", "Spare part accounting" }
                    p { class: "ast-muted", "Journal entries for issued spare parts. Your Finance read permission is checked again when this evidence loads." }
                    div { class: "ast-rows",
                        for row in links.clone() {
                            div { key: "spare-journal-{row.id}", class: "ast-row",
                                span {
                                    span { class: "ast-row-title", "{row.title}" }
                                    span { class: "ast-row-sub", "{row.sub}" }
                                }
                                a { class: "ast-row-amount", href: "{row.amount}", "Open journal" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn WorkActions(
    port: Arc<dyn AssetsPort>,
    view: WorkDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let allowed = work_allowed_actions(&view.work.state);
    let first_action = allowed.first().copied().unwrap_or("").to_owned();
    let first_action_value = first_action.clone();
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
    let mut confirm = use_signal(|| None::<WorkOutcome>);
    let mut validation = use_signal(|| None::<String>);
    let submit_id = view.work.id.clone();
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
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
    let fresh_id = view.work.id.clone();
    let fresh_src = fresh_id.clone();
    let fresh = use_resource(move || {
        let p = live_port.peek().clone();
        let fresh_id = fresh_src.clone();
        async move {
            match confirm.read().clone() {
                Some(done) => p
                    .get_work_detail(&fresh_id)
                    .await
                    .map(|detail| detail.map(|view| (done, view))),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
        let mut f = fresh;
        f.restart();
    }
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = work_dirty(
            &action.read().clone(),
            &first_action_value,
            &owner.read().clone(),
            &when_text.read().clone(),
            &condition.read().clone(),
            &evidence.read().clone(),
            &spare.read().clone(),
            &quantity.read().clone(),
            &entry_date.read().clone(),
            &lot_quantity.read().clone(),
            &reason.read().clone(),
            intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let confirm_id = fresh_id.clone();
    use_effect(move || {
        let wanted = match ((*submit.read()).as_ref(), intent.read().clone()) {
            (Some(Ok(Some(done))), Some(held @ WorkIntent::Change("resume", _)))
                if work_done_matches(done, &held, &confirm_id) =>
            {
                Some(done.clone())
            }
            _ => None,
        };
        if *confirm.read() != wanted {
            confirm.set(wanted);
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held)) if work_done_matches(done, &held, &view.work.id) => {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "work command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let fresh_pair = match (&receipt, intent.read().clone()) {
        (Some(done), Some(held @ WorkIntent::Change("resume", _))) => Some((done.clone(), held)),
        _ => None,
    };
    let got_fresh = fresh.read();
    let mut fresh_ok: Option<WorkDetailView> = None;
    let mut fresh_error: Option<AssetsError> = None;
    if let Some((done, held)) = &fresh_pair {
        if view.work.version > done.version {
            fresh_error = Some(AssetsError::Unavailable(
                "work command receipt mismatch".into(),
            ));
        } else {
            match got_fresh.as_ref() {
                Some(Ok(Some((fresh_done, fresh_view)))) if fresh_done == done => {
                    let closed = match held {
                        WorkIntent::Change("resume", request) => {
                            resume_closed(fresh_view, request, done)
                        }
                        _ => false,
                    };
                    if closed {
                        fresh_ok = Some(fresh_view.clone());
                    } else {
                        fresh_error = Some(AssetsError::Unavailable(
                            "work command receipt mismatch".into(),
                        ));
                    }
                }
                Some(Ok(Some(_))) => {
                    fresh_error = Some(AssetsError::Unavailable(
                        "work command receipt mismatch".into(),
                    ));
                }
                Some(Ok(None)) => {
                    if confirm.read().as_ref() == Some(done) {
                        fresh_error = Some(AssetsError::Unavailable(
                            "work command receipt mismatch".into(),
                        ));
                    }
                }
                Some(Err(error)) => fresh_error = Some(error.clone()),
                None => {}
            }
        }
    }
    let fresh_line = match fresh_ok.as_ref() {
        Some(fresh_view) => retained_block_reason(fresh_view)
            .map(|reason| format!("Blocked reason retained in history: {reason}")),
        None => None,
    };
    let form_error = fresh_error.clone().or_else(|| submit_error.clone());
    let fresh_failed = fresh_error.is_some();
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = form_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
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
    let retry_confirm = Callback::new(move |_: ()| {
        let mut f = fresh;
        f.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        confirm.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        let mut f = fresh;
        f.restart();
        on_saved.call(());
    });
    let reload_done = Callback::new(move |_: ()| {
        intent.set(None);
        confirm.set(None);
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
        let mut f = fresh;
        f.restart();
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
            if let Some(fresh_view) = &fresh_ok {
                div { class: "ast-done", role: "status",
                    p { class: "ast-empty-title", "Work updated" }
                    p { class: "ast-muted", "Work {fresh_view.work.id} is now version {fresh_view.work.version} ({fresh_view.work.state}). Reload to review the updated work order." }
                    if let Some(line) = &fresh_line {
                        p { class: "ast-muted", "{line}" }
                    }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| reload_done.call(()),
                        "Reload record"
                    }
                }
            } else if let Some(done) = receipt.as_ref().filter(|_| fresh_pair.is_none()) {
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
            } else if fresh_pair.is_some() && fresh_error.is_none() {
                div { class: "ast-done", role: "status",
                    p { class: "ast-muted", "Confirming resumed work…" }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh.call(()),
                        "Refresh work order"
                    }
                }
            } else {
                p { class: "ast-muted", "Only the current owner or an eligible reviewer can record these actions. Your permission is checked again when the action is recorded." }
                if let Some(error) = &form_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        if fresh_failed {
                                            retry_confirm.call(())
                                        } else {
                                            retry_same.call(())
                                        }
                                    },
                                    "Try again"
                                }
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
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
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
                                            s.clear();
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
    let mut live_port = use_signal(|| port.clone());
    let mut asset = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut priority = use_signal(|| "normal".to_owned());
    let mut owner = use_signal(String::new);
    let mut when_text = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateWorkRequest>);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match intent.read().clone() {
                Some(request) => p.create_work(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut s = submit;
        s.restart();
    }
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.id == format!("maintenance-{}", held.idempotency_key)
                && done.version == 1
                && done.status
                    == if held.scheduled_at.is_some() {
                        "scheduled"
                    } else {
                        "open"
                    } =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable(
                "work command receipt mismatch".into(),
            )),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && submit.pending();
    let unknown_outcome = submit_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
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
                            if !unknown_outcome {
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_same.call(()),
                                    "Try again"
                                }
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
                    disabled: submitting || unknown_outcome,
                    onclick: move |_| {
                        if intent.read().is_some() && submit.pending() {
                            return;
                        }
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
                                            s.clear();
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

#[component]
pub(crate) fn MaintenanceWorkPanel(
    port: AssignPort,
    holding_slug: String,
    view: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    MaintenanceWork(port.0, holding_slug, view, on_saved, on_dirty)
}

#[allow(non_snake_case)]
fn MaintenanceWork(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    asset: AssetDetailView,
    on_saved: Callback<()>,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let references = openable_maintenance(&asset);
    let mut picked = use_signal(|| None::<String>);
    let work = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_work_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut w = work;
        w.restart();
    }
    let retry_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
    });
    let refresh_work = Callback::new(move |_: ()| {
        let mut r = work;
        r.restart();
        on_saved.call(());
    });
    let mut work_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_work = use_signal(|| None::<Option<String>>);
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = drawer_dirty(&work_panels.read().clone());
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let request_work = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&work_panels.read().clone()), target.clone())
        {
            pending_work.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_work = Callback::new(move |_: ()| {
        pending_work.set(None);
    });
    let discard_work = Callback::new(move |_: ()| {
        let target = pending_work.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_work.set(None);
        if discard_clears(&current, &target) {
            work_panels.write().clear();
        }
    });
    let pending_work_now = pending_work.read().clone();
    if references.is_empty() {
        return rsx! {};
    }
    let rows: Vec<Row> = references
        .iter()
        .map(|reference| {
            let mut row = maintenance_reference_row(reference);
            row.id = maintenance_work_id(reference);
            row
        })
        .collect();
    let want_work = picked.read().clone();
    let got_work = work.read();
    let heading = record_heading(
        "Work",
        want_work.as_deref().unwrap_or_default(),
        selected_maintenance_history(&asset, &want_work, (*got_work).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-assign", aria_label: "Maintenance work record",
            h3 { class: "ast-h3", "Open maintenance work" }
            p { class: "ast-muted", "Open a work order recorded for this asset to schedule, start, issue spare parts, or complete it." }
            div { class: "ast-rows",
                for row in rows.clone() {
                    button {
                        key: "maintenance-{row.id}",
                        class: if want_work.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                        aria_pressed: if want_work.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| request_work.call(Some(row.id.clone())),
                        span {
                            span { class: "ast-row-title", "{row.title}" }
                            span { class: "ast-row-sub", "{row.sub}" }
                        }
                        span { class: "ast-row-amount", "{row.amount}" }
                    }
                }
            }
            if let Some(_work_id) = &want_work {
                div { class: "ast-detail-head",
                    h3 { class: "ast-h3", "{heading}" }
                    button {
                        class: "ast-btn ast-btn-ghost ast-clear",
                        onclick: move |_| request_work.call(None),
                        "Clear"
                    }
                }
                if let Some(target) = &pending_work_now {
                    div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                        p { class: "ast-muted",
                            if target.is_some() {
                                "You have unsaved changes in this work record. Leaving it will discard them."
                            } else {
                                "You have unsaved changes in this work record. Closing it will discard them."
                            }
                        }
                        div { class: "ast-form-actions",
                            button {
                                class: "ast-btn",
                                r#type: "button",
                                onclick: move |_| keep_work.call(()),
                                "Keep editing"
                            }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                r#type: "button",
                                onclick: move |_| discard_work.call(()),
                                "Discard changes"
                            }
                        }
                    }
                }
                match view((*got_work).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_work),
                    View::Ready(Some(detail)) if selected_maintenance_history(&asset, &want_work, (*got_work).as_ref()).is_some() => rsx! {
                        {work_detail_view(detail)}
                        WorkActionPanel {
                            key: "maintenance-work-actions-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_work,
                            on_dirty: Callback::new(move |value: bool| {
                                let mut panels = work_panels;
                                if panels.read().get("actions") != Some(&value) {
                                    panels.write().insert("actions".to_owned(), value);
                                }
                            }),
                        }
                        SpareJournalPanel {
                            key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            holding_slug: holding_slug.clone(),
                            work_id: detail.work.id.clone(),
                        }
                        DocPanel {
                            key: "work-docs-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(port.clone()),
                            target_type: "maintenance_work".to_owned(),
                            target_id: detail.work.id.clone(),
                            version: detail.work.version,
                            editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                            title: "Maintenance files".to_owned(),
                            work: true,
                            on_dirty: Callback::new(move |value: bool| {
                                let mut panels = work_panels;
                                if panels.read().get("docs") != Some(&value) {
                                    panels.write().insert("docs".to_owned(), value);
                                }
                            }),
                        }
                    },
                    View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Ready(None) => not_found("Maintenance work not found"),
                }
            }
        }
    }
}

#[component]
pub(crate) fn SupportIssuePanel(port: AssignPort, holding_slug: String, asset_id: String, version: i64) -> Element {
    SupportIssue(port.0, holding_slug, asset_id, version)
}

#[allow(non_snake_case)]
fn SupportIssue(
    port: Arc<dyn AssetsPort>,
    holding_slug: String,
    asset_id: String,
    version: i64,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = asset_id.clone();
    let issue = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.support_issue_path(&want, version).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut i = issue;
        i.restart();
    }
    let got = issue.read();
    let retry = Callback::new(move |_: ()| {
        let mut resource = issue;
        resource.restart();
    });
    let href = match view((*got).as_ref()) {
        View::Ready(Some(path)) => support_issue_href(&holding_slug, path),
        _ => None,
    };
    rsx! {
        div {
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(None) => rsx! {},
                View::Ready(Some(_)) => {
                    if let Some(href) = href {
                        rsx! {
                            a { class: "ast-btn ast-btn-ghost", href: "{href}", "Report an asset issue" }
                        }
                    } else {
                        rsx! {}
                    }
                }
            }
        }
    }
}

#[component]
fn DowntimePanel(port: AssignPort, holding_slug: String) -> Element {
    DowntimeEvidencePanel(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn DowntimeEvidencePanel(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let now_ms = erpx_client::now_ms().unwrap_or(0);
    let mut search_text = use_signal(String::new);
    let mut from_text = use_signal(move || datetime_input_text(downtime_default_from(now_ms)));
    let mut to_text = use_signal(move || datetime_input_text(now_ms));
    let mut current_query = use_signal(|| None::<DowntimeQuery>);
    let mut cursor_stack = use_signal(Vec::<Option<(i64, String)>>::new);
    let mut validation = use_signal(|| None::<String>);
    let mut picked_work = use_signal(|| None::<String>);
    let evidence = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match current_query.read().clone() {
                Some(request) => p.list_downtime(&request).await,
                None => Ok(DowntimePage {
                    items: Vec::new(),
                    has_next: false,
                }),
            }
        }
    });
    let work_record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked_work.read().clone();
            match want {
                Some(id) => p.get_work_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut e = evidence;
        e.restart();
        let mut r = work_record;
        r.restart();
    }
    let got = evidence.read();
    let (page_items, page_has_next, list_error) = match view((*got).as_ref()) {
        View::Fail(error) => (Vec::new(), false, Some(error.clone())),
        View::Ready(page) => (page.items.clone(), page.has_next, None),
        View::Wait => (Vec::new(), false, None),
    };
    let submitted = current_query.read().is_some();
    let waiting = (*got).is_none() && submitted;
    let stack_now = cursor_stack.read().clone();
    let search_now = search_text.read().clone();
    let from_now = from_text.read().clone();
    let to_now = to_text.read().clone();
    let validation_now = validation.read().clone();
    let query_for_search = (search_now.clone(), from_now.clone(), to_now.clone());
    let retry = Callback::new(move |_: ()| {
        let mut resource = evidence;
        resource.restart();
    });
    let review = Callback::new(move |_: ()| {
        let (text, from, to) = query_for_search.clone();
        if let Some(message) = downtime_input_error(&from, &to, &text) {
            validation.set(Some(message.to_owned()));
            return;
        }
        let (Some(from_ms), Some(to_ms)) = (work_datetime_ms(&from), work_datetime_ms(&to)) else {
            validation.set(Some(
                "Enter valid window dates and times in UTC.".to_owned(),
            ));
            return;
        };
        validation.set(None);
        picked_work.set(None);
        cursor_stack.set(Vec::new());
        current_query.set(Some(DowntimeQuery {
            from_ms,
            to_ms,
            text: text.trim().to_owned(),
            limit: LIST_PAGE_SIZE as i32,
            cursor_ended_at: None,
            cursor_id: None,
            record_id: None,
        }));
        let mut resource = evidence;
        resource.restart();
    });
    let items_for_next = page_items.clone();
    let query_for_next = current_query.read().clone();
    let older = Callback::new(move |_: ()| {
        let Some((ended_at, id)) = downtime_next_cursor(&items_for_next) else {
            return;
        };
        let Some(mut request) = query_for_next.clone() else {
            return;
        };
        let previous = request
            .cursor_id
            .clone()
            .map(|cursor_id| (request.cursor_ended_at.unwrap_or(0), cursor_id));
        picked_work.set(None);
        cursor_stack.write().push(previous);
        request.cursor_ended_at = Some(ended_at);
        request.cursor_id = Some(id);
        current_query.set(Some(request));
        let mut resource = evidence;
        resource.restart();
    });
    let newer = Callback::new(move |_: ()| {
        let Some(mut request) = current_query.read().clone() else {
            return;
        };
        picked_work.set(None);
        let previous = cursor_stack.write().pop().unwrap_or(None);
        match previous {
            Some((ended_at, id)) => {
                request.cursor_ended_at = Some(ended_at);
                request.cursor_id = Some(id);
            }
            None => {
                request.cursor_ended_at = None;
                request.cursor_id = None;
            }
        }
        current_query.set(Some(request));
        let mut resource = evidence;
        resource.restart();
    });
    let rows: Vec<Row> = openable_downtime(&page_items)
        .iter()
        .map(|evidence| {
            let mut row = downtime_row(evidence);
            row.id = downtime_work_id(evidence);
            row
        })
        .collect();
    let want_work = picked_work.read().clone();
    let got_work = work_record.read();
    let heading = record_heading(
        "Downtime work",
        want_work.as_deref().unwrap_or_default(),
        selected_work_detail(&want_work, (*got_work).as_ref()).is_some(),
    );
    let retry_work = Callback::new(move |_: ()| {
        let mut r = work_record;
        r.restart();
    });
    let refresh_work = Callback::new(move |_: ()| {
        let mut r = work_record;
        r.restart();
    });
    let detail_port = port.clone();
    rsx! {
        div { class: "ast-assign", aria_label: "Downtime evidence",
            h3 { class: "ast-h3", "Downtime evidence" }
            p { class: "ast-muted", "Completed and cancelled work with recorded downtime, newest first. Times are UTC. Open an entry to review its work history and spare parts issued. Your permission is checked again when evidence loads." }
            label { class: "ast-form-label", r#for: "ast-downtime-search",
                "Search work or asset"
                input {
                    id: "ast-downtime-search",
                    class: "ast-input",
                    value: "{search_now}",
                    oninput: move |event| search_text.set(event.value()),
                }
            }
            label { class: "ast-form-label", r#for: "ast-downtime-from",
                "Window start (UTC)"
                input {
                    id: "ast-downtime-from",
                    class: "ast-input",
                    r#type: "datetime-local",
                    value: "{from_now}",
                    oninput: move |event| from_text.set(event.value()),
                }
            }
            label { class: "ast-form-label", r#for: "ast-downtime-to",
                "Window end (UTC)"
                input {
                    id: "ast-downtime-to",
                    class: "ast-input",
                    r#type: "datetime-local",
                    value: "{to_now}",
                    oninput: move |event| to_text.set(event.value()),
                }
            }
            if let Some(message) = &validation_now {
                p { class: "ast-error", role: "alert", "{message}" }
            }
            div { class: "ast-form-actions",
                button {
                    class: "ast-btn",
                    r#type: "button",
                    disabled: waiting,
                    onclick: move |_| review.call(()),
                    "Review downtime evidence"
                }
            }
            if !submitted {
                p { class: "ast-muted", "Choose a window and search to review recorded downtime." }
            }
            if waiting {
                p { class: "ast-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry)}
            }
            if submitted && !waiting && list_error.is_none() {
                if rows.is_empty() {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No downtime evidence in this window" }
                        p { class: "ast-muted", "Try a wider window or different search text." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want_work.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want_work.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked_work.set(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
                if let Some(_work_id) = &want_work {
                    div { class: "ast-detail-head",
                        h3 { class: "ast-h3", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| picked_work.set(None),
                            "Clear"
                        }
                    }
                    match view((*got_work).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                fail_block(error, retry_work)
                            }
                        },
                        View::Ready(Some(detail)) if selected_work_detail(&want_work, (*got_work).as_ref()).is_some() => rsx! {
                            {work_detail_view(detail)}
                            WorkActionPanel {
                                key: "downtime-work-actions-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(detail_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_work,
                                on_dirty: Callback::new(|_: bool| {}),
                            }
                            SpareJournalPanel {
                                key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(detail_port.clone()),
                                holding_slug: holding_slug.clone(),
                                work_id: detail.work.id.clone(),
                            }
                            DocPanel {
                                key: "work-docs-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(detail_port.clone()),
                                target_type: "maintenance_work".to_owned(),
                                target_id: detail.work.id.clone(),
                                version: detail.work.version,
                                editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                                title: "Maintenance files".to_owned(),
                                work: true,
                                on_dirty: Callback::new(|_: bool| {}),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => not_found("Downtime work not found"),
                    }
                }
                if page_has_next || !stack_now.is_empty() {
                    div { class: "ast-more",
                        if !stack_now.is_empty() {
                            button {
                                class: "ast-btn ast-btn-ghost",
                                r#type: "button",
                                onclick: move |_| newer.call(()),
                                "Newer evidence"
                            }
                        }
                        if page_has_next {
                            button {
                                class: "ast-btn ast-btn-ghost",
                                r#type: "button",
                                onclick: move |_| older.call(()),
                                "Older evidence"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WorkList(port: Arc<dyn AssetsPort>, holding_slug: String) -> Element {
    WorkListStatus(port, holding_slug, String::new())
}

pub fn WorkListStatus(port: Arc<dyn AssetsPort>, holding_slug: String, status: String) -> Element {
    let status = status.trim().to_owned();
    if !holding_slug_ok(&holding_slug) {
        return rsx! {
            div { class: "ast-root",
                style { "{CSS}" }
                {head("Maintenance", &holding_slug)}
                section { class: "ast-card", aria_label: "Maintenance",
                    {record_unavailable_block()}
                }
            }
        };
    }
    let scope = port_scope(&holding_slug, &port, &format!("status:{status}"));
    rsx! {
        WorkListBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            status,
        }
    }
}

#[component]
fn WorkListBodyView(port: AssignPort, holding_slug: String, status: String) -> Element {
    WorkListBody(port.0, holding_slug, status)
}

#[allow(non_snake_case)]
fn WorkListBody(port: Arc<dyn AssetsPort>, holding_slug: String, status: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.list_work().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut dirty_panels = use_signal(|| BTreeMap::<String, bool>::new());
    let mut pending_close = use_signal(|| None::<Option<String>>);
    let mut shown = use_signal(|| LIST_PAGE_SIZE);
    let mut term = use_signal(String::new);
    let mut state = use_signal(|| status.clone());
    let mut priority = use_signal(String::new);
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_work_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let open_port = port.clone();
    let workspace = use_resource(move || {
        let p = live_port.peek().clone();
        async move { p.get_work_workspace().await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut w = workspace;
        w.restart();
    }
    let got = list.read();
    let shown_now = *shown.read();
    let term_now = term.read().clone();
    let state_now = state.read().clone();
    let priority_now = priority.read().clone();
    let (rows, total, filtered_total, list_error, states, priorities) =
        match view((*got).as_ref()) {
            View::Ready(page) => (
                work_page_rows_filtered(page, &term_now, &state_now, &priority_now, shown_now),
                page.items.len(),
                matching_work(page, &term_now, &state_now, &priority_now).len(),
                None,
                work_states(page),
                work_priorities(page),
            ),
            View::Fail(error) => (Vec::new(), 0, 0, Some(error.clone()), Vec::new(), Vec::new()),
            View::Wait => (Vec::new(), 0, 0, None, Vec::new(), Vec::new()),
        };
    let visible = shown_count(filtered_total, shown_now);
    let waiting = (*got).is_none();
    let ready = matches!(view((*got).as_ref()), View::Ready(_));
    let got_record = record.read();
    let picked_now = picked.read().clone();
    let want = work_pick_after_detail(
        &kept_work_drawer_pick(
            &picked_now,
            &rows,
            ready,
            drawer_dirty(&dirty_panels.read().clone()),
            match (*got_record).as_ref() {
                Some(Ok(Some(detail))) => Some(detail),
                _ => None,
            },
        ),
        (*got_record).as_ref(),
    );
    let heading = record_heading(
        "Work",
        want.as_deref().unwrap_or_default(),
        selected_work_detail(&want, (*got_record).as_ref()).is_some(),
    );
    let mut scope_denied = use_signal(|| false);
    use_effect(move || {
        let raw = picked.read().clone();
        let detail = record.read();
        let settled = work_pick_after_detail(&raw, (*detail).as_ref());
        if raw.is_some() && settled.is_none() {
            let mut current = picked;
            if current.read().is_some() {
                current.set(None);
            }
            let mut panels = dirty_panels;
            panels.write().clear();
            let mut pending = pending_close;
            pending.set(None);
            let mut denied = scope_denied;
            if !*denied.read() {
                denied.set(true);
            }
        } else if settled.is_some() {
            let mut denied = scope_denied;
            if *denied.read() {
                denied.set(false);
            }
        }
    });
    let request_switch = Callback::new(move |target: Option<String>| {
        if same_pick(&picked.read().clone(), &target) {
            return;
        }
        if let Some(held) =
            guard_close(drawer_dirty(&dirty_panels.read().clone()), target.clone())
        {
            pending_close.set(Some(held));
        } else {
            picked.set(target);
        }
    });
    let keep_editing = Callback::new(move |_: ()| {
        pending_close.set(None);
    });
    let discard_switch = Callback::new(move |_: ()| {
        let target = pending_close.read().clone().flatten();
        let current = picked.read().clone();
        picked.set(target.clone());
        pending_close.set(None);
        if discard_clears(&current, &target) {
            dirty_panels.write().clear();
        }
    });
    let pending_now = pending_close.read().clone();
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
    let downtime_port = port.clone();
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
                if !waiting && list_error.is_none() && total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No work yet" }
                        p { class: "ast-muted", "Opened work orders will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 {
                    label { class: "ast-form-label", r#for: "ast-work-search",
                        "Search work"
                        input {
                            id: "ast-work-search",
                            class: "ast-input",
                            value: "{term_now}",
                            oninput: move |event| {
                                term.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-work-state",
                        "State"
                        select {
                            id: "ast-work-state",
                            class: "ast-input",
                            value: "{state_now}",
                            onchange: move |event| {
                                state.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All states" }
                            for option in states.clone() {
                                option { key: "wst-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                    label { class: "ast-form-label", r#for: "ast-work-priority",
                        "Priority"
                        select {
                            id: "ast-work-priority",
                            class: "ast-input",
                            value: "{priority_now}",
                            onchange: move |event| {
                                priority.set(event.value());
                                shown.set(LIST_PAGE_SIZE);
                            },
                            option { value: "", "All priorities" }
                            for option in priorities.clone() {
                                option { key: "wpr-{option}", value: "{option}", "{option}" }
                            }
                        }
                    }
                }
                if !waiting && list_error.is_none() && total > 0 && filtered_total == 0 {
                    div { class: "ast-empty",
                        p { class: "ast-empty-title", "No work matches these filters" }
                        p { class: "ast-muted", "Try another search or filter." }
                    }
                }
                div { class: "ast-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "ast-row ast-row-active" } else { "ast-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| request_switch.call(Some(row.id.clone())),
                            span {
                                span { class: "ast-row-title", "{row.title}" }
                                span { class: "ast-row-sub", "{row.sub}" }
                            }
                            span { class: "ast-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && has_next_page(filtered_total, shown_now) {
                    div { class: "ast-more",
                        button {
                            class: "ast-btn ast-btn-ghost",
                            onclick: move |_| {
                                let next = next_shown(filtered_total, *shown.read());
                                shown.set(next);
                            },
                            "Load next page"
                        }
                        p { class: "ast-muted", "Showing {visible} of {filtered_total}" }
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
            section { class: "ast-card", aria_label: "Downtime evidence",
                DowntimePanel {
                    port: AssignPort(downtime_port.clone()),
                    holding_slug: holding_slug.clone(),
                }
            }
            if *scope_denied.read() {
                {record_unavailable_block()}
            }
            if let Some(_id) = &want {
                section { class: "ast-card", aria_label: "Work record",
                    div { class: "ast-detail-head",
                        h2 { class: "ast-h2", "{heading}" }
                        button {
                            class: "ast-btn ast-btn-ghost ast-clear",
                            onclick: move |_| request_switch.call(None),
                            "Clear"
                        }
                    }
                    if let Some(target) = &pending_now {
                        div { class: "ast-load-error", role: "alertdialog", aria_label: "Unsaved changes",
                            p { class: "ast-muted",
                                if target.is_some() {
                                    "You have unsaved changes in this work record. Leaving it will discard them. Your filters stay as they are."
                                } else {
                                    "You have unsaved changes in this work record. Closing it will discard them. Your filters stay as they are."
                                }
                            }
                            div { class: "ast-form-actions",
                                button {
                                    class: "ast-btn",
                                    r#type: "button",
                                    onclick: move |_| keep_editing.call(()),
                                    "Keep editing"
                                }
                                button {
                                    class: "ast-btn ast-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| discard_switch.call(()),
                                    "Discard changes"
                                }
                            }
                        }
                    }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Fail(error) => {
                            if record_unavailable(error) {
                                record_unavailable_block()
                            } else {
                                fail_block(error, retry_record)
                            }
                        },
                        View::Ready(Some(detail)) if selected_work_detail(&want, (*got_record).as_ref()).is_some() => rsx! {
                            {work_detail_view(detail)}
                            WorkActionPanel {
                                key: "work-actions-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(open_port.clone()),
                                view: detail.clone(),
                                on_saved: refresh_record,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("actions") != Some(&value) {
                                        panels.write().insert("actions".to_owned(), value);
                                    }
                                }),
                            }
                            SpareJournalPanel {
                                key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(open_port.clone()),
                                holding_slug: holding_slug.clone(),
                                work_id: detail.work.id.clone(),
                            }
                            DocPanel {
                                key: "work-docs-{detail.work.id}-v{detail.work.version}",
                                port: AssignPort(open_port.clone()),
                                target_type: "maintenance_work".to_owned(),
                                target_id: detail.work.id.clone(),
                                version: detail.work.version,
                                editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                                title: "Maintenance files".to_owned(),
                                work: true,
                                on_dirty: Callback::new(move |value: bool| {
                                    let mut panels = dirty_panels;
                                    if panels.read().get("docs") != Some(&value) {
                                        panels.write().insert("docs".to_owned(), value);
                                    }
                                }),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "ast-muted", "Loading…" } },
                        View::Ready(None) => not_found("Work not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WorkRecord(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let scope = port_scope(&holding_slug, &port, &id);
    rsx! {
        WorkRecordBodyView {
            key: "{scope}",
            port: AssignPort(port),
            holding_slug,
            id,
        }
    }
}

#[component]
fn WorkRecordBodyView(port: AssignPort, holding_slug: String, id: String) -> Element {
    WorkRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn WorkRecordBody(port: Arc<dyn AssetsPort>, holding_slug: String, id: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let want = id.clone();
    let record = use_resource(move || {
        let p = live_port.peek().clone();
        let want = want.clone();
        async move { p.get_work_detail(&want).await }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut r = record;
        r.restart();
    }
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
    let heading = record_heading(
        "Work",
        &id,
        selected_work_detail(&Some(id.clone()), (*got).as_ref()).is_some(),
    );
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head("Work", &holding_slug)}
            section { class: "ast-card", aria_label: "Work record",
                h2 { class: "ast-h2", "{heading}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "ast-muted", "Loading…" } },
                    View::Fail(error) => {
                        if record_unavailable(error) {
                            record_unavailable_block()
                        } else {
                            fail_block(error, retry)
                        }
                    },
                    View::Ready(Some(detail)) if selected_work_detail(&Some(id.clone()), (*got).as_ref()).is_some() => rsx! {
                        {work_detail_view(detail)}
                        WorkActionPanel {
                            key: "work-actions-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(assign_port.clone()),
                            view: detail.clone(),
                            on_saved: refresh_record,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                        SpareJournalPanel {
                            key: "spare-journals-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(assign_port.clone()),
                            holding_slug: holding_slug.clone(),
                            work_id: detail.work.id.clone(),
                        }
                        DocPanel {
                            key: "work-docs-{detail.work.id}-v{detail.work.version}",
                            port: AssignPort(assign_port.clone()),
                            target_type: "maintenance_work".to_owned(),
                            target_id: detail.work.id.clone(),
                            version: detail.work.version,
                            editable: detail.can_create && detail.maintenance_settle_existing != Some(false),
                            title: "Maintenance files".to_owned(),
                            work: true,
                            on_dirty: Callback::new(|_: bool| {}),
                        }
                    },
                    View::Ready(Some(_)) => record_unavailable_block(),
                    View::Ready(None) => record_unavailable_block(),
                }
            }
        }
    }
}

pub const WORK_ROLE_CHANGED_TEXT: &str =
    "Your access or selected role changed. Review the current choices and choose again.";

pub const WORK_ROLE_NONE_TEXT: &str =
    "No current role and package can open this page. Return to Apps to choose a workspace.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub label: String,
    pub purchase_purpose: String,
    pub source_record: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleChoices {
    pub company_id: String,
    pub company_name: String,
    pub revision: i64,
    pub selected_id: Option<String>,
    pub target: Option<String>,
    pub options: Vec<WorkRoleOption>,
}

pub enum WorkRoleView<'a> {
    Denied,
    Wait,
    SignIn,
    Empty,
    Fail(&'a AssetsError),
    Redirect(String),
    Ready(&'a WorkRoleChoices),
}

fn work_role_id_ok(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 128
}

pub fn work_role_access_label(
    purpose: &str,
    source_record: bool,
    th: bool,
) -> Option<&'static str> {
    if source_record {
        return Some(if th {
            "เฉพาะงานที่ได้รับสิทธิ์"
        } else {
            "Authorized work"
        });
    }
    match purpose {
        "new-work" => None,
        "history" => Some(if th {
            "ประวัติเท่านั้น"
        } else {
            "History only"
        }),
        _ => Some(if th {
            "งานเดิมและประวัติ"
        } else {
            "Existing work and history"
        }),
    }
}

pub fn work_role_visible(choices: &WorkRoleChoices, company_id: &str) -> Vec<WorkRoleOption> {
    if !work_role_id_ok(company_id) || choices.company_id != company_id || choices.revision < 0 {
        return Vec::new();
    }
    choices
        .options
        .iter()
        .filter(|option| {
            work_role_id_ok(&option.assignment_id)
                && option.assignment_version > 0
                && !option.label.trim().is_empty()
        })
        .cloned()
        .collect()
}

pub fn work_role_launch_path(company_id: &str, target: &str) -> String {
    format!(
        "/launch?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
    )
}

pub fn work_role_choose_path(company_id: &str, target: &str, access_changed: bool) -> String {
    let base = format!(
        "/choose-work-role?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
    );
    if access_changed {
        format!("{base}&notice=access-changed")
    } else {
        base
    }
}

pub fn work_role_sign_in_path(company_id: &str, target: &str) -> String {
    format!(
        "/sso/start?next={}",
        erpx_client::wire::escape(&work_role_launch_path(company_id, target))
    )
}

pub fn work_role_launch_action(holding_routing: bool, audience: &str) -> String {
    if holding_routing && !audience.trim().is_empty() {
        format!("/launch?app={}", erpx_client::wire::escape(audience.trim()))
    } else {
        "/launch".to_owned()
    }
}

pub fn work_role_view<'a>(
    valid_input: bool,
    notice_access_changed: bool,
    company_id: &str,
    target: &str,
    result: Option<&'a Result<WorkRoleChoices, AssetsError>>,
) -> WorkRoleView<'a> {
    if !valid_input {
        return WorkRoleView::Denied;
    }
    match result {
        None => WorkRoleView::Wait,
        Some(Err(AssetsError::Unauthorized)) => WorkRoleView::SignIn,
        Some(Err(AssetsError::Forbidden | AssetsError::NotFound)) => WorkRoleView::Empty,
        Some(Err(error)) => WorkRoleView::Fail(error),
        Some(Ok(choices)) => {
            let live = choices
                .target
                .as_deref()
                .is_some_and(|value| !value.is_empty());
            if work_role_visible(choices, company_id).is_empty() {
                WorkRoleView::Empty
            } else if live && !notice_access_changed {
                WorkRoleView::Redirect(work_role_launch_path(company_id, target))
            } else {
                WorkRoleView::Ready(choices)
            }
        }
    }
}

#[allow(non_snake_case)]
#[allow(clippy::too_many_arguments)]
pub fn ChooseWorkRole(
    valid_input: bool,
    notice_access_changed: bool,
    holding_routing: bool,
    audience: String,
    company_id: String,
    target: String,
    apps_href: String,
    product_label: String,
    th: bool,
    choices: Option<Result<WorkRoleChoices, AssetsError>>,
) -> Element {
    let view = work_role_view(
        valid_input,
        notice_access_changed,
        &company_id,
        &target,
        choices.as_ref(),
    );
    let heading = if th {
        "เลือกบทบาททำงาน"
    } else {
        "Choose a work role"
    };
    let instruction = if th {
        "เลือกบทบาทที่จะใช้ในพื้นที่ทำงานนี้"
    } else {
        "Choose the role to use in this workspace."
    };
    let changed_text = if th {
        "สิทธิ์หรือบทบาทเปลี่ยนไป โปรดตรวจรายการล่าสุดและเลือกอีกครั้ง"
    } else {
        WORK_ROLE_CHANGED_TEXT
    };
    let none_text = if th {
        "ไม่มีบทบาทและแพ็กเกจที่พร้อมใช้สำหรับหน้านี้ โปรดกลับไปเลือกพื้นที่ทำงาน"
    } else {
        WORK_ROLE_NONE_TEXT
    };
    let submit_text = if th { "ใช้บทบาทนี้" } else { "Use this role" };
    let sign_in_text = if th { "เข้าสู่ระบบ" } else { "Sign in" };
    let sign_in_path = work_role_sign_in_path(&company_id, &target);
    let is_sign_in = matches!(view, WorkRoleView::SignIn);
    let is_empty = matches!(view, WorkRoleView::Empty);
    let launch_action = work_role_launch_action(holding_routing, &audience);
    let (state_text, redirect_now, choices_now) = match view {
        WorkRoleView::Denied => (Some(error_line(&AssetsError::NotFound)), None, None),
        WorkRoleView::Wait => (Some("Loading…".to_owned()), None, None),
        WorkRoleView::SignIn => (Some(SIGN_IN_TEXT.to_owned()), None, None),
        WorkRoleView::Empty => (Some(none_text.to_owned()), None, None),
        WorkRoleView::Fail(error) => (Some(error_line(error)), None, None),
        WorkRoleView::Redirect(path) => (None, Some(path), None),
        WorkRoleView::Ready(choices) => (None, None, Some(choices.clone())),
    };
    rsx! {
        div { class: "ast-root",
            style { "{CSS}" }
            {head(heading, &audience)}
            if let Some(text) = &state_text {
                p { class: "ast-muted", role: "alert", "{text}" }
            }
            if is_sign_in {
                a { class: "ast-btn ast-btn-ghost", href: "{sign_in_path}", "{sign_in_text}" }
            }
            if is_empty && !apps_href.is_empty() {
                a { class: "ast-btn ast-btn-ghost", href: "{apps_href}", "Apps" }
            }
            if let Some(choices_now) = &choices_now {
                p { class: "ast-muted", "{choices_now.company_name} · {product_label}" }
                p { class: "ast-muted", "{instruction}" }
                if notice_access_changed {
                    p { class: "ast-muted", role: "alert", "{changed_text}" }
                }
                for option in work_role_visible(choices_now, &company_id) {
                    form {
                        key: "{option.assignment_id}",
                        method: "post",
                        action: "{launch_action}",
                        strong { "{option.label}" }
                        if let Some(detail) = work_role_access_label(&option.purchase_purpose, option.source_record, th) {
                            span { class: "ast-muted", " {detail}" }
                        }
                        input { type: "hidden", name: "companyId", value: "{company_id}" }
                        input { type: "hidden", name: "next", value: "{target}" }
                        input { type: "hidden", name: "assignmentId", value: "{option.assignment_id}" }
                        input { type: "hidden", name: "assignmentVersion", value: "{option.assignment_version}" }
                        input { type: "hidden", name: "revision", value: "{choices_now.revision}" }
                        div {
                            button { class: "ast-btn", type: "submit", "{submit_text}" }
                        }
                    }
                }
            }
            if let Some(path) = &redirect_now {
                meta { http_equiv: "refresh", content: "0;url={path}" }
                a { class: "ast-btn", href: "{path}", "Continue" }
            }
        }
    }
}
