use std::collections::HashSet;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, CalculateScenario, CalendarCommand, CalendarDay, CompleteOperation, CreateSpec,
    ExistingConfirmInput, ExistingView, FlowAssign, InitialAllocation, InitialFlow, InitialLine,
    InitialProduct, InitialReadiness, InitialReceipt, InitialRecord, InitialSelection,
    InitialView, ManufacturingError,
    ManufacturingPort, MasterProduct, MasterWarehouse, MaterialAllocation, Order, OrderEvent,
    OrderEventPage, OrderPage, OutputAllocation, PostingAccount, PostingChart, PostingCommand,
    PostingConfig, PostingDefaults, PostingInput, PostingView, PrepAccountInput,
    PrepAccountReceipt, PrepChartInput,
    PrepChartReceipt, PrepCommand, PrepDecisionInput, PrepPeriodInput, PrepPeriodReceipt,
    PrepProfileInput, PrepRateInput, PrepRateReceipt, PrepView, PrepareInitial, Profile,
    ProfileAccount, ProfileView, Recommendation, RecommendationCommand, RecommendationPage,
    ReportOrder, Resource, ResourceCommand, ResourceInput, ResourcePage, SaveCalendar, Scenario,
    ScenarioComparison, ScenarioDetail, ScenarioPage, ScenarioShortage, Spec, SpecDetail,
    SpecDetailOperation,
    SpecLine, SpecOp, SpecPage,
};

const CSS: &str = include_str!("manufacturing.css");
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
    Fail(&'a ManufacturingError),
    Ready(&'a T),
}

pub fn view<'a, T>(
    value: Option<&'a Result<T, ManufacturingError>>,
) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn qty(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let abs = milli.unsigned_abs();
    let whole = grouped(abs / 1000);
    format!("{sign}{whole}.{:03}", abs % 1000)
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

pub fn error_line(error: &ManufacturingError) -> String {
    match error {
        ManufacturingError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ManufacturingError::Forbidden => {
            "You don't have permission to do this in this workspace. Ask an administrator if you need access."
                .to_owned()
        }
        ManufacturingError::NotFound => "That record was not found.".to_owned(),
        ManufacturingError::Unavailable(message) => message.clone(),
        ManufacturingError::Invalid(message) => message.clone(),
        ManufacturingError::Conflict(message) => message.clone(),
    }
}

const NONCE_TEXT: &str =
    "A secure submission key could not be created. Reload the page, then try again.";

fn mint() -> Option<String> {
    erpx_client::new_intent_nonce()
}

fn port_stale(live: &Signal<Arc<dyn ManufacturingPort>>, port: &Arc<dyn ManufacturingPort>) -> bool {
    let cur = live.peek();
    !Arc::ptr_eq(&*cur, port)
}

fn pair_stale(
    live: &Signal<(Arc<dyn ManufacturingPort>, String)>,
    port: &Arc<dyn ManufacturingPort>,
    id: &str,
) -> bool {
    let cur = live.peek();
    !Arc::ptr_eq(&cur.0, port) || cur.1.as_str() != id
}

fn pick_moved(want: &Option<String>, live: &Option<String>) -> bool {
    want != live
}

fn pick_stale(
    live_port: &Signal<Arc<dyn ManufacturingPort>>,
    port: &Arc<dyn ManufacturingPort>,
    picked: &Signal<Option<String>>,
    want: &Option<String>,
) -> bool {
    port_stale(live_port, port) || pick_moved(want, &picked.peek())
}

fn clear<T: 'static>(r: dioxus::hooks::Resource<T>) {
    let mut r = r;
    r.clear();
    r.restart();
}

pub fn action_label(action: &str) -> &'static str {
    match action {
        "approve" => "Approve specification",
        "reject" => "Reject specification",
        "retire" => "Retire specification",
        _ => "Review specification",
    }
}

pub fn review_actions(state: &str) -> Vec<&'static str> {
    match state {
        "draft" => vec!["approve", "reject"],
        "approved" => vec!["retire"],
        _ => Vec::new(),
    }
}

pub fn scenario_totals(page: &ScenarioPage) -> Option<(i64, usize)> {
    let mut demand: i64 = 0;
    let mut shortages: usize = 0;
    for scenario in &page.items {
        demand = demand.checked_add(scenario.demand_quantity_milli)?;
        shortages = shortages.checked_add(scenario.shortage_count)?;
    }
    Some((demand, shortages))
}

pub fn qty_text_ok(text: &str) -> bool {
    let trimmed = text.trim();
    let dotted = trimmed.contains('.');
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    (1..=12).contains(&whole.len())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && (!dotted || !fraction.is_empty())
        && fraction.len() <= 3
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
        && trimmed.bytes().any(|byte| (b'1'..=b'9').contains(&byte))
}

pub fn reason_ok(text: &str) -> bool {
    let trimmed = text.trim();
    (3..=3000).contains(&trimmed.chars().count()) && trimmed.len() <= 3000
}

fn clean_id(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed.len() > 180
        || trimmed.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draft_spec(
    name: &str,
    mode: &str,
    output: &str,
    batch: &str,
    yield_text: &str,
    line_product: &str,
    line_qty: &str,
    line_group: &str,
    op_resource: &str,
    op_name: &str,
    op_setup: &str,
    op_run: &str,
) -> Result<CreateSpec, String> {
    let name = name.trim();
    if !(2..=160).contains(&name.chars().count()) {
        return Err("Give the specification a name of at least 2 characters.".to_owned());
    }
    if !matches!(mode, "bom" | "formula") {
        return Err("Choose BOM or formula mode.".to_owned());
    }
    let output = clean_id(output)
        .ok_or_else(|| "Give the output product id.".to_owned())?;
    if !qty_text_ok(batch) {
        return Err("Batch quantity must be a positive amount such as 12.5.".to_owned());
    }
    let yield_bps: i64 = yield_text
        .trim()
        .parse()
        .map_err(|_| "Expected yield must be a whole number of basis points.".to_owned())?;
    if !(1..=20_000).contains(&yield_bps) {
        return Err("Expected yield must be between 1 and 20000 basis points.".to_owned());
    }
    let line_product = clean_id(line_product)
        .ok_or_else(|| "Give the material product id for the line.".to_owned())?;
    if line_product == output {
        return Err("The material must differ from the output product.".to_owned());
    }
    if !qty_text_ok(line_qty) {
        return Err("Line quantity must be a positive amount such as 2.25.".to_owned());
    }
    let group = line_group.trim();
    let substitution_group = if group.is_empty() {
        None
    } else if (1..=80).contains(&group.chars().count()) {
        Some(group.to_owned())
    } else {
        return Err("Substitution group must be at most 80 characters.".to_owned());
    };
    let op_bits = [op_resource, op_name, op_setup, op_run];
    let operations = if op_bits.iter().all(|bit| bit.trim().is_empty()) {
        Vec::new()
    } else {
        let resource = clean_id(op_resource)
            .ok_or_else(|| "Give the operation resource id.".to_owned())?;
        let op_name = op_name.trim();
        if !(2..=160).contains(&op_name.chars().count()) {
            return Err("Give the operation a name of at least 2 characters.".to_owned());
        }
        let setup: i64 = op_setup.trim().parse().map_err(|_| {
            "Setup minutes must be a whole number, zero or more.".to_owned()
        })?;
        if setup < 0 {
            return Err("Setup minutes must be zero or more.".to_owned());
        }
        let run: i64 = op_run
            .trim()
            .parse()
            .map_err(|_| "Run minutes per batch must be a whole number.".to_owned())?;
        if run < 1 {
            return Err("Run minutes per batch must be at least 1.".to_owned());
        }
        vec![SpecOp {
            resource_id: resource,
            name: op_name.to_owned(),
            setup_minutes: setup,
            run_minutes_per_batch: run,
        }]
    };
    Ok(CreateSpec {
        name: name.to_owned(),
        mode: mode.to_owned(),
        output_product_id: output,
        batch_quantity: batch.trim().to_owned(),
        expected_yield_bps: yield_bps,
        lines: vec![SpecLine {
            product_id: line_product,
            quantity: line_qty.trim().to_owned(),
            substitution_group,
        }],
        operations,
    })
}

pub fn parse_spec_extra_lines(text: &str, output: &str) -> Result<Vec<SpecLine>, String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() != 2 && fields.len() != 3 {
            return Err(
                "Each extra material line needs a product id, quantity and optional group."
                    .to_owned(),
            );
        }
        let product_id = clean_id(fields[0])
            .ok_or_else(|| "Give the material product id for each extra line.".to_owned())?;
        if product_id == output {
            return Err("The material must differ from the output product.".to_owned());
        }
        if !qty_text_ok(fields[1]) {
            return Err("Extra line quantity must be a positive amount such as 2.25.".to_owned());
        }
        let group_raw = if fields.len() == 3 { fields[2] } else { "" };
        let substitution_group = if group_raw.is_empty() {
            None
        } else if (1..=80).contains(&group_raw.chars().count())
            && !group_raw.chars().any(char::is_control)
        {
            Some(group_raw.to_owned())
        } else {
            return Err("Substitution group must be at most 80 characters.".to_owned());
        };
        out.push(SpecLine {
            product_id,
            quantity: fields[1].to_owned(),
            substitution_group,
        });
    }
    Ok(out)
}

pub fn parse_spec_extra_ops(text: &str) -> Result<Vec<SpecOp>, String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.splitn(4, ',').map(str::trim).collect();
        if fields.len() != 4 {
            return Err(
                "Each extra operation needs resource id, setup minutes, run minutes and name."
                    .to_owned(),
            );
        }
        let resource_id = clean_id(fields[0])
            .ok_or_else(|| "Give the operation resource id for each extra operation.".to_owned())?;
        let setup_minutes: i64 = fields[1]
            .parse()
            .map_err(|_| "Setup minutes must be a whole number, zero or more.".to_owned())?;
        if setup_minutes < 0 {
            return Err("Setup minutes must be zero or more.".to_owned());
        }
        let run_minutes_per_batch: i64 = fields[2]
            .parse()
            .map_err(|_| "Run minutes per batch must be a whole number.".to_owned())?;
        if run_minutes_per_batch < 1 {
            return Err("Run minutes per batch must be at least 1.".to_owned());
        }
        let name = fields[3];
        if !(2..=160).contains(&name.chars().count()) {
            return Err("Give each extra operation a name of at least 2 characters.".to_owned());
        }
        out.push(SpecOp {
            resource_id,
            name: name.to_owned(),
            setup_minutes,
            run_minutes_per_batch,
        });
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub fn draft_spec_full(
    name: &str,
    mode: &str,
    output: &str,
    batch: &str,
    yield_text: &str,
    line_product: &str,
    line_qty: &str,
    line_group: &str,
    extra_lines_text: &str,
    op_resource: &str,
    op_name: &str,
    op_setup: &str,
    op_run: &str,
    extra_ops_text: &str,
) -> Result<CreateSpec, String> {
    let mut draft = draft_spec(
        name,
        mode,
        output,
        batch,
        yield_text,
        line_product,
        line_qty,
        line_group,
        op_resource,
        op_name,
        op_setup,
        op_run,
    )?;
    let extra_lines = parse_spec_extra_lines(extra_lines_text, &draft.output_product_id)?;
    let mut products: Vec<String> = draft
        .lines
        .iter()
        .map(|line| line.product_id.clone())
        .collect();
    for line in extra_lines {
        if products.contains(&line.product_id) {
            return Err("Each material product can appear only once in a specification.".to_owned());
        }
        products.push(line.product_id.clone());
        draft.lines.push(line);
        if draft.lines.len() > 100 {
            return Err("A specification can have at most 100 material lines.".to_owned());
        }
    }
    let extra_ops = parse_spec_extra_ops(extra_ops_text)?;
    for operation in extra_ops {
        draft.operations.push(operation);
        if draft.operations.len() > 50 {
            return Err("A specification can have at most 50 routing operations.".to_owned());
        }
    }
    Ok(draft)
}

pub fn date_ok(text: &str) -> bool {
    let trimmed = text.trim();
    let mut parts = trimmed.split('-');
    let (Some(year), Some(month), Some(day), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return false;
    }
    let digits = |value: &str| value.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(year) || !digits(month) || !digits(day) {
        return false;
    }
    let Ok(year_num) = year.parse::<i64>() else {
        return false;
    };
    let Ok(month_num) = month.parse::<i64>() else {
        return false;
    };
    let Ok(day_num) = day.parse::<i64>() else {
        return false;
    };
    if !(1..=12).contains(&month_num) {
        return false;
    }
    let leap = year_num % 4 == 0 && (year_num % 100 != 0 || year_num % 400 == 0);
    let days = match month_num {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if leap {
                29
            } else {
                28
            }
        }
    };
    (1..=days).contains(&day_num)
}

#[allow(clippy::too_many_arguments)]
pub fn draft_calculate(
    warehouse: &str,
    spec_id: &str,
    spec_version: i64,
    demand: &str,
    due_date: &str,
    start_date: &str,
    capacity: &str,
    comparison: &str,
) -> Result<CalculateScenario, String> {
    let warehouse_id = clean_id(warehouse).ok_or_else(|| "Give the warehouse id.".to_owned())?;
    let specification_id =
        clean_id(spec_id).ok_or_else(|| "Choose an approved specification.".to_owned())?;
    if spec_version < 1 {
        return Err("Reload specifications and choose an approved specification again.".to_owned());
    }
    if !qty_text_ok(demand) {
        return Err("Demand quantity must be a positive amount such as 12.5.".to_owned());
    }
    let due = due_date.trim();
    if !date_ok(due) {
        return Err("Due date must be a date such as 2026-12-31.".to_owned());
    }
    let start_raw = start_date.trim();
    let start = if start_raw.is_empty() {
        None
    } else if !date_ok(start_raw) {
        return Err("Start date must be a date such as 2026-12-01.".to_owned());
    } else if start_raw > due {
        return Err("Start date must be on or before the due date.".to_owned());
    } else {
        Some(start_raw.to_owned())
    };
    let capacity_raw = capacity.trim();
    let capacity_minutes: i64 = if capacity_raw.is_empty() {
        0
    } else {
        capacity_raw
            .parse()
            .map_err(|_| "Capacity minutes must be a whole number, zero or more.".to_owned())?
    };
    if capacity_minutes < 0 {
        return Err("Capacity minutes must be zero or more.".to_owned());
    }
    let comparison_scenario_id = if comparison.trim().is_empty() {
        None
    } else {
        Some(clean_id(comparison).ok_or_else(|| {
            "Choose a loaded scenario for the same specification to compare, or clear the comparison."
                .to_owned()
        })?)
    };
    Ok(CalculateScenario {
        warehouse_id,
        specification_id,
        specification_version: spec_version,
        demand_quantity: demand.trim().to_owned(),
        due_date: due.to_owned(),
        start_date: start,
        capacity_minutes,
        comparison_scenario_id,
    })
}

pub fn approved_specs<'a>(page: &'a SpecPage) -> Vec<&'a Spec> {
    page.items
        .iter()
        .filter(|spec| spec.state == "approved")
        .collect()
}

pub fn comparison_choices<'a>(page: &'a ScenarioPage, specification_id: &str) -> Vec<&'a Scenario> {
    if specification_id.trim().is_empty() {
        return Vec::new();
    }
    page.items
        .iter()
        .filter(|scenario| scenario.specification_id == specification_id)
        .collect()
}

pub fn comparison_pick_ok(page: &ScenarioPage, specification_id: &str, comparison_id: &str) -> bool {
    let wanted = comparison_id.trim();
    wanted.is_empty()
        || comparison_choices(page, specification_id)
            .iter()
            .any(|scenario| scenario.id == wanted)
}

fn signed_qty(milli: i64) -> String {
    if milli > 0 {
        format!("+{}", qty(milli))
    } else {
        qty(milli)
    }
}

fn signed_minutes(minutes: i64) -> String {
    if minutes > 0 {
        format!("+{minutes}")
    } else {
        format!("{minutes}")
    }
}

pub fn comparison_text(comparison: &ScenarioComparison) -> String {
    format!(
        "Compared with {} · v{}: shortage change {} · required-minutes change {} · feasible {} to {}.",
        comparison.scenario_id,
        comparison.source_version,
        signed_qty(comparison.shortage_delta_milli),
        signed_minutes(comparison.required_minutes_delta),
        comparison.feasible_date,
        comparison.current_feasible_date,
    )
}

pub fn can_cancel(state: &str) -> bool {
    state == "calculated"
}

pub fn rec_action_label(action: &str) -> &'static str {
    match action {
        "approve" => "Approve recommendation",
        "reject" => "Reject recommendation",
        _ => "Review recommendation",
    }
}

pub fn rec_review_actions(state: &str) -> Vec<&'static str> {
    match state {
        "proposed" => vec!["approve", "reject"],
        _ => Vec::new(),
    }
}

pub fn recommendations_for(page: &RecommendationPage, scenario_id: &str) -> Vec<Recommendation> {
    page.items
        .iter()
        .filter(|rec| rec.scenario_id == scenario_id)
        .cloned()
        .collect()
}

pub fn proposed_count(page: &RecommendationPage) -> usize {
    page.items
        .iter()
        .filter(|rec| rec.state == "proposed")
        .count()
}

pub fn order_current(page: &OrderEventPage) -> Option<OrderEvent> {
    page.items.iter().max_by_key(|event| event.version).cloned()
}

pub fn order_page_matches(selected: Option<&str>, page: &OrderEventPage) -> bool {
    match selected {
        Some(id) => page.items.iter().all(|event| event.order_id == id),
        None => page.items.is_empty(),
    }
}

pub fn order_submit_ok(
    selected: Option<&str>,
    page: Option<&OrderEventPage>,
    submit_id: &str,
    version: i64,
) -> bool {
    if version < 1 || submit_id.is_empty() {
        return false;
    }
    let Some(page) = page else {
        return false;
    };
    if !order_page_matches(selected, page) {
        return false;
    }
    match (selected, order_current(page)) {
        (Some(id), Some(current)) => {
            id == submit_id && current.order_id == submit_id && current.version == version
        }
        _ => false,
    }
}

pub fn tracking_matches(selected: Option<&str>, loaded_id: Option<&str>) -> bool {
    matches!((selected, loaded_id), (Some(selected), Some(loaded_id)) if selected == loaded_id)
}

pub fn track_moved(want: &Option<String>, seen: &Option<String>) -> bool {
    matches!(want, Some(want) if seen.as_deref() != Some(want.as_str()))
}

pub fn recommendation_matches(loaded: Option<&str>, id: &str) -> bool {
    matches!(loaded, Some(loaded) if loaded == id)
}

pub fn order_record_matches(loaded: Option<&str>, id: &str) -> bool {
    matches!(loaded, Some(loaded) if !id.is_empty() && loaded == id)
}

pub fn order_record_denied(error: &ManufacturingError) -> bool {
    *error == ManufacturingError::Forbidden
}

pub fn order_record_data_visible(
    matched: bool,
    access: Option<&Result<Access, ManufacturingError>>,
    access_pending: bool,
) -> bool {
    matched && !access_pending && matches!(access, Some(Ok(found)) if found.read)
}

pub fn order_record_section(section: Option<&str>) -> Option<&'static str> {
    match section {
        None | Some("") | Some("overview") => Some("overview"),
        Some(_) => None,
    }
}

pub fn scenario_record_matches(loaded: Option<&str>, id: &str) -> bool {
    matches!(loaded, Some(loaded) if !id.is_empty() && loaded == id)
}

pub fn scenario_record_denied(error: &ManufacturingError) -> bool {
    *error == ManufacturingError::Forbidden
}

pub fn scenario_detail_denied(error: &ManufacturingError) -> bool {
    matches!(
        error,
        ManufacturingError::Forbidden | ManufacturingError::Unauthorized
    )
}

pub fn scenario_list_ready(error: Option<&ManufacturingError>, waiting: bool) -> bool {
    !waiting && error.is_none()
}

pub fn spec_detail_denied(error: &ManufacturingError) -> bool {
    matches!(
        error,
        ManufacturingError::Forbidden | ManufacturingError::Unauthorized
    )
}

pub fn record_data_visible(
    matched: bool,
    access: Option<&Result<Access, ManufacturingError>>,
    access_pending: bool,
) -> bool {
    matched && !access_pending && matches!(access, Some(Ok(_)))
}

pub fn access_failure(
    got: Option<&Result<Access, ManufacturingError>>,
) -> Option<ManufacturingError> {
    match got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    }
}

pub fn scenario_record_section(section: Option<&str>) -> Option<&'static str> {
    match section {
        None | Some("") | Some("overview") => Some("overview"),
        Some(_) => None,
    }
}

pub fn spec_record_section(section: Option<&str>) -> Option<&'static str> {
    match section {
        None | Some("") | Some("overview") => Some("overview"),
        Some(_) => None,
    }
}

pub fn order_access_failure(
    got: Option<&Result<Access, ManufacturingError>>,
) -> Option<ManufacturingError> {
    match got {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    }
}

pub fn can_cancel_order(status: &str) -> bool {
    matches!(status, "planned" | "reserved" | "in_progress")
}

pub fn can_scrap_order(status: &str) -> bool {
    status == "qc_failed"
}

pub fn order_actions(status: &str) -> Vec<&'static str> {
    match status {
        "planned" => vec!["reserve", "cancel"],
        "reserved" => vec!["issue", "cancel"],
        "in_progress" => vec!["complete-operation", "report", "cancel"],
        "awaiting_qc" => vec!["pass-qc", "fail-qc"],
        "qc_failed" => vec!["rework", "scrap"],
        _ => Vec::new(),
    }
}

pub fn order_action_label(action: &str) -> &'static str {
    match action {
        "reserve" => "Reserve materials",
        "issue" => "Issue materials",
        "complete-operation" => "Complete operation",
        "report" => "Report output",
        "pass-qc" => "Pass QC",
        "fail-qc" => "Fail QC",
        "rework" => "Rework",
        "cancel" => "Cancel work order",
        "scrap" => "Scrap work order",
        _ => "Continue work order",
    }
}

pub fn order_expected_status(action: &str) -> Option<&'static str> {
    match action {
        "reserve" => Some("reserved"),
        "issue" | "rework" | "complete-operation" => Some("in_progress"),
        "report" => Some("awaiting_qc"),
        "pass-qc" => Some("completed"),
        "fail-qc" => Some("qc_failed"),
        "cancel" | "scrap" => Some("cancelled"),
        _ => None,
    }
}

pub fn order_access_ok(access: &Access, action: &str) -> bool {
    match action {
        "pass-qc" | "fail-qc" | "scrap" => access.can_review(),
        _ => access.can_write(),
    }
}

pub fn allowed_order_actions(access: &Access, status: &str) -> Vec<&'static str> {
    order_actions(status)
        .into_iter()
        .filter(|action| order_access_ok(access, action))
        .collect()
}

pub fn order_actions_for(page: &OrderEventPage) -> Vec<&'static str> {
    match order_current(page) {
        Some(event) => allowed_order_actions(&page.access, &event.status),
        None => Vec::new(),
    }
}

pub fn create_note(access: &Access, label: &str) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(format!(
            "Your role can view {label} but cannot create one. Creating needs the records.write permission."
        ))
    }
}

pub fn review_access_ok(access: &Access) -> bool {
    access.can_write() && access.can_review()
}

pub fn spec_review_note(access: &Access, state: &str) -> Option<String> {
    if review_actions(state).is_empty() || review_access_ok(access) {
        None
    } else {
        Some(
            "Your role can view this specification but cannot review it. Reviewing needs both the records.write and records.review permissions."
                .to_owned(),
        )
    }
}

pub fn rec_review_note(access: &Access, state: &str) -> Option<String> {
    if rec_review_actions(state).is_empty() || review_access_ok(access) {
        None
    } else {
        Some(
            "Your role can view this recommendation but cannot review it. Reviewing needs both the records.write and records.review permissions."
                .to_owned(),
        )
    }
}

pub fn scenario_cancel_note(access: &Access, state: &str) -> Option<String> {
    if !can_cancel(state) || access.can_write() {
        None
    } else {
        Some(
            "Your role can view this scenario but cannot cancel it. Cancelling needs the records.write permission."
                .to_owned(),
        )
    }
}

pub fn order_note(access: &Access, action: &str) -> Option<String> {
    if order_access_ok(access, action) {
        None
    } else {
        let permission = if matches!(action, "pass-qc" | "fail-qc" | "scrap") {
            "records.review"
        } else {
            "records.write"
        };
        Some(format!(
            "Your role cannot {} here. It needs the {} permission.",
            order_action_label(action).to_lowercase(),
            permission
        ))
    }
}

pub const POSTING_ROLES: [(&str, &str, &str, &str); 9] = [
    ("receivableAccountId", "Receivable account", "asset", "receivable"),
    ("payableAccountId", "Payable account", "liability", "payable"),
    ("revenueAccountId", "Revenue account", "revenue", "none"),
    ("inventoryAccountId", "Inventory account", "asset", "none"),
    ("clearingAccountId", "Clearing account", "liability", "none"),
    ("cogsAccountId", "COGS account", "expense", "none"),
    ("inputTaxAccountId", "Input tax account", "asset", "none"),
    ("outputTaxAccountId", "Output tax account", "liability", "none"),
    ("cashAccountId", "Cash account", "asset", "bank"),
];

pub fn posting_note(view: &PostingView) -> Option<String> {
    if !view.available {
        return Some(match view.unavailable_reason.as_deref() {
            Some("purchase-required") => {
                "The Manufacturing posting purchase is required.".to_owned()
            }
            Some("authority-required") => {
                "A current finance.read and finance.write Company assignment is required to read production posting setup.".to_owned()
            }
            _ => "Manufacturing posting setup is unavailable.".to_owned(),
        });
    }
    if view.configured == Some(true) {
        if view.unsupported_existing_mapping {
            return Some(
                "The saved Manufacturing mapping uses a chart that is not THB. It is read-only here and needs owner review."
                    .to_owned(),
            );
        }
        return Some(
            "This Company already has a saved Manufacturing posting mapping. It is read-only here."
                .to_owned(),
        );
    }
    match view.unavailable_reason.as_deref() {
        Some("history-requires-review") => Some(
            "Existing production history requires owner review before posting setup can be configured."
                .to_owned(),
        ),
        Some("sales-defaults-required") => Some(
            "Restore or independently approve current Sales defaults before adding production posting."
                .to_owned(),
        ),
        _ => None,
    }
}

pub fn posting_values_visible(view: &PostingView) -> bool {
    view.available && view.configured == Some(true)
}

pub fn posting_mapped_inventory(view: &PostingView) -> Option<String> {
    if !view.available || view.configured != Some(true) {
        return None;
    }
    view.configuration
        .as_ref()
        .map(|config| config.inventory_account_id.clone())
        .filter(|id| !id.trim().is_empty())
}

pub fn posting_options(
    view: &PostingView,
    chart_id: &str,
    currency: &str,
    field: &str,
) -> Vec<PostingAccount> {
    let Some((_, _, category, control)) = POSTING_ROLES.iter().find(|(name, ..)| *name == field)
    else {
        return Vec::new();
    };
    let Some(chart) = view.charts.iter().find(|chart| chart.id == chart_id) else {
        return Vec::new();
    };
    if chart.base_currency != "THB" {
        return Vec::new();
    }
    let wanted_currency = currency.trim();
    view.accounts
        .iter()
        .filter(|account| {
            account.chart_id == chart_id
                && account.category == *category
                && account.control_kind == *control
                && (account.currency == wanted_currency
                    || account.currency == chart.base_currency)
        })
        .cloned()
        .collect()
}

pub fn posting_config_value<'a>(config: &'a PostingConfig, field: &str) -> &'a str {
    match field {
        "receivableAccountId" => &config.receivable_account_id,
        "payableAccountId" => &config.payable_account_id,
        "revenueAccountId" => &config.revenue_account_id,
        "inventoryAccountId" => &config.inventory_account_id,
        "clearingAccountId" => &config.clearing_account_id,
        "cogsAccountId" => &config.cogs_account_id,
        "inputTaxAccountId" => &config.input_tax_account_id,
        "outputTaxAccountId" => &config.output_tax_account_id,
        _ => &config.cash_account_id,
    }
}

pub fn posting_account_name(view: &PostingView, id: &str) -> String {
    view.accounts
        .iter()
        .find(|account| account.id == id)
        .map(|account| account.name.clone())
        .unwrap_or_else(|| id.to_owned())
}

pub fn draft_posting(
    view: &PostingView,
    chart_id: &str,
    currency: &str,
    reason: &str,
    accounts: &[String],
) -> Result<PostingInput, String> {
    if !view.available || !view.can_configure {
        return Err(
            "Reload the posting setup. This Company cannot be configured from here now."
                .to_owned(),
        );
    }
    let context_key = view
        .context_key
        .clone()
        .filter(|value| valid_context_key(value))
        .ok_or_else(|| {
            "Review the current manufacturing posting references before starting a new setup."
                .to_owned()
        })?;
    if accounts.len() != POSTING_ROLES.len() {
        return Err("Choose an actual account for every posting role.".to_owned());
    }
    let chart = view
        .charts
        .iter()
        .find(|chart| chart.id == chart_id.trim())
        .ok_or_else(|| "Choose an actual chart.".to_owned())?;
    if chart.base_currency != "THB" {
        return Err("Choose an active THB chart.".to_owned());
    }
    let currency = currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err("Document currency must be three uppercase letters.".to_owned());
    }
    let reason = reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) || reason.len() > 1000 {
        return Err("Give a setup reason of at least 3 characters.".to_owned());
    }
    if view.requires_approved_defaults && view.expected_sales_defaults.is_none() {
        return Err(
            "Restore or independently approve current Sales defaults before continuing."
                .to_owned(),
        );
    }
    for (index, (field, label, ..)) in POSTING_ROLES.iter().enumerate() {
        let chosen = accounts[index].trim();
        let offered = posting_options(view, &chart.id, currency, field);
        if chosen.is_empty() || !offered.iter().any(|account| account.id == chosen) {
            return Err(format!("Choose an actual {label}."));
        }
    }
    let picked = |index: usize| accounts[index].trim().to_owned();
    Ok(PostingInput {
        company_id: view.company_id.clone(),
        context_key,
        chart_id: chart.id.clone(),
        currency: currency.to_owned(),
        reason: reason.to_owned(),
        receivable_account_id: picked(0),
        payable_account_id: picked(1),
        revenue_account_id: picked(2),
        inventory_account_id: picked(3),
        clearing_account_id: picked(4),
        cogs_account_id: picked(5),
        input_tax_account_id: picked(6),
        output_tax_account_id: picked(7),
        cash_account_id: picked(8),
        expected_sales_defaults: view.expected_sales_defaults.clone(),
    })
}

fn valid_context_key(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn posting_receipt_ok(input: &PostingInput, done: &PostingCommand) -> bool {
    done.id == input.company_id && done.status == "configured" && done.version == 1
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingSeed {
    pub company_id: String,
    pub context_key: Option<String>,
    pub expected_sales_defaults: Option<PostingDefaults>,
}

pub fn posting_seed(view: &PostingView) -> PostingSeed {
    PostingSeed {
        company_id: view.company_id.clone(),
        context_key: view.context_key.clone(),
        expected_sales_defaults: view.expected_sales_defaults.clone(),
    }
}

pub fn posting_seed_stale(seed: &PostingSeed, view: &PostingView) -> bool {
    seed.company_id != view.company_id
        || seed.context_key != view.context_key
        || seed.expected_sales_defaults != view.expected_sales_defaults
}

pub fn posting_seed_same_company(seed: &PostingSeed, view: &PostingView) -> bool {
    seed.company_id == view.company_id
}

pub fn posting_dirty(chart: &str, currency: &str, reason: &str, accounts: &[String]) -> bool {
    !chart.trim().is_empty()
        || !currency.trim().is_empty()
        || !reason.trim().is_empty()
        || accounts.iter().any(|account| !account.trim().is_empty())
}

pub fn posting_refs_note(view: &PostingView) -> Option<String> {
    if view.available
        && view.configured != Some(true)
        && (view.charts.is_empty() || view.accounts.len() < POSTING_ROLES.len())
    {
        return Some(
            "An actual chart and accounts for all nine roles are required. Use posting preparation to create actual charts, accounts and open periods, or confirm a reviewed rate with the proper authority."
                .to_owned(),
        );
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrepIntent {
    Chart(PrepChartInput),
    Account(PrepAccountInput),
    Period(PrepPeriodInput),
    Rate(PrepRateInput),
    Profile(PrepProfileInput),
    Decision(String, PrepDecisionInput),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrepDone {
    Chart(PrepChartReceipt),
    Account(PrepAccountReceipt),
    Period(PrepPeriodReceipt),
    Rate(PrepRateReceipt),
    Profile(PrepCommand),
    Decision(PrepCommand),
}

pub fn prep_status_for(action: &str) -> Option<&'static str> {
    match action {
        "approve" => Some("approved"),
        "reject" => Some("rejected"),
        "retire" => Some("retired"),
        _ => None,
    }
}

pub fn prep_receipt_ok(intent: &PrepIntent, key: &str, done: &PrepDone) -> bool {
    match (intent, done) {
        (PrepIntent::Chart(input), PrepDone::Chart(receipt)) => {
            receipt.company_id == input.company_id
                && receipt.version == 1
                && receipt.name == input.name.trim()
                && receipt.base_currency == input.base_currency.trim().to_uppercase()
                && receipt.accounting_basis == input.accounting_basis.trim()
        }
        (PrepIntent::Account(input), PrepDone::Account(receipt)) => {
            receipt.company_id == input.company_id
                && receipt.version == 1
                && receipt.chart_id == input.chart_id.trim()
                && receipt.code == input.code.trim()
                && receipt.name == input.name.trim()
                && receipt.category == input.category
                && receipt.currency == input.currency
                && receipt.is_control == input.is_control
                && receipt.control_kind == input.control_kind
        }
        (PrepIntent::Period(input), PrepDone::Period(receipt)) => {
            receipt.company_id == input.company_id
                && receipt.version == 0
                && receipt.state == "open"
                && receipt.name == input.name.trim()
                && receipt.start_date == input.start_date.trim()
                && receipt.end_date == input.end_date.trim()
        }
        (PrepIntent::Rate(input), PrepDone::Rate(receipt)) => {
            receipt.currency == input.currency
                && receipt.effective_date == input.effective_date.trim()
                && receipt.currency_per_usd == input.currency_per_usd.trim()
        }
        (PrepIntent::Profile(_), PrepDone::Profile(receipt)) => {
            receipt.id == format!("mfg-accounting-{key}")
                && receipt.status == "draft"
                && receipt.version == 1
        }
        (PrepIntent::Decision(id, input), PrepDone::Decision(receipt)) => {
            receipt.id == *id
                && prep_status_for(input.action.trim()) == Some(receipt.status.as_str())
                && input.expected_version.checked_add(1) == Some(receipt.version)
        }
        _ => false,
    }
}

pub fn existing_receipt_ok(input: &ExistingConfirmInput, done: &PrepCommand) -> bool {
    done.id == input.company_id && done.status == "confirmed-existing" && done.version == 1
}

pub fn prep_note(view: &PrepView) -> Option<String> {
    if !view.available {
        return Some(match view.unavailable_reason.as_deref() {
            Some("purchase-required") => {
                "Production, included Stock and production-costing purchases are required."
                    .to_owned()
            }
            Some("history-requires-review") => {
                "Existing production history requires owner review before new posting references can be created."
                    .to_owned()
            }
            _ => "A current Company Finance read plus preparation authority is required to prepare posting references.".to_owned(),
        });
    }
    if view.unsupported_existing_mapping {
        return Some(
            "The existing mapping is incompatible with the THB production adapter. The functional chart remains read-only here."
                .to_owned(),
        );
    }
    if view.unavailable_reason.as_deref() == Some("history-requires-review") {
        return Some(
            "Existing production history requires owner review before new posting references can be created."
                .to_owned(),
        );
    }
    None
}

pub fn profiles_note(view: &ProfileView) -> Option<String> {
    if !view.available {
        return Some(match view.unavailable_reason.as_deref() {
            Some("purchase-required") => {
                "Production, included Stock and production-costing purchases are required."
                    .to_owned()
            }
            _ => "A current Company Finance read plus preparation or approval authority is required."
                .to_owned(),
        });
    }
    if view.unsupported_existing_mapping
        || view.unavailable_reason.as_deref() == Some("unsupported-existing-mapping")
    {
        return Some(
            "The existing mapping is incompatible with the THB production adapter. Production profiles cannot be prepared here."
                .to_owned(),
        );
    }
    if view.unavailable_reason.as_deref() == Some("posting-mapping-required") {
        return Some(
            "Save the nine-role Company posting mapping before preparing a production profile."
                .to_owned(),
        );
    }
    None
}

pub fn existing_note(view: &ExistingView) -> Option<String> {
    if !view.available {
        return Some(match view.unavailable_reason.as_deref() {
            Some("purchase-required") => {
                "Production and included Stock purchases are required.".to_owned()
            }
            _ => "A current Company posting assignment is required to review the existing mapping."
                .to_owned(),
        });
    }
    match view.unavailable_reason.as_deref() {
        Some("schema-required") => Some(
            "Existing mapping confirmation is not yet available. Its schema is missing.".to_owned(),
        ),
        Some("mapping-required") => Some(
            "Save the Company posting mapping before confirming the existing accounts.".to_owned(),
        ),
        Some("invalid-existing-mapping") => Some(
            "The Finance owner must reconcile the existing mapping before confirmation.".to_owned(),
        ),
        Some("already-manufacturing-configured") => Some(
            "Manufacturing posting is already configured for this Company.".to_owned(),
        ),
        _ => {
            if view.confirmed == Some(true) {
                Some("The existing accounts are already confirmed for Manufacturing.".to_owned())
            } else {
                None
            }
        }
    }
}

fn prep_context(view_key: &Option<String>, company_id: &str) -> Result<(String, String), String> {
    if company_id.trim().is_empty() {
        return Err("Reload the posting preparation. This Company cannot be prepared from here now.".to_owned());
    }
    let key = view_key
        .clone()
        .filter(|value| valid_context_key(value))
        .ok_or_else(|| {
            "Review the current manufacturing posting references before submitting.".to_owned()
        })?;
    Ok((company_id.to_owned(), key))
}

pub fn draft_prep_chart(
    view: &PrepView,
    name: &str,
    accounting_basis: &str,
) -> Result<PrepChartInput, String> {
    if !view.available || !view.can_create_chart {
        return Err(
            "Reload the posting preparation. This Company cannot create a chart from here now."
                .to_owned(),
        );
    }
    let (company_id, context_key) = prep_context(&view.context_key, &view.company_id)?;
    let name = name.trim();
    if !(1..=160).contains(&name.chars().count()) || name.len() > 160 {
        return Err("Give the chart a name.".to_owned());
    }
    let basis = accounting_basis.trim();
    if !(1..=40).contains(&basis.chars().count()) || basis.len() > 40 {
        return Err("Give an accounting basis of at most 40 characters.".to_owned());
    }
    Ok(PrepChartInput {
        company_id,
        context_key,
        name: name.to_owned(),
        base_currency: "THB".to_owned(),
        accounting_basis: basis.to_owned(),
    })
}

pub const PREP_CATEGORIES: [&str; 7] = [
    "asset",
    "liability",
    "equity",
    "revenue",
    "expense",
    "other_income",
    "other_expense",
];

pub const PREP_CONTROLS: [&str; 4] = ["none", "receivable", "payable", "bank"];

pub fn draft_prep_account(
    view: &PrepView,
    chart_id: &str,
    code: &str,
    name: &str,
    category: &str,
    currency: &str,
    control_kind: &str,
) -> Result<PrepAccountInput, String> {
    if !view.available || !view.can_create_account {
        return Err(
            "Reload the posting preparation. This Company cannot create an account from here now."
                .to_owned(),
        );
    }
    let (company_id, context_key) = prep_context(&view.context_key, &view.company_id)?;
    let chart = view
        .charts
        .iter()
        .find(|chart| chart.id == chart_id.trim())
        .ok_or_else(|| "Choose an actual chart.".to_owned())?;
    if chart.base_currency != "THB" {
        return Err("Choose an active THB chart.".to_owned());
    }
    let code = code.trim();
    if !(1..=40).contains(&code.chars().count()) || code.len() > 40 {
        return Err("Give the account a code.".to_owned());
    }
    let name = name.trim();
    if !(1..=160).contains(&name.chars().count()) || name.len() > 160 {
        return Err("Give the account a name.".to_owned());
    }
    if !PREP_CATEGORIES.contains(&category) {
        return Err("Choose the actual account category.".to_owned());
    }
    let currency = currency.trim().to_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err("Account currency must be three uppercase letters.".to_owned());
    }
    if !PREP_CONTROLS.contains(&control_kind) {
        return Err("Choose the actual account control role.".to_owned());
    }
    Ok(PrepAccountInput {
        company_id,
        context_key,
        chart_id: chart.id.clone(),
        code: code.to_owned(),
        name: name.to_owned(),
        category: category.to_owned(),
        currency,
        is_control: control_kind != "none",
        control_kind: control_kind.to_owned(),
    })
}

pub fn draft_prep_period(
    view: &PrepView,
    name: &str,
    start_date: &str,
    end_date: &str,
) -> Result<PrepPeriodInput, String> {
    if !view.available || !view.can_create_period {
        return Err(
            "Reload the posting preparation. This Company cannot create a period from here now."
                .to_owned(),
        );
    }
    let (company_id, context_key) = prep_context(&view.context_key, &view.company_id)?;
    let name = name.trim();
    if !(1..=100).contains(&name.chars().count()) || name.len() > 100 {
        return Err("Give the period a name.".to_owned());
    }
    if !date_ok(start_date) || !date_ok(end_date) {
        return Err("Give valid period start and end dates.".to_owned());
    }
    if start_date.trim() > end_date.trim() {
        return Err("Period start must be on or before its end date.".to_owned());
    }
    Ok(PrepPeriodInput {
        company_id,
        context_key,
        name: name.to_owned(),
        start_date: start_date.trim().to_owned(),
        end_date: end_date.trim().to_owned(),
    })
}

fn rate_amount_ok(text: &str) -> bool {
    let trimmed = text.trim();
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (trimmed, None),
    };
    (1..=20).contains(&whole.len())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&fraction.len())
                    && fraction.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
}

pub fn draft_prep_rate(
    view: &PrepView,
    currency: &str,
    effective_date: &str,
    currency_per_usd: &str,
    note: &str,
) -> Result<PrepRateInput, String> {
    if !view.available || !view.can_confirm_rate {
        return Err(
            "Reload the posting preparation. This Company cannot confirm a rate from here now."
                .to_owned(),
        );
    }
    let (company_id, context_key) = prep_context(&view.context_key, &view.company_id)?;
    let currency = currency.trim().to_uppercase();
    if currency.len() != 3
        || !currency.bytes().all(|byte| byte.is_ascii_uppercase())
        || currency == "USD"
    {
        return Err("Choose a currency other than USD.".to_owned());
    }
    if !date_ok(effective_date) {
        return Err("Give a valid rate effective date.".to_owned());
    }
    if !rate_amount_ok(currency_per_usd) {
        return Err("Give the reviewed amount per USD.".to_owned());
    }
    let note = note.trim();
    if note.chars().count() > 500 || note.len() > 500 {
        return Err("Rate note must be at most 500 characters.".to_owned());
    }
    Ok(PrepRateInput {
        company_id,
        context_key,
        currency,
        effective_date: effective_date.trim().to_owned(),
        currency_per_usd: currency_per_usd.trim().to_owned(),
        note: note.to_owned(),
    })
}

pub fn profile_options(
    view: &ProfileView,
    chart_id: &str,
    field: &str,
    mapped_inventory: Option<&str>,
) -> Vec<ProfileAccount> {
    let chart = view
        .charts
        .iter()
        .find(|chart| chart.id == chart_id.trim());
    if chart.is_none_or(|chart| chart.base_currency != "THB") {
        return Vec::new();
    }
    view.accounts
        .iter()
        .filter(|account| {
            account.chart_id == chart_id.trim()
                && account.status == "active"
                && account.control_kind == "none"
                && match field {
                    "inventoryAccountId" => {
                        mapped_inventory.is_none_or(|mapped| account.id == mapped)
                    }
                    "wipAccountId" => {
                        account.category == "asset"
                            && mapped_inventory.is_none_or(|mapped| account.id != mapped)
                    }
                    "scrapAccountId" => matches!(account.category.as_str(), "expense" | "other_expense"),
                    "laborAccountId" | "overheadAccountId" => {
                        matches!(account.category.as_str(), "liability" | "expense")
                    }
                    _ => true,
                }
        })
        .cloned()
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn draft_prep_profile(
    view: &ProfileView,
    mapped_inventory: Option<&str>,
    chart_id: &str,
    inventory: &str,
    wip: &str,
    labor: &str,
    overhead: &str,
    scrap: &str,
) -> Result<PrepProfileInput, String> {
    if !view.available || !view.can_prepare {
        return Err(
            "Reload the production account profiles. This Company cannot prepare one from here now."
                .to_owned(),
        );
    }
    let (company_id, context_key) = prep_context(&view.context_key, &view.company_id)?;
    let chart = view
        .charts
        .iter()
        .find(|chart| chart.id == chart_id.trim() && chart.id == view.chart_id.as_deref().unwrap_or(""))
        .ok_or_else(|| "Choose the mapped THB chart.".to_owned())?;
    if let Some(mapped) = mapped_inventory {
        if inventory.trim() != mapped {
            return Err("Inventory must match the saved Company mapping.".to_owned());
        }
    }
    let picks = [
        ("inventoryAccountId", "Inventory account", inventory),
        ("wipAccountId", "WIP account", wip),
        ("laborAccountId", "Labor account", labor),
        ("overheadAccountId", "Overhead account", overhead),
        ("scrapAccountId", "Scrap account", scrap),
    ];
    for (field, label, chosen) in picks {
        let offered = profile_options(view, &chart.id, field, mapped_inventory);
        if chosen.trim().is_empty() || !offered.iter().any(|account| account.id == chosen.trim()) {
            return Err(format!("Choose an actual {label}."));
        }
    }
    if wip.trim() == inventory.trim()
        || wip.trim() == labor.trim()
        || wip.trim() == overhead.trim()
        || wip.trim() == scrap.trim()
    {
        return Err("WIP must be separate from the other profile accounts.".to_owned());
    }
    Ok(PrepProfileInput {
        company_id,
        context_key,
        chart_id: chart.id.clone(),
        inventory_account_id: inventory.trim().to_owned(),
        wip_account_id: wip.trim().to_owned(),
        labor_account_id: labor.trim().to_owned(),
        overhead_account_id: overhead.trim().to_owned(),
        scrap_account_id: scrap.trim().to_owned(),
    })
}

pub fn profile_decision_actions(profile: &Profile) -> Vec<&'static str> {
    let mut actions = Vec::new();
    if profile.can_approve {
        actions.push("approve");
    }
    if profile.can_reject {
        actions.push("reject");
    }
    if profile.can_retire {
        actions.push("retire");
    }
    actions
}

pub fn draft_prep_decision(
    view: &ProfileView,
    profile_id: &str,
    action: &str,
    reason: &str,
) -> Result<(String, PrepDecisionInput), String> {
    if !view.available {
        return Err(
            "Reload the production account profiles. This Company cannot review one from here now."
                .to_owned(),
        );
    }
    let (company_id, context_key) = prep_context(&view.context_key, &view.company_id)?;
    let profile = view
        .profiles
        .iter()
        .find(|profile| profile.id == profile_id.trim())
        .ok_or_else(|| "Choose a production profile to review.".to_owned())?;
    if !profile_decision_actions(profile).contains(&action.trim()) {
        return Err("Reload the profile. This decision is not available for it.".to_owned());
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) || reason.len() > 3000 {
        return Err("Give a review reason of at least 3 characters.".to_owned());
    }
    Ok((
        profile.id.clone(),
        PrepDecisionInput {
            company_id,
            context_key,
            expected_version: profile.version,
            action: action.trim().to_owned(),
            reason: reason.to_owned(),
        },
    ))
}

pub fn draft_existing_confirm(
    view: &ExistingView,
    reason: &str,
) -> Result<ExistingConfirmInput, String> {
    if !view.available || !view.schema_available || !view.can_confirm || view.confirmed != Some(false) {
        return Err(
            "Reload the existing posting setup. This mapping cannot be confirmed from here now."
                .to_owned(),
        );
    }
    let (company_id, context_key) = prep_context(&view.context_key, &view.company_id)?;
    let reason = reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) || reason.len() > 1000 {
        return Err("Give a confirmation reason of at least 3 characters.".to_owned());
    }
    Ok(ExistingConfirmInput {
        company_id,
        context_key,
        reason: reason.to_owned(),
    })
}

pub fn existing_account_name(view: &ExistingView, id: &str) -> String {
    view.preview_accounts
        .iter()
        .find(|account| account.id == id)
        .map(|account| format!("{} · {} · {}", account.code, account.name, account.currency))
        .unwrap_or_else(|| id.to_owned())
}

pub fn qty_wire_ok(text: &str, places: usize) -> bool {
    let trimmed = text.trim();
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    (1..=12).contains(&whole.len())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && (!trimmed.contains('.') || !fraction.is_empty())
        && fraction.len() <= places
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

fn qty_milli(text: &str) -> Option<i64> {
    if !qty_wire_ok(text, 3) {
        return None;
    }
    let trimmed = text.trim();
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    let whole_num: i64 = whole.parse().ok()?;
    let mut frac = fraction.to_owned();
    while frac.len() < 3 {
        frac.push('0');
    }
    let frac_num: i64 = frac.parse().ok()?;
    whole_num.checked_mul(1000)?.checked_add(frac_num)
}

pub fn initial_note(view: &InitialView) -> Option<String> {
    if !view.available {
        return Some(match view.unavailable_reason.as_deref() {
            Some("purchase-required") => {
                "Manufacturing materials and costs, included Stock and production costing purchases are required."
                    .to_owned()
            }
            Some("stock-authority-required") => {
                "Use a current Stock assignment for the actual Company and branch scope without a department."
                    .to_owned()
            }
            Some("schema-required") => {
                "Initial physical-count preparation is not ready. An authorized administrator must finish the reviewed setup first. Existing records are retained."
                    .to_owned()
            }
            Some("manufacturing-posting-required") => {
                "Configure the real Manufacturing posting mapping first.".to_owned()
            }
            _ => {
                "Use a current Stock assignment for the actual Company and branch scope.".to_owned()
            }
        });
    }
    match view.unavailable_reason.as_deref() {
        Some("schema-required") => Some(
            "Initial physical-count preparation is not ready. An authorized administrator must finish the reviewed setup first. Existing records are retained."
                .to_owned(),
        ),
        Some("manufacturing-posting-required") => {
            Some("Configure the real Manufacturing posting mapping first.".to_owned())
        }
        Some("selection-unavailable") => Some(
            "Choose an active stock item and warehouse in the selected Stock scope.".to_owned(),
        ),
        Some("prior-stock-history") => Some(
            "This warehouse and item already has stock history. An initial count cannot replace existing history."
                .to_owned(),
        ),
        Some("variance-account-required") => Some(
            "The initial count requires its real active functional-currency expense account 5400."
                .to_owned(),
        ),
        Some("period-required") => Some(
            "The initial count requires exactly one open period covering its count date.".to_owned(),
        ),
        _ => None,
    }
}

pub fn initial_prepare_note(view: &InitialView) -> Option<String> {
    if view.available && view.record.is_none() && !view.can_prepare {
        Some(
            "Your role can review physical-count sources but cannot prepare one. Preparing needs the inventory.prepare permission."
                .to_owned(),
        )
    } else {
        None
    }
}

pub fn initial_can_prepare_section(view: &InitialView) -> bool {
    view.available && view.record.is_none()
}

pub fn initial_selection_reviewed(
    view: &InitialView,
    warehouse: &str,
    product: &str,
    count_date: &str,
) -> bool {
    view.selection.count_date.is_some()
        && view.selection.warehouse_id.as_deref() == Some(warehouse)
        && view.selection.product_id.as_deref() == Some(product)
        && view.selection.count_date.as_deref() == Some(count_date)
}

pub fn initial_readiness_word(ready: bool, reviewed: bool) -> &'static str {
    if !reviewed {
        "Review selected sources first"
    } else if ready {
        "Ready"
    } else {
        "Not ready"
    }
}

pub fn initial_actions(record: &InitialRecord) -> Vec<&'static str> {
    let mut out = Vec::new();
    if record.can_submit {
        out.push("submit");
    }
    if record.can_approve {
        out.push("approve");
    }
    if record.can_post {
        out.push("post");
    }
    if record.can_reject {
        out.push("reject");
    }
    if record.can_cancel {
        out.push("cancel");
    }
    out
}

pub fn initial_action_label(action: &str) -> &'static str {
    match action {
        "submit" => "Submit for review",
        "approve" => "Approve count",
        "post" => "Post count",
        "reject" => "Reject for correction",
        "cancel" => "Cancel count",
        _ => "Decide count",
    }
}

pub fn initial_expected_status(action: &str) -> Option<&'static str> {
    Some(match action {
        "submit" => "submitted",
        "approve" => "approved",
        "post" => "posted",
        "reject" => "rejected",
        "cancel" => "cancelled",
        _ => return None,
    })
}

pub fn initial_stock_link(
    raw: &str,
    decode: fn(&str) -> Option<String>,
) -> Option<InitialSelection> {
    let mut result = InitialSelection::default();
    let bare = raw.split('#').next().unwrap_or_default();
    let Some((_, query)) = bare.split_once('?') else {
        return Some(result);
    };
    for pair in query.split('&').filter(|part| !part.is_empty()) {
        let (key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode(key)?;
        let slot = match key.as_str() {
            "warehouseId" => &mut result.warehouse_id,
            "productId" => &mut result.product_id,
            "countDate" => &mut result.count_date,
            _ => continue,
        };
        if slot.is_some() {
            return None;
        }
        let value = decode(&raw_value.replace('+', " "))?;
        if value.is_empty() || value.trim() != value {
            return None;
        }
        if key == "countDate" {
            if !date_ok(&value) {
                return None;
            }
        } else if clean_id(&value).is_none()
            || matches!(value.as_str(), "." | "..")
            || value.contains(['/', '\\'])
        {
            return None;
        }
        *slot = Some(value);
    }
    Some(result)
}

pub fn selection_draft(
    warehouse: &str,
    product: &str,
    count_date: &str,
) -> Result<InitialSelection, String> {
    let clean = |value: &str, label: &str| -> Result<Option<String>, String> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            Ok(None)
        } else if clean_id(trimmed).is_some() {
            Ok(Some(trimmed.to_owned()))
        } else {
            Err(format!("Give the actual {label}."))
        }
    };
    let warehouse_id = clean(warehouse, "warehouse")?;
    let product_id = clean(product, "stock item")?;
    let date = count_date.trim();
    let count_date = if date.is_empty() {
        None
    } else if date_ok(date) {
        Some(date.to_owned())
    } else {
        return Err("Count date must be a date such as 2026-12-31.".to_owned());
    };
    Ok(InitialSelection {
        warehouse_id,
        product_id,
        count_date,
    })
}

pub fn draft_initial_allocations(text: &str) -> Result<Vec<InitialAllocation>, String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() != 6 {
            return Err(
                "Each lot line needs lot code, serial number, manufactured date, expiry date, quantity and unit cost."
                    .to_owned(),
            );
        }
        let identity = |value: &str, limit: usize| -> Result<Option<String>, String> {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if trimmed.chars().count() <= limit {
                Ok(Some(trimmed.to_owned()))
            } else {
                Err("Lot code and serial number must be at most 120 characters.".to_owned())
            }
        };
        let date = |value: &str| -> Result<String, String> {
            let trimmed = value.trim();
            if trimmed.is_empty() || date_ok(trimmed) {
                Ok(trimmed.to_owned())
            } else {
                Err("Lot dates must be dates such as 2027-06-30, or empty.".to_owned())
            }
        };
        if !qty_wire_ok(fields[4], 3) {
            return Err("Lot quantity must be a positive amount such as 12.5.".to_owned());
        }
        let cost = fields[5].trim();
        let unit_cost = if cost.is_empty() {
            None
        } else if qty_wire_ok(cost, 2) {
            Some(cost.to_owned())
        } else {
            return Err("Lot unit cost must be zero or more with at most two decimals.".to_owned());
        };
        out.push(InitialAllocation {
            lot_id: None,
            lot_code: identity(fields[0], 100)?,
            serial_number: identity(fields[1], 160)?,
            manufactured_date: date(fields[2])?,
            expiry_date: date(fields[3])?,
            counted_quantity: fields[4].to_owned(),
            unit_cost,
        });
        if out.len() > 500 {
            return Err("Select at most five hundred lots.".to_owned());
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub fn draft_prepare(
    view: &InitialView,
    warehouse: &str,
    product: &str,
    count_date: &str,
    reason: &str,
    counted_quantity: &str,
    unit_cost: &str,
    allocations_text: &str,
) -> Result<PrepareInitial, String> {
    if !view.available {
        return Err(
            "Reload the physical-count sources. This Company cannot prepare from here now."
                .to_owned(),
        );
    }
    let context_key = view
        .context_key
        .clone()
        .filter(|value| valid_context_key(value))
        .ok_or_else(|| "Review the actual physical-count sources first.".to_owned())?;
    let warehouse_id = warehouse.trim().to_owned();
    let product_id = product.trim().to_owned();
    let date = count_date.trim().to_owned();
    let reviewed = view.selection.warehouse_id.as_deref() == Some(warehouse_id.as_str())
        && view.selection.product_id.as_deref() == Some(product_id.as_str())
        && view.selection.count_date.as_deref() == Some(date.as_str());
    if !view.can_prepare || !reviewed {
        return Err("Review one actual warehouse, stock item and count date first.".to_owned());
    }
    let reason = reason.trim();
    if !(5..=2000).contains(&reason.chars().count()) || reason.len() > 2000 {
        return Err("Give count evidence of at least 5 characters.".to_owned());
    }
    let tracked_mode = view
        .products
        .iter()
        .find(|item| item.id == product_id)
        .map(|item| item.tracking_mode.clone())
        .unwrap_or_default();
    let (quantity, line_cost, allocations) = if tracked_mode == "none" {
        if !qty_wire_ok(counted_quantity, 3) {
            return Err("Counted quantity must be a positive amount such as 12.5.".to_owned());
        }
        let cost = unit_cost.trim();
        let line_cost = if cost.is_empty() {
            None
        } else if qty_wire_ok(cost, 2) {
            Some(cost.to_owned())
        } else {
            return Err("Unit cost must be zero or more with at most two decimals.".to_owned());
        };
        (counted_quantity.trim().to_owned(), line_cost, Vec::new())
    } else {
        let allocations = draft_initial_allocations(allocations_text)?;
        if allocations.is_empty() {
            return Err("Give at least one counted lot line.".to_owned());
        }
        for allocation in &allocations {
            if tracked_mode == "lot" && allocation.lot_code.is_none() {
                return Err("Give a lot code for each counted lot.".to_owned());
            }
            if tracked_mode == "serial" && allocation.serial_number.is_none() {
                return Err("Give a serial number for each counted item.".to_owned());
            }
            if tracked_mode == "serial"
                && qty_milli(&allocation.counted_quantity) != Some(1000)
            {
                return Err("Each serial number must be counted as one unit.".to_owned());
            }
        }
        let mut total: i64 = 0;
        for allocation in &allocations {
            let milli = qty_milli(&allocation.counted_quantity)
                .ok_or_else(|| "Lot quantity must be a positive amount such as 12.5.".to_owned())?;
            total = total
                .checked_add(milli)
                .ok_or_else(|| "Counted quantity is too large.".to_owned())?;
        }
        if total < 1 {
            return Err("Counted quantity must be a positive amount such as 12.5.".to_owned());
        }
        (qty(total), None, allocations)
    };
    Ok(PrepareInitial {
        warehouse_id,
        count_date: date,
        reason: reason.to_owned(),
        lines: vec![InitialLine {
            product_id,
            counted_quantity: quantity,
            unit_cost: line_cost,
            allocations,
        }],
        context_key,
    })
}

pub fn draft_master_warehouse(
    code: &str,
    name: &str,
    branch_id: &str,
) -> Result<MasterWarehouse, String> {
    let code = code.trim();
    if !(2..=40).contains(&code.chars().count()) {
        return Err("Warehouse code needs at least 2 characters.".to_owned());
    }
    let name = name.trim();
    if !(2..=160).contains(&name.chars().count()) {
        return Err("Warehouse name needs at least 2 characters.".to_owned());
    }
    let branch_id = clean_id(branch_id).ok_or_else(|| "Choose an actual branch.".to_owned())?;
    Ok(MasterWarehouse {
        code: code.to_owned(),
        name: name.to_owned(),
        branch_id,
    })
}

pub fn draft_master_product(
    sku: &str,
    name: &str,
    unit: &str,
    price: &str,
    tracking_mode: &str,
    tax_bps: &str,
) -> Result<MasterProduct, String> {
    let sku = sku.trim();
    if !(2..=40).contains(&sku.chars().count()) {
        return Err("SKU needs at least 2 characters.".to_owned());
    }
    let name = name.trim();
    if !(2..=160).contains(&name.chars().count()) {
        return Err("Stock item name needs at least 2 characters.".to_owned());
    }
    let unit = unit.trim();
    if !(1..=30).contains(&unit.chars().count()) {
        return Err("Give the stock item unit.".to_owned());
    }
    if !qty_wire_ok(price, 2) {
        return Err("Catalogue price must be a positive amount with at most two decimals.".to_owned());
    }
    if !matches!(tracking_mode, "none" | "lot" | "serial") {
        return Err("Choose the tracking mode.".to_owned());
    }
    let tax_bps: i64 = tax_bps
        .trim()
        .parse()
        .map_err(|_| "Sales tax must be a whole number of basis points.".to_owned())?;
    if !(0..=10_000).contains(&tax_bps) {
        return Err("Sales tax must be between 0 and 10000 basis points.".to_owned());
    }
    Ok(MasterProduct {
        sku: sku.to_owned(),
        name: name.to_owned(),
        unit: unit.to_owned(),
        price: price.trim().to_owned(),
        tracking_mode: tracking_mode.to_owned(),
        tax_bps,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecideDraft {
    pub action: String,
    pub expected_version: i64,
    pub reason: Option<String>,
    pub attachments: Vec<String>,
}

pub fn draft_decide(
    record: &InitialRecord,
    action: &str,
    reason: &str,
    attachments_text: &str,
) -> Result<DecideDraft, String> {
    if !initial_actions(record).contains(&action) {
        return Err("Reload the initial count. This decision is not currently available.".to_owned());
    }
    if action == "submit" {
        let attachments: Vec<String> = attachments_text
            .split(',')
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect();
        if attachments.len() > 10 {
            return Err("Give at most ten attachment sets.".to_owned());
        }
        Ok(DecideDraft {
            action: action.to_owned(),
            expected_version: record.version,
            reason: None,
            attachments,
        })
    } else {
        let reason = reason.trim();
        if !(3..=2000).contains(&reason.chars().count()) || reason.len() > 2000 {
            return Err("Give a decision reason of at least 3 characters.".to_owned());
        }
        Ok(DecideDraft {
            action: action.to_owned(),
            expected_version: record.version,
            reason: Some(reason.to_owned()),
            attachments: Vec::new(),
        })
    }
}

pub fn draft_flow_assign(
    flow: &InitialFlow,
    step_key: &str,
    user_id: &str,
    reason: &str,
) -> Result<FlowAssign, String> {
    if !flow.can_manage {
        return Err("Reload the initial count. Flow assignment is not currently available.".to_owned());
    }
    let step_key = step_key.trim();
    if !(1..=100).contains(&step_key.chars().count()) {
        return Err("Choose a flow step.".to_owned());
    }
    let user_id = clean_id(user_id).ok_or_else(|| "Give the responsible user id.".to_owned())?;
    let reason = reason.trim();
    if !(3..=2000).contains(&reason.chars().count()) || reason.len() > 2000 {
        return Err("Give an assignment reason of at least 3 characters.".to_owned());
    }
    Ok(FlowAssign {
        step_key: step_key.to_owned(),
        user_id,
        expected_version: flow.version,
        record_version: flow.record_version,
        reason: reason.to_owned(),
    })
}

pub fn initial_prepare_receipt_ok(_input: &PrepareInitial, key: &str, done: &InitialReceipt) -> bool {
    done.id == format!("count-{key}")
        && done.status.as_deref() == Some("draft")
        && done.version == 1
}

pub fn initial_decide_receipt_ok(
    draft: &DecideDraft,
    id: &str,
    done: &InitialReceipt,
) -> bool {
    done.id == id
        && done.status.as_deref() == initial_expected_status(&draft.action)
        && draft.expected_version.checked_add(1) == Some(done.version)
}

pub fn initial_master_receipt_ok(kind: &str, key: &str, done: &InitialReceipt) -> bool {
    done.id == format!("{kind}-{key}") && done.version == 1
}

pub fn initial_flow_receipt_ok(expected_version: i64, id: &str, done: &InitialReceipt) -> bool {
    if expected_version < 0 {
        return false;
    }
    let base = if expected_version == 0 {
        1
    } else {
        expected_version
    };
    done.id == id && base.checked_add(1) == Some(done.version)
}

pub use erpx_client::now_ms;

pub fn reserve_expiry(now: i64, minutes: i64) -> Option<i64> {
    if !(1..=14_400).contains(&minutes) {
        return None;
    }
    now.checked_add(minutes.checked_mul(60_000)?)
}

fn decimal_nonneg_ok(text: &str, places: usize) -> bool {
    let trimmed = text.trim();
    let dotted = trimmed.contains('.');
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    (1..=12).contains(&whole.len())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && (!dotted || !fraction.is_empty())
        && fraction.len() <= places
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

pub fn draft_report(
    output: &str,
    scrap: &str,
    labor: &str,
    overhead: &str,
) -> Result<ReportOrder, String> {
    if !qty_text_ok(output) {
        return Err("Output quantity must be a positive amount such as 12.5.".to_owned());
    }
    if !decimal_nonneg_ok(scrap, 3) {
        return Err("Scrap quantity must be zero or more, such as 0 or 1.25.".to_owned());
    }
    if !decimal_nonneg_ok(labor, 2) {
        return Err("Labor cost must be zero or more with at most two decimals.".to_owned());
    }
    if !decimal_nonneg_ok(overhead, 2) {
        return Err("Overhead cost must be zero or more with at most two decimals.".to_owned());
    }
    Ok(ReportOrder {
        output_quantity: output.trim().to_owned(),
        scrap_quantity: scrap.trim().to_owned(),
        labor_cost: labor.trim().to_owned(),
        overhead_cost: overhead.trim().to_owned(),
    })
}

pub fn draft_complete(
    operation_id: &str,
    labor_minutes: &str,
    machine_minutes: &str,
) -> Result<CompleteOperation, String> {
    let operation_id = clean_id(operation_id)
        .ok_or_else(|| "Choose a routing operation from this order's specification.".to_owned())?;
    let labor: i64 = labor_minutes
        .trim()
        .parse()
        .map_err(|_| "Labor minutes must be a whole number, zero or more.".to_owned())?;
    if !(0..=1_000_000).contains(&labor) {
        return Err("Labor minutes must be between 0 and 1000000.".to_owned());
    }
    let machine: i64 = machine_minutes
        .trim()
        .parse()
        .map_err(|_| "Machine minutes must be a whole number, zero or more.".to_owned())?;
    if !(0..=1_000_000).contains(&machine) {
        return Err("Machine minutes must be between 0 and 1000000.".to_owned());
    }
    Ok(CompleteOperation {
        operation_id,
        labor_minutes: labor,
        machine_minutes: machine,
    })
}

pub fn draft_evidence_set(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for item in text.split(',') {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let id = clean_id(trimmed)
            .ok_or_else(|| "Give clean evidence attachment set ids.".to_owned())?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    if out.len() > 10 {
        return Err("Give at most ten evidence attachment sets.".to_owned());
    }
    Ok(out)
}

pub fn draft_material_allocations(text: &str) -> Result<Vec<MaterialAllocation>, String> {
    let mut out = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() != 4 {
            return Err(
                "Each material line needs product id, lot id, quantity and balance version."
                    .to_owned(),
            );
        }
        let product_id = clean_id(fields[0])
            .ok_or_else(|| "Give the material product id for each lot line.".to_owned())?;
        let lot_id = clean_id(fields[1])
            .ok_or_else(|| "Give the lot id for each material line.".to_owned())?;
        if !qty_text_ok(fields[2]) {
            return Err("Material quantity must be a positive amount such as 2.25.".to_owned());
        }
        let balance_version: i64 = fields[3].parse().map_err(|_| {
            "Balance version must be a whole number of at least 1.".to_owned()
        })?;
        if balance_version < 1 {
            return Err("Balance version must be a whole number of at least 1.".to_owned());
        }
        if !seen.insert((product_id.clone(), lot_id.clone())) {
            return Err("Each material lot may appear only once.".to_owned());
        }
        out.push(MaterialAllocation {
            product_id,
            lot_id,
            quantity: fields[2].to_owned(),
            balance_version,
        });
        if out.len() > 500 {
            return Err("Select at most five hundred material lots.".to_owned());
        }
    }
    Ok(out)
}

pub fn draft_output_allocations(text: &str) -> Result<Vec<OutputAllocation>, String> {
    let mut out = Vec::new();
    let mut lots: HashSet<String> = HashSet::new();
    let mut serials: HashSet<String> = HashSet::new();
    let mut plain = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() > 4 {
            return Err(
                "Each output line needs quantity, lot code, serial number and expiry date."
                    .to_owned(),
            );
        }
        while fields.len() < 4 {
            fields.push("");
        }
        if !qty_text_ok(fields[0]) {
            return Err("Output quantity must be a positive amount such as 12.5.".to_owned());
        }
        let identity = |value: &str| -> Result<Option<String>, String> {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if trimmed.chars().count() <= 120 {
                Ok(Some(trimmed.to_owned()))
            } else {
                Err("Lot code and serial number must be at most 120 characters.".to_owned())
            }
        };
        let expiry = fields[3].trim();
        let expiry_date = if expiry.is_empty() {
            None
        } else if date_ok(expiry) {
            Some(expiry.to_owned())
        } else {
            return Err("Output expiry must be a date such as 2027-06-30.".to_owned());
        };
        let lot_code = identity(fields[1])?;
        let serial_number = identity(fields[2])?;
        let dup_lot = lot_code.as_ref().is_some_and(|value| !lots.insert(value.clone()));
        let dup_serial = serial_number
            .as_ref()
            .is_some_and(|value| !serials.insert(value.clone()));
        let dup_plain = lot_code.is_none() && serial_number.is_none() && plain;
        plain |= lot_code.is_none() && serial_number.is_none();
        if dup_lot || dup_serial || dup_plain {
            return Err("Each output lot may appear only once.".to_owned());
        }
        out.push(OutputAllocation {
            quantity: fields[0].to_owned(),
            lot_code,
            serial_number,
            expiry_date,
        });
        if out.len() > 500 {
            return Err("Select at most five hundred output lots.".to_owned());
        }
    }
    Ok(out)
}

pub fn require_material_allocations(
    allocations: &[MaterialAllocation],
    tracked: bool,
) -> Result<(), String> {
    if tracked && allocations.is_empty() {
        return Err("Give at least one material lot line.".to_owned());
    }
    Ok(())
}

pub fn require_output_allocations(
    allocations: &[OutputAllocation],
    tracking_mode: &str,
) -> Result<(), String> {
    if tracking_mode == "none" {
        return Ok(());
    }
    if allocations.is_empty() {
        return Err("Give at least one output lot line.".to_owned());
    }
    for allocation in allocations {
        if tracking_mode == "lot"
            && !allocation
                .lot_code
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
        {
            return Err("Give a lot code for each output lot.".to_owned());
        }
        if tracking_mode == "serial"
            && !allocation
                .serial_number
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
        {
            return Err("Give a serial number for each output item.".to_owned());
        }
        if tracking_mode == "serial" && qty_milli(&allocation.quantity) != Some(1000) {
            return Err("Each output serial must identify one unit.".to_owned());
        }
    }
    Ok(())
}

pub fn output_tracking_mode(
    products: Option<&[InitialProduct]>,
    output_product_id: Option<&str>,
) -> String {
    products
        .and_then(|items| {
            output_product_id.and_then(|id| items.iter().find(|item| item.id == id))
        })
        .map(|item| item.tracking_mode.clone())
        .unwrap_or_default()
}

pub fn materials_tracked(
    products: Option<&[InitialProduct]>,
    line_product_ids: Option<&[String]>,
) -> bool {
    let Some(ids) = line_product_ids else {
        return true;
    };
    ids.iter().any(|id| {
        products
            .and_then(|items| items.iter().find(|item| &item.id == id))
            .map(|item| item.tracking_mode.as_str())
            .unwrap_or("")
            != "none"
    })
}

pub fn operation_choices(operations: &[SpecDetailOperation]) -> Vec<(String, String)> {
    let mut sorted: Vec<&SpecDetailOperation> = operations.iter().collect();
    sorted.sort_by(|a, b| a.ordinal.cmp(&b.ordinal).then_with(|| a.id.cmp(&b.id)));
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for operation in sorted {
        if seen.insert(operation.id.clone()) {
            out.push((
                operation.id.clone(),
                format!(
                    "{} · {} · {} + {} min",
                    operation.name,
                    operation.resource_name,
                    operation.setup_minutes,
                    operation.run_minutes_per_batch
                ),
            ));
        }
    }
    out
}

fn scaled_minor(text: &str, places: usize) -> Option<i64> {
    let (whole, fraction) = match text.trim().split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (text.trim(), ""),
    };
    if whole.is_empty()
        || fraction.len() > places
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let scale = 10_i64.checked_pow(places as u32)?;
    let whole_minor = whole.parse::<i64>().ok()?.checked_mul(scale)?;
    let padded = format!("{fraction:0<places$}");
    let fraction_minor: i64 = if padded.is_empty() {
        0
    } else {
        padded.parse().ok()?
    };
    whole_minor.checked_add(fraction_minor)
}

fn minor_text(minor: i64) -> String {
    format!("{}.{:02}", grouped((minor / 100) as u64), minor % 100)
}

pub fn event_detail_text(event: &OrderEvent) -> String {
    let detail = &event.detail;
    let mut bits: Vec<String> = Vec::new();
    if let Some(minutes) = detail.labor_minutes {
        bits.push(format!("labor {minutes} min"));
    }
    if let Some(minutes) = detail.machine_minutes {
        bits.push(format!("machine {minutes} min"));
    }
    if let Some(output) = &detail.output_quantity {
        bits.push(format!("output {output}"));
    }
    if let Some(scrap) = &detail.scrap_quantity {
        if scrap.trim() != "0" {
            bits.push(format!("scrap {scrap}"));
        }
    }
    if let Some(cost) = &detail.labor_cost {
        bits.push(format!("labor cost {cost}"));
    }
    if let Some(cost) = &detail.overhead_cost {
        bits.push(format!("overhead {cost}"));
    }
    bits.join(" \u{b7} ")
}

pub fn labor_totals(
    page: &OrderEventPage,
) -> Option<(i64, i64, String, String, String, String)> {
    let (mut labor_min, mut machine_min, mut labor_minor, mut overhead_minor) = (0_i64, 0_i64, 0_i64, 0_i64);
    let (mut output_milli, mut scrap_milli) = (0_i64, 0_i64);
    let mut seen = false;
    for event in &page.items {
        let detail = &event.detail;
        if let Some(minutes) = detail.labor_minutes {
            labor_min = labor_min.checked_add(minutes)?;
            seen = true;
        }
        if let Some(minutes) = detail.machine_minutes {
            machine_min = machine_min.checked_add(minutes)?;
            seen = true;
        }
        if let Some(cost) = &detail.labor_cost {
            labor_minor = labor_minor.checked_add(scaled_minor(cost, 2)?)?;
            seen = true;
        }
        if let Some(cost) = &detail.overhead_cost {
            overhead_minor = overhead_minor.checked_add(scaled_minor(cost, 2)?)?;
            seen = true;
        }
        if let Some(output) = &detail.output_quantity {
            output_milli = output_milli.checked_add(scaled_minor(output, 3)?)?;
            seen = true;
        }
        if let Some(scrap) = &detail.scrap_quantity {
            scrap_milli = scrap_milli.checked_add(scaled_minor(scrap, 3)?)?;
            seen = true;
        }
    }
    if !seen {
        return None;
    }
    Some((
        labor_min,
        machine_min,
        minor_text(labor_minor),
        minor_text(overhead_minor),
        qty(output_milli),
        qty(scrap_milli),
    ))
}

pub fn order_event_row(event: &OrderEvent) -> Row {
    let detail = event_detail_text(event);
    Row {
        id: event.id.clone(),
        title: format!("v{} \u{b7} {}", event.version, event.action),
        sub: join_bits(&[&event.status, &event.reason, &detail]),
        amount: event.actor_id.clone(),
    }
}

pub fn order_event_rows(page: &OrderEventPage) -> Vec<Row> {
    let mut events: Vec<&OrderEvent> = page.items.iter().collect();
    events.sort_by_key(|event| event.version);
    events.iter().map(|event| order_event_row(event)).collect()
}

pub fn retryable(error: &ManufacturingError) -> bool {
    matches!(
        error,
        ManufacturingError::Unauthorized
            | ManufacturingError::Forbidden
            | ManufacturingError::Unavailable(_)
    )
}

pub fn ambiguous(error: &ManufacturingError) -> bool {
    matches!(error, ManufacturingError::Unavailable(_))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldDecision {
    Reuse,
    Fresh,
    Blocked,
}

pub const HOLD_BLOCKED_TEXT: &str =
    "Retry the submitted change first. A new key is issued only after the server gives a definite answer.";

pub fn can_discard(error: Option<&ManufacturingError>, busy: bool) -> bool {
    !busy && error.is_some_and(|error| !ambiguous(error))
}

pub fn panel_uncertain(
    any_busy: bool,
    held: bool,
    error: Option<&ManufacturingError>,
) -> bool {
    any_busy || held || error.is_some_and(ambiguous)
}

pub fn live_uncertain(stale: bool, pending: bool) -> bool {
    stale || pending
}

fn clear_hold<T: 'static>(
    mut intent: Signal<Option<T>>,
    mut key: Signal<String>,
    mut problem: Signal<Option<String>>,
) {
    intent.set(None);
    key.set(String::new());
    problem.set(None);
}

pub fn hold_decision<T: PartialEq>(
    prior: &Option<T>,
    wanted: &T,
    key: &str,
    uncertain: bool,
) -> HoldDecision {
    if !uncertain {
        return HoldDecision::Fresh;
    }
    if prior.as_ref() == Some(wanted) && !key.is_empty() {
        return HoldDecision::Reuse;
    }
    if prior.is_some() {
        return HoldDecision::Blocked;
    }
    HoldDecision::Fresh
}

pub fn held_scope_uncertain(held: bool, key_held: bool, pending: bool, settled: bool) -> bool {
    held && key_held && (pending || !settled)
}

pub fn held_settled<D>(
    got: &Option<Option<Result<D, ManufacturingError>>>,
    receipt_ok: impl FnOnce(&D) -> bool,
) -> bool {
    match got.as_ref() {
        Some(Some(Ok(done))) => receipt_ok(done),
        Some(Some(Err(error))) => !ambiguous(error),
        _ => false,
    }
}

pub fn spec_row(spec: &Spec) -> Row {
    Row {
        id: spec.id.clone(),
        title: if spec.name.trim().is_empty() {
            spec.id.clone()
        } else {
            spec.name.clone()
        },
        sub: join_bits(&[&spec.mode, &spec.state]),
        amount: qty(spec.batch_quantity_milli),
    }
}

pub fn scenario_row(scenario: &Scenario) -> Row {
    Row {
        id: scenario.id.clone(),
        title: scenario.id.clone(),
        sub: join_bits(&[&scenario.state, &scenario.due_date]),
        amount: qty(scenario.demand_quantity_milli),
    }
}

pub fn recommendation_row(rec: &Recommendation) -> Row {
    Row {
        id: rec.id.clone(),
        title: rec.id.clone(),
        sub: join_bits(&[&rec.state, &rec.feasible_date]),
        amount: qty(rec.recommended_quantity_milli),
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

pub fn spec_rows(page: &SpecPage) -> Vec<Row> {
    page.items.iter().map(spec_row).collect()
}

pub fn scenario_rows(page: &ScenarioPage) -> Vec<Row> {
    page.items.iter().map(scenario_row).collect()
}

pub fn scenario_shortage_row(shortage: &ScenarioShortage) -> Row {
    Row {
        id: shortage.product_id.clone(),
        title: shortage.product_id.clone(),
        sub: format!(
            "required {} · available {} · incoming {}",
            qty(shortage.required_milli),
            qty(shortage.available_milli),
            qty(shortage.incoming_milli)
        ),
        amount: qty(shortage.shortage_milli),
    }
}

pub fn scenario_shortage_rows(detail: &ScenarioDetail) -> Vec<Row> {
    detail.shortages.iter().map(scenario_shortage_row).collect()
}

pub fn shortage_total_milli(detail: &ScenarioDetail) -> Option<i64> {
    let mut total: i64 = 0;
    for shortage in &detail.shortages {
        total = total.checked_add(shortage.shortage_milli)?;
    }
    Some(total)
}

pub fn recommendation_rows(page: &RecommendationPage) -> Vec<Row> {
    page.items.iter().map(recommendation_row).collect()
}

pub fn find_spec<'a>(page: &'a SpecPage, id: &str) -> Option<&'a Spec> {
    page.items.iter().find(|spec| spec.id == id)
}

pub fn find_scenario<'a>(page: &'a ScenarioPage, id: &str) -> Option<&'a Scenario> {
    page.items.iter().find(|scenario| scenario.id == id)
}

pub fn find_recommendation<'a>(
    page: &'a RecommendationPage,
    id: &str,
) -> Option<&'a Recommendation> {
    page.items.iter().find(|rec| rec.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_spec(page: &SpecPage, id: &str) -> Pick {
    match find_spec(page, id) {
        Some(spec) => Pick::Show(spec.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_scenario(page: &ScenarioPage, id: &str) -> Pick {
    match find_scenario(page, id) {
        Some(scenario) => Pick::Show(scenario.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_recommendation(page: &RecommendationPage, id: &str) -> Pick {
    match find_recommendation(page, id) {
        Some(rec) => Pick::Show(rec.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn order_row(order: &Order) -> Row {
    Row {
        id: order.id.clone(),
        title: if order.specification_name.trim().is_empty() {
            order.id.clone()
        } else {
            order.specification_name.clone()
        },
        sub: join_bits(&[&order.status, &order.specification_id]),
        amount: qty(order.planned_quantity_milli),
    }
}

pub fn order_rows(page: &OrderPage) -> Vec<Row> {
    page.items.iter().map(order_row).collect()
}

pub fn find_order<'a>(page: &'a OrderPage, id: &str) -> Option<&'a Order> {
    page.items.iter().find(|order| order.id == id)
}

pub fn pick_order(page: &OrderPage, id: &str) -> Pick {
    match find_order(page, id) {
        Some(order) => Pick::Show(order.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn open_order_count(page: &OrderPage) -> usize {
    page.items
        .iter()
        .filter(|order| !matches!(order.status.as_str(), "completed" | "cancelled"))
        .count()
}

pub fn resource_access_ok(access: &Access) -> bool {
    access.can_write() && access.can_review()
}

pub fn resource_note(access: &Access) -> Option<String> {
    if resource_access_ok(access) {
        None
    } else {
        Some(
            "Your role can view production resources but cannot configure them. Configuring needs both records.write and records.review permission, without a department scope."
                .to_owned(),
        )
    }
}

pub fn draft_resource(
    branch: &str,
    code: &str,
    name: &str,
    daily_text: &str,
    weekdays_text: &str,
    status: &str,
) -> Result<ResourceInput, String> {
    let branch_id = clean_id(branch).ok_or_else(|| "Give the resource branch id.".to_owned())?;
    let code = code.trim();
    if !(2..=64).contains(&code.chars().count()) || code.chars().any(char::is_control) {
        return Err("Give the resource a code of at least 2 characters.".to_owned());
    }
    let name = name.trim();
    if !(2..=160).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err("Give the resource a name of at least 2 characters.".to_owned());
    }
    let daily_minutes: i64 = daily_text
        .trim()
        .parse()
        .map_err(|_| "Daily minutes must be a whole number.".to_owned())?;
    if !(1..=1440).contains(&daily_minutes) {
        return Err("Daily minutes must be between 1 and 1440.".to_owned());
    }
    let raw_days: Vec<&str> = weekdays_text.split(',').collect();
    if raw_days.is_empty() || raw_days.len() > 7 {
        return Err("Give between 1 and 7 working weekdays such as 1,2,3,4,5.".to_owned());
    }
    let mut work_weekdays = Vec::with_capacity(raw_days.len());
    for raw in &raw_days {
        let day: i64 = raw
            .trim()
            .parse()
            .map_err(|_| "Working weekdays must be whole numbers from 0 to 6.".to_owned())?;
        if !(0..=6).contains(&day) {
            return Err("Working weekdays must be whole numbers from 0 to 6.".to_owned());
        }
        work_weekdays.push(day);
    }
    work_weekdays.sort_unstable();
    work_weekdays.dedup();
    if !matches!(status, "active" | "archived") {
        return Err("Choose active or archived status.".to_owned());
    }
    Ok(ResourceInput {
        branch_id,
        code: code.to_owned(),
        name: name.to_owned(),
        daily_minutes,
        work_weekdays,
        status: status.to_owned(),
    })
}

pub fn draft_calendar(
    work_date: &str,
    minutes_text: &str,
    reason: &str,
    resource_version: i64,
    expected_version: i64,
) -> Result<SaveCalendar, String> {
    let date = work_date.trim();
    if !date_ok(date) {
        return Err("Work date must be a date such as 2026-12-31.".to_owned());
    }
    if resource_version < 1 {
        return Err("Reload the resource before setting its calendar.".to_owned());
    }
    if expected_version < 0 {
        return Err("Reload the calendar before setting the override.".to_owned());
    }
    let available_minutes: i64 = minutes_text
        .trim()
        .parse()
        .map_err(|_| "Available minutes must be a whole number.".to_owned())?;
    if !(0..=1440).contains(&available_minutes) {
        return Err("Available minutes must be between 0 and 1440.".to_owned());
    }
    if !reason_ok(reason) {
        return Err("Give a calendar reason of at least 3 characters.".to_owned());
    }
    Ok(SaveCalendar {
        resource_version,
        expected_version,
        work_date: date.to_owned(),
        available_minutes,
        reason: reason.trim().to_owned(),
    })
}

pub fn calendar_for(page: &ResourcePage, resource_id: &str) -> Vec<CalendarDay> {
    page.calendar
        .iter()
        .filter(|day| day.resource_id == resource_id)
        .cloned()
        .collect()
}

pub fn calendar_expected(page: &ResourcePage, resource_id: &str, work_date: &str) -> i64 {
    page.calendar
        .iter()
        .find(|day| day.resource_id == resource_id && day.work_date == work_date.trim())
        .map(|day| day.version)
        .unwrap_or(0)
}

pub fn resource_create_receipt_ok(
    input: &ResourceInput,
    key: &str,
    done: &ResourceCommand,
) -> bool {
    done.id == format!("production-resource-{key}")
        && done.version == 1
        && done.status == input.status
}

pub fn resource_update_receipt_ok(
    id: &str,
    input: &ResourceInput,
    expected_version: i64,
    done: &ResourceCommand,
) -> bool {
    done.id == id
        && expected_version.checked_add(1) == Some(done.version)
        && done.status == input.status
}

pub fn calendar_receipt_ok(id: &str, input: &SaveCalendar, done: &CalendarCommand) -> bool {
    done.id == id
        && done.work_date == input.work_date
        && input.expected_version.checked_add(1) == Some(done.version)
}

pub fn resource_row(resource: &Resource) -> Row {
    Row {
        id: resource.id.clone(),
        title: if resource.name.trim().is_empty() {
            resource.id.clone()
        } else {
            resource.name.clone()
        },
        sub: join_bits(&[&resource.code, &resource.status, &resource.branch_id]),
        amount: format!("{} min/day", resource.daily_minutes),
    }
}

pub fn resource_rows(page: &ResourcePage) -> Vec<Row> {
    page.items.iter().map(resource_row).collect()
}

pub fn find_resource<'a>(page: &'a ResourcePage, id: &str) -> Option<&'a Resource> {
    page.items.iter().find(|item| item.id == id)
}

pub fn pick_resource(page: &ResourcePage, id: &str) -> Pick {
    match find_resource(page, id) {
        Some(resource) => Pick::Show(resource.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn active_resource_count(page: &ResourcePage) -> usize {
    page.items
        .iter()
        .filter(|item| item.status == "active")
        .count()
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "Loaded".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "mfg-head",
            p { class: "mfg-eyebrow", "Manufacturing · {slug}" }
            h1 { class: "mfg-title", "{title}" }
        }
    }
}

fn discard_block(on_discard: Callback<()>) -> Element {
    rsx! {
        div { class: "mfg-actions",
            button {
                class: "mfg-btn mfg-btn-ghost",
                type: "button",
                onclick: move |_| on_discard.call(()),
                "Discard submitted change and start again"
            }
        }
    }
}

fn fail_block(error: &ManufacturingError, retry: Callback<()>) -> Element {
    if *error == ManufacturingError::Forbidden {
        rsx! {
            div { class: "mfg-signin", role: "alert",
                p { class: "mfg-signin-title", "No permission" }
                p { class: "mfg-muted", "{error_line(error)}" }
                button {
                    class: "mfg-btn mfg-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else if *error == ManufacturingError::Unauthorized {
        rsx! {
            div { class: "mfg-signin", role: "alert",
                p { class: "mfg-signin-title", "Sign-in required" }
                p { class: "mfg-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "mfg-btn mfg-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "mfg-load-error",
                p { class: "mfg-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "mfg-btn mfg-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn spec_detail(spec: &Spec) -> Element {
    let yield_text = format!("{} bps", spec.expected_yield_bps);
    rsx! {
        dl { class: "mfg-fields",
            div { class: "mfg-field", dt { "Name" } dd { "{spec.name}" } }
            div { class: "mfg-field", dt { "Mode" } dd { "{spec.mode}" } }
            div { class: "mfg-field", dt { "Output product" } dd { "{spec.output_product_id}" } }
            div { class: "mfg-field", dt { "Batch quantity" } dd { "{qty(spec.batch_quantity_milli)}" } }
            div { class: "mfg-field", dt { "Expected yield" } dd { "{yield_text}" } }
            div { class: "mfg-field", dt { "State" } dd { "{spec.state}" } }
            div { class: "mfg-field", dt { "Version" } dd { "{spec.version}" } }
            div { class: "mfg-field", dt { "Lines" } dd { "{spec.line_count}" } }
            div { class: "mfg-field", dt { "Operations" } dd { "{spec.operation_count}" } }
        }
    }
}

fn spec_composition(detail: &SpecDetail) -> Element {
    rsx! {
        div { class: "mfg-review",
            p { class: "mfg-empty-title", "Materials" }
            div { class: "mfg-rows",
                for line in &detail.lines {
                    div { class: "mfg-row", key: "{line.ordinal}",
                        span {
                            span { class: "mfg-row-title", "{line.product_id}" }
                            span { class: "mfg-row-sub",
                                if let Some(group) = &line.substitution_group {
                                    "Substitution group {group}"
                                } else {
                                    "No substitution group"
                                }
                            }
                        }
                        span { class: "mfg-row-amount", "{qty(line.quantity_milli)}" }
                    }
                }
            }
            p { class: "mfg-empty-title", "Routing operations" }
            if detail.operations.is_empty() {
                p { class: "mfg-muted", "No routing operations." }
            }
            div { class: "mfg-rows",
                for operation in &detail.operations {
                    div { class: "mfg-row", key: "{operation.ordinal}",
                        span {
                            span { class: "mfg-row-title", "{operation.name}" }
                            span { class: "mfg-row-sub", "{operation.resource_name} · {operation.resource_id}" }
                        }
                        span { class: "mfg-row-amount", "{operation.setup_minutes} + {operation.run_minutes_per_batch} min" }
                    }
                }
            }
        }
    }
}

fn spec_composition_note() -> Element {
    rsx! {
        p { class: "mfg-muted",
            "Material and operation detail is unavailable here. The counts above come from the specification register."
        }
    }
}

fn scenario_shortages(detail: &ScenarioDetail) -> Element {
    let total = shortage_total_milli(detail)
        .map(qty)
        .unwrap_or_else(|| "too large to total".to_owned());
    rsx! {
        div { class: "mfg-review",
            p { class: "mfg-empty-title", "Material shortages" }
            if detail.shortages.is_empty() {
                p { class: "mfg-muted", "No material shortages for this scenario." }
            }
            div { class: "mfg-rows",
                for (index, shortage) in detail.shortages.iter().enumerate() {
                    div { class: "mfg-row", key: "{index}",
                        span {
                            span { class: "mfg-row-title", "{shortage.product_id}" }
                            span { class: "mfg-row-sub",
                                "Required {qty(shortage.required_milli)} · available {qty(shortage.available_milli)} · incoming {qty(shortage.incoming_milli)}"
                            }
                        }
                        span { class: "mfg-row-amount", "{qty(shortage.shortage_milli)}" }
                    }
                }
            }
            p { class: "mfg-muted", "Total shortage {total}." }
            if let Some(comparison) = &detail.comparison {
                p { class: "mfg-muted", "{comparison_text(comparison)}" }
            }
        }
    }
}

fn scenario_shortages_note() -> Element {
    rsx! {
        p { class: "mfg-muted",
            "Shortage line detail is unavailable here. The shortage count above comes from the scenario register."
        }
    }
}

fn scenario_detail(scenario: &Scenario) -> Element {
    let spec_text = format!("{} · v{}", scenario.specification_id, scenario.specification_version);
    rsx! {
        dl { class: "mfg-fields",
            div { class: "mfg-field", dt { "Specification" } dd { "{spec_text}" } }
            div { class: "mfg-field", dt { "Demand quantity" } dd { "{qty(scenario.demand_quantity_milli)}" } }
            div { class: "mfg-field", dt { "Due date" } dd { "{scenario.due_date}" } }
            div { class: "mfg-field", dt { "Capacity minutes" } dd { "{scenario.capacity_minutes}" } }
            div { class: "mfg-field", dt { "State" } dd { "{scenario.state}" } }
            div { class: "mfg-field", dt { "Version" } dd { "{scenario.version}" } }
            div { class: "mfg-field", dt { "Shortages" } dd { "{scenario.shortage_count}" } }
        }
    }
}

fn recommendation_detail(rec: &Recommendation) -> Element {
    let scenario_text = format!("{} · v{}", rec.scenario_id, rec.scenario_version);
    rsx! {
        dl { class: "mfg-fields",
            div { class: "mfg-field", dt { "Recommendation" } dd { "{rec.id}" } }
            div { class: "mfg-field", dt { "Scenario" } dd { "{scenario_text}" } }
            div { class: "mfg-field", dt { "Recommended quantity" } dd { "{qty(rec.recommended_quantity_milli)}" } }
            div { class: "mfg-field", dt { "Required minutes" } dd { "{rec.required_minutes}" } }
            div { class: "mfg-field", dt { "Feasible date" } dd { "{rec.feasible_date}" } }
            div { class: "mfg-field", dt { "State" } dd { "{rec.state}" } }
            div { class: "mfg-field", dt { "Version" } dd { "{rec.version}" } }
        }
    }
}

fn order_detail(order: &Order) -> Element {
    let spec_text = format!(
        "{} · {}",
        order.specification_name, order.specification_id
    );
    let spec_version_text = format!("v{}", order.specification_version);
    rsx! {
        dl { class: "mfg-fields",
            div { class: "mfg-field", dt { "Specification" } dd { "{spec_text}" } }
            div { class: "mfg-field", dt { "Specification version" } dd { "{spec_version_text}" } }
            div { class: "mfg-field", dt { "Planned quantity" } dd { "{qty(order.planned_quantity_milli)}" } }
            div { class: "mfg-field", dt { "Status" } dd { "{order.status}" } }
            div { class: "mfg-field", dt { "Version" } dd { "{order.version}" } }
            div { class: "mfg-field", dt { "Warehouse" } dd { "{order.warehouse_id}" } }
            div { class: "mfg-field", dt { "Updated at" } dd { "{order.updated_at}" } }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "mfg-empty",
            p { class: "mfg-empty-title", "{title}" }
            p { class: "mfg-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn slug_ok(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn production_href(slug: &str, child: &str) -> Option<String> {
    if !slug_ok(slug) || !matches!(child, "planning" | "manufacturing") {
        return None;
    }
    Some(format!(
        "/holdings/{}/production/{}",
        erpx_client::wire::escape(slug),
        child
    ))
}

pub fn production_links(slug: &str, planning: bool, work: bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (label, child, ok) in [
        ("Production planning", "planning", planning),
        ("Production work", "manufacturing", work),
    ] {
        if ok {
            if let Some(href) = production_href(slug, child) {
                out.push((label.to_owned(), href));
            }
        }
    }
    out
}

#[allow(non_snake_case)]
pub fn ManufacturingHome(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let specs = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_specs().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let scenarios = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_scenarios().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let recs = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_recommendations().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let orders = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_orders().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let resources = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_resources().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let scope_changed = port_stale(&live_port, &port);
    if scope_changed {
        live_port.set(port.clone());
        clear(specs);
        clear(scenarios);
        clear(recs);
        clear(orders);
        clear(resources);
    }
    let got_specs = specs.read();
    let (spec_value, spec_caption) = tile(view((*got_specs).as_ref()), |page: &SpecPage| {
        page.items.len()
    });
    let got_scenarios = scenarios.read();
    let (scenario_value, scenario_caption) =
        tile(view((*got_scenarios).as_ref()), |page: &ScenarioPage| {
            page.items.len()
        });
    let got_recs = recs.read();
    let (rec_value, rec_caption) = tile(view((*got_recs).as_ref()), |page: &RecommendationPage| {
        proposed_count(page)
    });
    let got_orders = orders.read();
    let (order_value, order_caption) =
        tile(view((*got_orders).as_ref()), |page: &OrderPage| open_order_count(page));
    let got_resources = resources.read();
    let (resource_value, resource_caption) =
        tile(view((*got_resources).as_ref()), |page: &ResourcePage| {
            active_resource_count(page)
        });
    let (demand_value, demand_caption, shortage_value, shortage_caption) =
        match view((*got_scenarios).as_ref()) {
            View::Wait => (
                "…".to_owned(),
                "Loading".to_owned(),
                "…".to_owned(),
                "Loading".to_owned(),
            ),
            View::Fail(error) => (
                "!".to_owned(),
                error_line(error),
                "!".to_owned(),
                error_line(error),
            ),
            View::Ready(page) => match scenario_totals(page) {
                Some((demand, shortages)) => (
                    qty(demand),
                    "Loaded".to_owned(),
                    shortages.to_string(),
                    "Loaded".to_owned(),
                ),
                None => (
                    "!".to_owned(),
                    "Too large to total".to_owned(),
                    "!".to_owned(),
                    "Too large to total".to_owned(),
                ),
            },
        };
    let planning_ok = matches!(&*got_scenarios, Some(Ok(_)));
    let work_ok = matches!(&*got_orders, Some(Ok(_)));
    let link_rows: Vec<(String, String, String, String)> =
        production_links(&holding_slug, planning_ok, work_ok)
            .into_iter()
            .map(|(label, href)| {
                let (value, caption) = if label == "Production planning" {
                    (scenario_value.clone(), scenario_caption.clone())
                } else {
                    (order_value.clone(), order_caption.clone())
                };
                (label, value, caption, href)
            })
            .collect();
    let pending = matches!(&*got_specs, None)
        || matches!(&*got_scenarios, None)
        || matches!(&*got_recs, None)
        || matches!(&*got_orders, None)
        || matches!(&*got_resources, None);
    let empty_note = if link_rows.is_empty() && !pending {
        rsx! {
            p { class: "mfg-muted", "No pages are available for your selected work role." }
        }
    } else {
        rsx! {}
    };
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Manufacturing home", &holding_slug)}
            section { class: "mfg-tiles", aria_label: "Manufacturing summary",
                div { class: "mfg-tile",
                    span { class: "mfg-tile-label", "Specifications" }
                    span { class: "mfg-tile-value", "{spec_value}" }
                    span { class: "mfg-tile-caption", "{spec_caption}" }
                }
                div { class: "mfg-tile",
                    span { class: "mfg-tile-label", "Planning scenarios" }
                    span { class: "mfg-tile-value", "{scenario_value}" }
                    span { class: "mfg-tile-caption", "{scenario_caption}" }
                }
                div { class: "mfg-tile",
                    span { class: "mfg-tile-label", "Planned demand" }
                    span { class: "mfg-tile-value", "{demand_value}" }
                    span { class: "mfg-tile-caption", "{demand_caption}" }
                }
                div { class: "mfg-tile",
                    span { class: "mfg-tile-label", "Scenario shortages" }
                    span { class: "mfg-tile-value", "{shortage_value}" }
                    span { class: "mfg-tile-caption", "{shortage_caption}" }
                }
                div { class: "mfg-tile",
                    span { class: "mfg-tile-label", "Proposed recommendations" }
                    span { class: "mfg-tile-value", "{rec_value}" }
                    span { class: "mfg-tile-caption", "{rec_caption}" }
                }
                div { class: "mfg-tile",
                    span { class: "mfg-tile-label", "Open work orders" }
                    span { class: "mfg-tile-value", "{order_value}" }
                    span { class: "mfg-tile-caption", "{order_caption}" }
                }
                div { class: "mfg-tile",
                    span { class: "mfg-tile-label", "Active resources" }
                    span { class: "mfg-tile-value", "{resource_value}" }
                    span { class: "mfg-tile-caption", "{resource_caption}" }
                }
            }
            section { class: "mfg-card", aria_label: "Production destinations",
                h2 { class: "mfg-h2", "Production" }
                p { class: "mfg-muted", "Choose a page in your current work scope." }
                div { class: "mfg-rows",
                    for (label, value, caption, href) in link_rows {
                        a { key: "{label}", class: "mfg-row", href: "{href}", style: "text-decoration:none",
                            span {
                                span { class: "mfg-row-title", "{label}" }
                                span { class: "mfg-row-sub", "{caption}" }
                            }
                            span { class: "mfg-row-amount", "{value}" }
                        }
                    }
                }
                {empty_note}
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReviewIntent {
    id: String,
    action: String,
    version: i64,
    reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CancelIntent {
    id: String,
    version: i64,
    reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RecIntent {
    id: String,
    action: String,
    version: i64,
    reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OrderCancelIntent {
    id: String,
    version: i64,
    reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OrderScrapIntent {
    id: String,
    version: i64,
    reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ExecKind {
    Reserve { expires_at: i64 },
    Issue {
        allocations: Vec<MaterialAllocation>,
        tracked: bool,
    },
    Report {
        report: ReportOrder,
        evidence: Vec<String>,
    },
    PassQc {
        allocations: Vec<OutputAllocation>,
        tracking_mode: String,
        evidence: Vec<String>,
    },
    FailQc {
        evidence: Vec<String>,
    },
    Rework {
        evidence: Vec<String>,
    },
    Complete { operation: CompleteOperation },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExecIntent {
    id: String,
    version: i64,
    reason: String,
    kind: ExecKind,
}

fn exec_action(kind: &ExecKind) -> &'static str {
    match kind {
        ExecKind::Reserve { .. } => "reserve",
        ExecKind::Issue { .. } => "issue",
        ExecKind::Report { .. } => "report",
        ExecKind::PassQc { .. } => "pass-qc",
        ExecKind::FailQc { .. } => "fail-qc",
        ExecKind::Rework { .. } => "rework",
        ExecKind::Complete { .. } => "complete-operation",
    }
}

fn reserve_wanted(
    prior: &Option<ExecIntent>,
    id: &str,
    version: i64,
    reason: &str,
    expires_at: i64,
) -> ExecIntent {
    let expires_at = match prior {
        Some(held) if held.id == id && held.version == version && held.reason == reason => {
            match held.kind {
                ExecKind::Reserve {
                    expires_at: held_expiry,
                } => held_expiry,
                _ => expires_at,
            }
        }
        _ => expires_at,
    };
    ExecIntent {
        id: id.to_owned(),
        version,
        reason: reason.to_owned(),
        kind: ExecKind::Reserve { expires_at },
    }
}

#[allow(clippy::too_many_arguments)]
fn recommendation_panel(
    rec: Recommendation,
    access: Access,
    reason_signal: Signal<String>,
    intent_signal: Signal<Option<RecIntent>>,
    key_signal: Signal<String>,
    problem_signal: Signal<Option<String>>,
    receipt: Option<RecommendationCommand>,
    error: Option<ManufacturingError>,
    busy: bool,
    held_uncertain: bool,
    rec_done: dioxus::hooks::Resource<Option<Result<RecommendationCommand, ManufacturingError>>>,
    reload: Callback<()>,
    retry: Callback<()>,
    restart: Callback<()>,
) -> Element {
    let mine = intent_signal
        .read()
        .clone()
        .is_some_and(|intent| intent.id == rec.id);
    let receipt = if mine { receipt } else { None };
    let error = if mine { error } else { None };
    let any_busy = busy;
    let busy = busy && mine;
    let uncertain = panel_uncertain(any_busy, held_uncertain, error.as_ref());
    let reason_now = reason_signal.read().clone();
    let problem_now = problem_signal.read().clone();
    let input_id = format!("mfg-rec-{}", rec.id);
    let approve_id = rec.id.clone();
    let approve_version = rec.version;
    let reject_id = rec.id.clone();
    let reject_version = rec.version;
    rsx! {
        {recommendation_detail(&rec)}
        if !rec_review_actions(&rec.state).is_empty() && review_access_ok(&access) {
            div { class: "mfg-review",
                label { class: "mfg-label", for: "{input_id}",
                    "Review reason"
                    input {
                        id: "{input_id}",
                        class: "mfg-input",
                        disabled: busy || uncertain,
                        value: "{reason_now}",
                        oninput: move |event| {
                            let mut reason_signal = reason_signal;
                            reason_signal.set(event.value());
                        },
                    }
                }
                p { class: "mfg-muted",
                    "Reviewing version {rec.version}. Approval creates a manufacturing order. Review must come from someone other than the planner who calculated the scenario."
                }
                if let Some(message) = &problem_now {
                    p { class: "mfg-error", role: "alert", "{message}" }
                }
                if let Some(error) = &error {
                    {fail_block(error, retry)}
                }
                if can_discard(error.as_ref(), busy) {
                    {discard_block(Callback::new(move |_: ()| {
                        clear_hold(intent_signal, key_signal, problem_signal);
                        restart.call(());
                    }))}
                }
                if let Some(done) = &receipt {
                    div { class: "mfg-done", role: "status",
                        p { class: "mfg-empty-title", "Recommendation reviewed" }
                        if let Some(order) = &done.order_id {
                            p { class: "mfg-muted",
                                "Recommendation is now {done.status} at version {done.version}. Manufacturing order {order} was created."
                            }
                        } else {
                            p { class: "mfg-muted",
                                "Recommendation is now {done.status} at version {done.version}. No manufacturing order was created."
                            }
                        }
                        button {
                            class: "mfg-btn mfg-btn-ghost",
                            type: "button",
                            onclick: move |_| reload.call(()),
                            "Reload record"
                        }
                    }
                } else {
                    div { class: "mfg-actions", role: "group", aria_label: "Recommendation review",
                        button {
                            class: "mfg-btn",
                            type: "button",
                            disabled: any_busy,
                            onclick: move |_| {
                                let mut problem_signal = problem_signal;
                                let mut key_signal = key_signal;
                                let mut intent_signal = intent_signal;
                                if !reason_ok(&reason_signal.read()) {
                                    problem_signal.set(Some(
                                        "Give a review reason of at least 3 characters.".to_owned(),
                                    ));
                                    return;
                                }
                                problem_signal.set(None);
                                let prior = intent_signal.read().clone();
                                let reason = reason_signal.read().trim().to_owned();
                                let wanted = RecIntent {
                                    id: approve_id.clone(),
                                    action: "approve".to_owned(),
                                    version: approve_version,
                                    reason,
                                };
                                let held_key = key_signal.read().clone();
                                let decision = hold_decision(
                                    &prior,
                                    &wanted,
                                    &held_key,
                                    live_uncertain(uncertain, rec_done.pending()),
                                );
                                let reuse = decision == HoldDecision::Reuse;
                                match decision {
                                    HoldDecision::Blocked => {
                                        problem_signal.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                        return;
                                    }
                                    HoldDecision::Fresh => match mint() {
                                        Some(fresh) => key_signal.set(fresh),
                                        None => {
                                            problem_signal.set(Some(NONCE_TEXT.to_owned()));
                                            return;
                                        }
                                    },
                                    HoldDecision::Reuse => {}
                                }
                                intent_signal.set(Some(wanted));
                                if reuse {
                                    restart.call(());
                                }
                            },
                            "{rec_action_label(\"approve\")}"
                        }
                        button {
                            class: "mfg-btn mfg-btn-ghost",
                            type: "button",
                            disabled: any_busy,
                            onclick: move |_| {
                                let mut problem_signal = problem_signal;
                                let mut key_signal = key_signal;
                                let mut intent_signal = intent_signal;
                                if !reason_ok(&reason_signal.read()) {
                                    problem_signal.set(Some(
                                        "Give a review reason of at least 3 characters.".to_owned(),
                                    ));
                                    return;
                                }
                                problem_signal.set(None);
                                let prior = intent_signal.read().clone();
                                let reason = reason_signal.read().trim().to_owned();
                                let wanted = RecIntent {
                                    id: reject_id.clone(),
                                    action: "reject".to_owned(),
                                    version: reject_version,
                                    reason,
                                };
                                let held_key = key_signal.read().clone();
                                let decision = hold_decision(
                                    &prior,
                                    &wanted,
                                    &held_key,
                                    live_uncertain(uncertain, rec_done.pending()),
                                );
                                let reuse = decision == HoldDecision::Reuse;
                                match decision {
                                    HoldDecision::Blocked => {
                                        problem_signal.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                        return;
                                    }
                                    HoldDecision::Fresh => match mint() {
                                        Some(fresh) => key_signal.set(fresh),
                                        None => {
                                            problem_signal.set(Some(NONCE_TEXT.to_owned()));
                                            return;
                                        }
                                    },
                                    HoldDecision::Reuse => {}
                                }
                                intent_signal.set(Some(wanted));
                                if reuse {
                                    restart.call(());
                                }
                            },
                            "{rec_action_label(\"reject\")}"
                        }
                    }
                }
            }
        }
        if let Some(note) = rec_review_note(&access, &rec.state) {
            p { class: "mfg-muted", "{note}" }
        }
    }
}

#[allow(non_snake_case)]
pub fn SpecList(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_specs().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let record = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let want = picked.read().clone();
                let out = match want.clone() {
                    Some(id) => p.get_spec(&id).await,
                    None => Ok(None),
                };
                if !pick_stale(&live_port, &p, &picked, &want) {
                    break out;
                }
            }
        }
    });
    let detail = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let want = picked.read().clone();
                let out = match want.clone() {
                    Some(id) => Some(p.spec_detail(&id).await),
                    None => None,
                };
                if !pick_stale(&live_port, &p, &picked, &want) {
                    break out;
                }
            }
        }
    });
    let mut review_reason = use_signal(|| String::new());
    let mut review_intent = use_signal(|| None::<ReviewIntent>);
    let mut review_key = use_signal(|| String::new());
    let mut review_problem = use_signal(|| None::<String>);
    let review_done = use_resource(move || {
        async move {
            let cur = review_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live_port.read().clone();
                    let key = review_key.read().clone();
                    Some(
                        p.review_spec(
                            &intent.id,
                            &intent.action,
                            intent.version,
                            &intent.reason,
                            &key,
                        )
                        .await,
                    )
                }
                None => None,
            }
        }
    });
    let mut form_open = use_signal(|| false);
    let mut f_name = use_signal(|| String::new());
    let mut f_mode = use_signal(|| "bom".to_owned());
    let mut f_output = use_signal(|| String::new());
    let mut f_batch = use_signal(|| String::new());
    let mut f_yield = use_signal(|| String::new());
    let mut f_line_product = use_signal(|| String::new());
    let mut f_line_qty = use_signal(|| String::new());
    let mut f_line_group = use_signal(|| String::new());
    let mut f_op_resource = use_signal(|| String::new());
    let mut f_op_name = use_signal(|| String::new());
    let mut f_op_setup = use_signal(|| String::new());
    let mut f_op_run = use_signal(|| String::new());
    let mut f_extra_lines = use_signal(|| String::new());
    let mut f_extra_ops = use_signal(|| String::new());
    let mut create_intent = use_signal(|| None::<CreateSpec>);
    let mut create_key = use_signal(|| String::new());
    let mut create_problem = use_signal(|| None::<String>);
    let create_done = use_resource(move || {
        async move {
            let cur = create_intent.read().clone();
            match cur {
                Some(draft) => {
                    let p = live_port.read().clone();
                    let key = create_key.read().clone();
                    Some(p.create_spec(&draft, &key).await)
                }
                None => None,
            }
        }
    });
    let scope_pending = port_stale(&live_port, &port);
    let held_uncertain = scope_pending && {
        let review_now = review_intent.read().clone();
        let review_got = review_done.read();
        let review_settled = match ((*review_got).as_ref(), &review_now) {
            (Some(Some(Ok(done))), Some(intent))
                if done.id == intent.id
                    && intent.version.checked_add(1) == Some(done.version)
                    && done.status
                        == match intent.action.as_str() {
                            "approve" => "approved",
                            "reject" => "rejected",
                            "retire" => "retired",
                            _ => "",
                        } =>
            {
                true
            }
            (Some(Some(Err(error))), _) => !ambiguous(error),
            _ => false,
        };
        let create_held = create_intent.read().is_some();
        let create_got = create_done.read();
        let create_settled = match (*create_got).as_ref() {
            Some(Some(Ok(done))) => done.status == "draft" && done.version == 1,
            Some(Some(Err(error))) => !ambiguous(error),
            _ => false,
        };
        held_scope_uncertain(
            review_now.is_some(),
            !review_key.read().is_empty(),
            review_done.pending(),
            review_settled,
        ) || held_scope_uncertain(
            create_held,
            !create_key.read().is_empty(),
            create_done.pending(),
            create_settled,
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live_port.set(port.clone());
        clear(list);
        clear(record);
        clear(detail);
        clear(review_done);
        clear(create_done);
        picked.set(None);
        review_reason.set(String::new());
        review_intent.set(None);
        review_key.set(String::new());
        review_problem.set(None);
        create_intent.set(None);
        create_key.set(String::new());
        create_problem.set(None);
        form_open.set(false);
        f_name.set(String::new());
        f_mode.set("bom".to_owned());
        f_output.set(String::new());
        f_batch.set(String::new());
        f_yield.set(String::new());
        f_line_product.set(String::new());
        f_line_qty.set(String::new());
        f_line_group.set(String::new());
        f_op_resource.set(String::new());
        f_op_name.set(String::new());
        f_op_setup.set(String::new());
        f_op_run.set(String::new());
        f_extra_lines.set(String::new());
        f_extra_ops.set(String::new());
    }
    let got = list.read();
    let (rows, list_error, list_access) =
        match view(if scope_changed { None } else { (*got).as_ref() }) {
            View::Ready(page) => (spec_rows(page), None, page.access.clone()),
            View::Fail(error) => (Vec::new(), Some(error.clone()), Access::none()),
            View::Wait => (Vec::new(), None, Access::none()),
        };
    let waiting = scope_changed || (*got).is_none();
    let want = if scope_changed {
        None
    } else {
        picked.read().clone()
    };
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut d = detail;
        d.restart();
    });
    let mut current = use_signal(|| None::<Spec>);
    if scope_changed {
        current.set(None);
    }
    use_effect(move || {
        let want = picked.read().clone();
        let next = match (*record.read()).as_ref() {
            Some(Ok(Some(spec))) if want.as_ref() == Some(&spec.id) => Some(spec.clone()),
            _ => None,
        };
        current.set(next);
    });
    let got_review = review_done.read();
    let review_intent_now = review_intent.read().clone();
    let review_mine = review_intent_now
        .as_ref()
        .zip(want.as_ref())
        .is_some_and(|(intent, selected)| intent.id == *selected);
    let (review_receipt, review_error) = if review_mine {
        match (*got_review).as_ref() {
            Some(Some(Ok(done)))
                if review_intent_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status
                            == match intent.action.as_str() {
                                "approve" => "approved",
                                "reject" => "rejected",
                                "retire" => "retired",
                                _ => "",
                            }
                }) =>
            {
                (Some(done.clone()), None)
            }
            Some(Some(Ok(_))) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "specification command result does not match the submitted change".to_owned(),
                )),
            ),
            Some(Some(Err(error))) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let review_busy = review_intent.read().is_some() && (*got_review).is_none();
    let review_uncertain = review_busy || review_error.as_ref().is_some_and(ambiguous);
    let got_create = create_done.read();
    let (create_receipt, create_error) =
        match ((*got_create).as_ref(), create_intent.read().clone()) {
            (Some(Some(Ok(done))), Some(_))
                if done.status == "draft" && done.version == 1 =>
            {
                (Some(done.clone()), None)
            }
            (Some(Some(Ok(_))), Some(_)) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "specification command result does not match the submitted change".to_owned(),
                )),
            ),
            (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let create_busy = create_intent.read().is_some() && (*got_create).is_none();
    let create_uncertain = create_busy || create_error.as_ref().is_some_and(ambiguous);
    let created_id = create_receipt.as_ref().map(|done| done.id.clone()).unwrap_or_default();
    let reason_now = review_reason.read().clone();
    let review_problem_now = review_problem.read().clone();
    let create_problem_now = create_problem.read().clone();
    let form_now = form_open.read().clone();
    let name_now = f_name.read().clone();
    let mode_now = f_mode.read().clone();
    let output_now = f_output.read().clone();
    let batch_now = f_batch.read().clone();
    let yield_now = f_yield.read().clone();
    let line_product_now = f_line_product.read().clone();
    let line_qty_now = f_line_qty.read().clone();
    let line_group_now = f_line_group.read().clone();
    let op_resource_now = f_op_resource.read().clone();
    let op_name_now = f_op_name.read().clone();
    let op_setup_now = f_op_setup.read().clone();
    let op_run_now = f_op_run.read().clone();
    let extra_lines_now = f_extra_lines.read().clone();
    let extra_ops_now = f_extra_ops.read().clone();
    let got_detail = detail.read();
    let retry_review = Callback::new(move |_: ()| {
        review_problem.set(None);
        let mut r = review_done;
        r.restart();
        let mut d = record;
        d.restart();
        let mut l = list;
        l.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        create_problem.set(None);
        let mut r = create_done;
        r.restart();
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Specifications", &holding_slug)}
            section { class: "mfg-card", aria_label: "Specifications",
                h2 { class: "mfg-h2", "Specifications" }
                if let Some(note) = create_note(&list_access, "specifications") {
                    p { class: "mfg-muted", "{note}" }
                }
                if list_access.can_write() {
                div { class: "mfg-actions",
                    button {
                        class: "mfg-btn",
                        type: "button",
                        onclick: move |_| {
                            if !create_uncertain {
                                create_intent.set(None);
                                match mint() {
                                    Some(fresh) => {
                                        create_key.set(fresh);
                                        create_problem.set(None);
                                    }
                                    None => {
                                        create_key.set(String::new());
                                        create_problem.set(Some(NONCE_TEXT.to_owned()));
                                    }
                                }
                            }
                            form_open.set(true);
                        },
                        "New specification"
                    }
                }
                }
                if waiting {
                    p { class: "mfg-muted", { "Loading…" } }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "mfg-empty",
                        p { class: "mfg-empty-title", "No specifications yet" }
                        p { class: "mfg-muted", "New specifications will appear here as soon as they arrive." }
                    }
                }
                div { class: "mfg-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "mfg-row mfg-row-active" } else { "mfg-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "mfg-row-title", "{row.title}" }
                                span { class: "mfg-row-sub", "{row.sub}" }
                            }
                            span { class: "mfg-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "mfg-card", aria_label: "Specification record",
                    h2 { class: "mfg-h2", "Specification {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Fail(error) if !record.pending() => fail_block(error, retry_record),
                        View::Fail(_) => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Ready(Some(spec)) if spec.id == *id => rsx! {
                            {spec_detail(spec)}
                            match (*got_detail).as_ref() {
                                Some(Some(Ok(detail))) if detail.specification_id == spec.id => spec_composition(detail),
                                Some(Some(Err(_))) | Some(Some(Ok(_))) => spec_composition_note(),
                                _ => rsx! { p { class: "mfg-muted", "Loading composition…" } },
                            }
                            if let Some(note) = spec_review_note(&list_access, &spec.state) {
                                p { class: "mfg-muted", "{note}" }
                            }
                            if !review_actions(&spec.state).is_empty() && review_access_ok(&list_access) {
                                div { class: "mfg-review",
                                    label { class: "mfg-label", for: "mfg-review-reason",
                                        "Review reason"
                                        input {
                                            id: "mfg-review-reason",
                                            class: "mfg-input",
                                            disabled: review_busy || review_uncertain,
                                            value: "{reason_now}",
                                            oninput: move |event| review_reason.set(event.value()),
                                        }
                                    }
                                    p { class: "mfg-muted",
                                        "Reviewing version {spec.version}. Approval and rejection must come from someone other than the creator."
                                    }
                                    if let Some(message) = &review_problem_now {
                                        p { class: "mfg-error", role: "alert", "{message}" }
                                    }
                                    if let Some(error) = &review_error {
                                        {fail_block(error, retry_review)}
                                    }
                                        if can_discard(review_error.as_ref(), review_busy) {
                                            {discard_block(Callback::new(move |_: ()| {
                                                clear_hold(review_intent, review_key, review_problem);
                                                let mut r = review_done;
                                                r.restart();
                                            }))}
                                        }
                                    if let Some(done) = &review_receipt {
                                        div { class: "mfg-done", role: "status",
                                            p { class: "mfg-empty-title", "Review recorded" }
                                            p { class: "mfg-muted",
                                                "Specification is now {done.status} at version {done.version}."
                                            }
                                            button {
                                                class: "mfg-btn mfg-btn-ghost",
                                                type: "button",
                                                onclick: move |_| {
                                                    review_intent.set(None);
                                                    review_key.set(String::new());
                                                    review_reason.set(String::new());
                                                    review_problem.set(None);
                                                    let mut r = review_done;
                                                    r.restart();
                                                    let mut d = record;
                                                    d.restart();
                                                    let mut l = list;
                                                    l.restart();
                                                },
                                                "Reload record"
                                            }
                                        }
                                    } else {
                                        div { class: "mfg-actions", role: "group", aria_label: "Specification review",
                                            for act in review_actions(&spec.state) {
                                                button {
                                                    key: "{act}",
                                                    type: "button",
                                                    class: if act == "approve" { "mfg-btn" } else { "mfg-btn mfg-btn-ghost" },
                                                    disabled: review_busy,
                                                    onclick: move |_| {
                                                        let Some(current) = current.read().clone() else {
                                                            return;
                                                        };
                                                        let picked_now = picked.read().clone();
                                                        if picked_now.as_ref() != Some(&current.id) {
                                                            return;
                                                        }
                                                        if !reason_ok(&review_reason.read()) {
                                                            review_problem.set(Some(
                                                                "Give a review reason of at least 3 characters.".to_owned(),
                                                            ));
                                                            return;
                                                        }
                                                        review_problem.set(None);
                                                        let prior = review_intent.read().clone();
                                                        let reason = review_reason.read().trim().to_owned();
                                                        let wanted = ReviewIntent {
                                                            id: current.id.clone(),
                                                            action: act.to_owned(),
                                                            version: current.version,
                                                            reason,
                                                        };
                                                        let held_key = review_key.read().clone();
                                                        let decision =
                                                            hold_decision(&prior, &wanted, &held_key, live_uncertain(review_uncertain, review_done.pending()));
                                                        let reuse = decision == HoldDecision::Reuse;
                                                        match decision {
                                                            HoldDecision::Blocked => {
                                                                review_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                                return;
                                                            }
                                                            HoldDecision::Fresh => match mint() {
                                                                Some(fresh) => review_key.set(fresh),
                                                                None => {
                                                                    review_problem.set(Some(NONCE_TEXT.to_owned()));
                                                                    return;
                                                                }
                                                            },
                                                            HoldDecision::Reuse => {}
                                                        }
                                                        review_intent.set(Some(wanted));
                                                        if reuse {
                                                            let mut r = review_done;
                                                            r.restart();
                                                        }
                                                    },
                                                    "{action_label(act)}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Ready(None) => not_found("Specification not found"),
                    }
                }
            }
            if form_now {
                button {
                    class: "mfg-scrim",
                    type: "button",
                    aria_label: "Close new specification",
                    onclick: move |_| {
                        form_open.set(false);
                        create_problem.set(None);
                    },
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            form_open.set(false);
                            create_problem.set(None);
                        }
                    },
                }
                section { class: "mfg-drawer", role: "dialog", aria_modal: "true", aria_label: "New specification",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            form_open.set(false);
                            create_problem.set(None);
                        }
                    },
                    div { class: "mfg-drawer-head",
                        h2 { class: "mfg-h2", "New specification" }
                        button {
                            class: "mfg-btn mfg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                form_open.set(false);
                                create_problem.set(None);
                            },
                            "Close"
                        }
                    }
                    p { class: "mfg-muted", "Creates a draft specification. Saving works only with write access, and approval needs a different reviewer." }
                    label { class: "mfg-label", for: "mfg-name",
                        "Name"
                        input {
                            id: "mfg-name",
                            class: "mfg-input",
                            autofocus: true,
                            disabled: create_busy || create_uncertain,
                            value: "{name_now}",
                            oninput: move |event| f_name.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-mode",
                        "Mode"
                        select {
                            id: "mfg-mode",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{mode_now}",
                            onchange: move |event| f_mode.set(event.value()),
                            option { value: "bom", "BOM" }
                            option { value: "formula", "Formula" }
                        }
                    }
                    label { class: "mfg-label", for: "mfg-output",
                        "Output product id"
                        input {
                            id: "mfg-output",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{output_now}",
                            oninput: move |event| f_output.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-batch",
                        "Batch quantity"
                        input {
                            id: "mfg-batch",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{batch_now}",
                            oninput: move |event| f_batch.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-yield",
                        "Expected yield (basis points)"
                        input {
                            id: "mfg-yield",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{yield_now}",
                            oninput: move |event| f_yield.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-line-product",
                        "Material product id"
                        input {
                            id: "mfg-line-product",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{line_product_now}",
                            oninput: move |event| f_line_product.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-line-qty",
                        "Material quantity per batch"
                        input {
                            id: "mfg-line-qty",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{line_qty_now}",
                            oninput: move |event| f_line_qty.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-line-group",
                        "Substitution group (optional)"
                        input {
                            id: "mfg-line-group",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{line_group_now}",
                            oninput: move |event| f_line_group.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-extra-lines",
                        "Additional material lines (one per row: product id, quantity, group)"
                        textarea {
                            id: "mfg-extra-lines",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            rows: "3",
                            value: "{extra_lines_now}",
                            oninput: move |event| f_extra_lines.set(event.value()),
                        }
                    }
                    p { class: "mfg-muted", "Optional routing operation — fill every field or leave them all empty." }
                    label { class: "mfg-label", for: "mfg-op-resource",
                        "Operation resource id"
                        input {
                            id: "mfg-op-resource",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{op_resource_now}",
                            oninput: move |event| f_op_resource.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-op-name",
                        "Operation name"
                        input {
                            id: "mfg-op-name",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{op_name_now}",
                            oninput: move |event| f_op_name.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-op-setup",
                        "Setup minutes"
                        input {
                            id: "mfg-op-setup",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{op_setup_now}",
                            oninput: move |event| f_op_setup.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-op-run",
                        "Run minutes per batch"
                        input {
                            id: "mfg-op-run",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            value: "{op_run_now}",
                            oninput: move |event| f_op_run.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-extra-ops",
                        "Additional routing operations (one per row: resource id, setup, run, name)"
                        textarea {
                            id: "mfg-extra-ops",
                            class: "mfg-input",
                            disabled: create_busy || create_uncertain,
                            rows: "3",
                            value: "{extra_ops_now}",
                            oninput: move |event| f_extra_ops.set(event.value()),
                        }
                    }
                    if let Some(message) = &create_problem_now {
                        p { class: "mfg-error", role: "alert", "{message}" }
                    }
                    if let Some(error) = &create_error {
                        {fail_block(error, retry_create)}
                    }
                        if can_discard(create_error.as_ref(), create_busy) {
                            {discard_block(Callback::new(move |_: ()| {
                                clear_hold(create_intent, create_key, create_problem);
                                let mut r = create_done;
                                r.restart();
                            }))}
                        }
                    if let Some(done) = &create_receipt {
                        div { class: "mfg-done", role: "status",
                            p { class: "mfg-empty-title", "Specification created" }
                            p { class: "mfg-muted",
                                "Draft {done.id} is version {done.version} and {done.status}. Independent review can approve it next."
                            }
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    onclick: move |_| {
                                        if !created_id.is_empty() {
                                            picked.set(Some(created_id.clone()));
                                        }
                                        form_open.set(false);
                                        create_intent.set(None);
                                        create_key.set(String::new());
                                        create_problem.set(None);
                                        let mut r = create_done;
                                        r.restart();
                                        let mut l = list;
                                        l.restart();
                                        let mut d = record;
                                        d.restart();
                                    },
                                    "View specification"
                                }
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        create_intent.set(None);
                                        match mint() {
                                            Some(fresh) => {
                                                create_key.set(fresh);
                                                create_problem.set(None);
                                            }
                                            None => {
                                                create_key.set(String::new());
                                                create_problem.set(Some(NONCE_TEXT.to_owned()));
                                            }
                                        }
                                        let mut r = create_done;
                                        r.restart();
                                    },
                                    "Create another"
                                }
                            }
                        }
                    } else {
                        button {
                            class: "mfg-btn",
                            type: "button",
                            disabled: create_busy,
                            onclick: move |_| {
                                let v_name = f_name.read().clone();
                                let v_mode = f_mode.read().clone();
                                let v_output = f_output.read().clone();
                                let v_batch = f_batch.read().clone();
                                let v_yield = f_yield.read().clone();
                                let v_line_product = f_line_product.read().clone();
                                let v_line_qty = f_line_qty.read().clone();
                                let v_line_group = f_line_group.read().clone();
                                let v_op_resource = f_op_resource.read().clone();
                                let v_op_name = f_op_name.read().clone();
                                let v_op_setup = f_op_setup.read().clone();
                                let v_op_run = f_op_run.read().clone();
                                let v_extra_lines = f_extra_lines.read().clone();
                                let v_extra_ops = f_extra_ops.read().clone();
                                match draft_spec_full(
                                    &v_name,
                                    &v_mode,
                                    &v_output,
                                    &v_batch,
                                    &v_yield,
                                    &v_line_product,
                                    &v_line_qty,
                                    &v_line_group,
                                    &v_extra_lines,
                                    &v_op_resource,
                                    &v_op_name,
                                    &v_op_setup,
                                    &v_op_run,
                                    &v_extra_ops,
                                ) {
                                    Ok(draft) => {
                                        let prior = create_intent.read().clone();
                                        let held_key = create_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &draft, &held_key, live_uncertain(create_uncertain, create_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                create_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => create_key.set(fresh),
                                                None => {
                                                    create_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        create_intent.set(Some(draft));
                                        if reuse {
                                            let mut r = create_done;
                                            r.restart();
                                        }
                                    }
                                    Err(message) => create_problem.set(Some(message)),
                                }
                            },
                            "Create draft specification"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SpecRecord(
    port: Arc<dyn ManufacturingPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut live = use_signal(|| (port.clone(), id.clone()));
    let access = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let out = p.access().await;
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let access_gate = access;
    let record = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let got_access = (*access_gate.read()).clone();
                let out = if want.is_empty() {
                    Ok(None)
                } else if matches!(got_access.as_ref(), Some(Ok(found)) if found.read) {
                    if pair_stale(&live, &p, &want) {
                        continue;
                    }
                    p.get_spec(&want).await
                } else {
                    Ok(None)
                };
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let detail = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let got_access = (*access_gate.read()).clone();
                let out = if want.is_empty() {
                    Err(ManufacturingError::Invalid(
                        "specification id is required".to_owned(),
                    ))
                } else if matches!(got_access.as_ref(), Some(Ok(found)) if found.read) {
                    if pair_stale(&live, &p, &want) {
                        continue;
                    }
                    p.spec_detail(&want).await
                } else {
                    Err(ManufacturingError::Invalid(
                        "specification detail is unavailable here".to_owned(),
                    ))
                };
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let mut review_reason = use_signal(|| String::new());
    let mut review_intent = use_signal(|| None::<ReviewIntent>);
    let mut review_key = use_signal(|| String::new());
    let mut review_problem = use_signal(|| None::<String>);
    let review_done = use_resource(move || {
        async move {
            let cur = review_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live.read().clone().0;
                    let key = review_key.read().clone();
                    Some(
                        p.review_spec(
                            &intent.id,
                            &intent.action,
                            intent.version,
                            &intent.reason,
                            &key,
                        )
                        .await,
                    )
                }
                None => None,
            }
        }
    });
    let scope_pending = pair_stale(&live, &port, &id);
    let held_uncertain = scope_pending && {
        let now = review_intent.read().clone();
        held_scope_uncertain(
            now.is_some(),
            !review_key.read().is_empty(),
            review_done.pending(),
            held_settled(&*review_done.read(), |done| {
                now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status
                            == match intent.action.as_str() {
                                "approve" => "approved",
                                "reject" => "rejected",
                                "retire" => "retired",
                                _ => "",
                            }
                })
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live.set((port.clone(), id.clone()));
        clear(record);
        clear(detail);
        clear(access);
        clear(review_done);
        review_reason.set(String::new());
        review_intent.set(None);
        review_key.set(String::new());
        review_problem.set(None);
    }
    let got = record.read();
    let got_detail = detail.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut d = detail;
        d.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut d = detail;
        d.restart();
    });
    let mut current = use_signal(|| None::<Spec>);
    if scope_changed {
        current.set(None);
    }
    use_effect(move || {
        let want = live.read().clone().1;
        let next = match (*record.read()).as_ref() {
            Some(Ok(Some(spec))) if spec.id == want => Some(spec.clone()),
            _ => None,
        };
        current.set(next);
    });
    let got_review = review_done.read();
    let (review_receipt, review_error) = match ((*got_review).as_ref(), review_intent.read().clone())
    {
        (Some(Some(Ok(done))), Some(intent))
            if done.id == intent.id
                && intent.version.checked_add(1) == Some(done.version)
                && done.status
                    == match intent.action.as_str() {
                        "approve" => "approved",
                        "reject" => "rejected",
                        "retire" => "retired",
                        _ => "",
                    } =>
        {
            (Some(done.clone()), None)
        }
        (Some(Some(Ok(_))), Some(_)) => (
            None,
            Some(ManufacturingError::Unavailable(
                "specification command result does not match the submitted change".to_owned(),
            )),
        ),
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let review_busy = review_intent.read().is_some() && (*got_review).is_none();
    let review_uncertain = review_busy || review_error.as_ref().is_some_and(ambiguous);
    let reason_now = review_reason.read().clone();
    let review_problem_now = review_problem.read().clone();
    let retry_review = Callback::new(move |_: ()| {
        review_problem.set(None);
        let mut r = review_done;
        r.restart();
        let mut d = record;
        d.restart();
    });
    let got_access = access.read();
    let access_now = match (*got_access).as_ref() {
        Some(Ok(access)) => access.clone(),
        _ => Access::none(),
    };
    let access_pending = access.pending();
    let access_error = if access_pending {
        None
    } else {
        access_failure((*got_access).as_ref())
    };
    let retry_access = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut d = detail;
        d.restart();
        let mut a = access;
        a.restart();
    });
    let spec_matched = !scope_changed
        && matches!((*got).as_ref(), Some(Ok(Some(spec))) if spec.id == id);
    let data_visible = spec_matched
        && !access_pending
        && matches!((*got_access).as_ref(), Some(Ok(found)) if found.read);
    let access_read = matches!((*got_access).as_ref(), Some(Ok(found)) if found.read);
    let access_denied = matches!((*got_access).as_ref(), Some(Ok(found)) if !found.read);
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Specification", &holding_slug)}
            section { class: "mfg-card", aria_label: "Specification record",
                match view(if scope_changed { None } else { (*got).as_ref() }) {
                    View::Wait => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(spec)) if data_visible => rsx! {
                        {spec_detail(spec)}
                        match view((*got_detail).as_ref()) {
                            View::Ready(detail) if detail.specification_id == spec.id => spec_composition(detail),
                            View::Fail(error) if spec_detail_denied(error) && !detail.pending() => fail_block(error, retry_detail),
                            View::Ready(_) | View::Fail(_) => spec_composition_note(),
                            View::Wait => rsx! { p { class: "mfg-muted", "Loading composition…" } },
                        }
                        if let Some(note) = spec_review_note(&access_now, &spec.state) {
                            p { class: "mfg-muted", "{note}" }
                        }
                        if !review_actions(&spec.state).is_empty() && review_access_ok(&access_now) {
                            div { class: "mfg-review",
                                label { class: "mfg-label", for: "mfg-record-reason",
                                    "Review reason"
                                    input {
                                        id: "mfg-record-reason",
                                        class: "mfg-input",
                                        disabled: review_busy || review_uncertain,
                                        value: "{reason_now}",
                                        oninput: move |event| review_reason.set(event.value()),
                                    }
                                }
                                p { class: "mfg-muted",
                                    "Reviewing version {spec.version}. Approval and rejection must come from someone other than the creator."
                                }
                                if let Some(message) = &review_problem_now {
                                    p { class: "mfg-error", role: "alert", "{message}" }
                                }
                                if let Some(error) = &review_error {
                                    {fail_block(error, retry_review)}
                                }
                                    if can_discard(review_error.as_ref(), review_busy) {
                                        {discard_block(Callback::new(move |_: ()| {
                                            clear_hold(review_intent, review_key, review_problem);
                                            let mut r = review_done;
                                            r.restart();
                                        }))}
                                    }
                                if let Some(done) = &review_receipt {
                                    div { class: "mfg-done", role: "status",
                                        p { class: "mfg-empty-title", "Review recorded" }
                                        p { class: "mfg-muted",
                                            "Specification is now {done.status} at version {done.version}."
                                        }
                                        button {
                                            class: "mfg-btn mfg-btn-ghost",
                                            type: "button",
                                            onclick: move |_| {
                                                review_intent.set(None);
                                                review_key.set(String::new());
                                                review_reason.set(String::new());
                                                review_problem.set(None);
                                                let mut r = review_done;
                                                r.restart();
                                                let mut d = record;
                                                d.restart();
                                            },
                                            "Reload record"
                                        }
                                    }
                                } else {
                                    div { class: "mfg-actions", role: "group", aria_label: "Specification review",
                                        for act in review_actions(&spec.state) {
                                            button {
                                                key: "{act}",
                                                type: "button",
                                                class: if act == "approve" { "mfg-btn" } else { "mfg-btn mfg-btn-ghost" },
                                                disabled: review_busy,
                                                onclick: move |_| {
                                                    let Some(current) = current.read().clone() else {
                                                        return;
                                                    };
                                                    let live_now = live.read().clone();
                                                    if live_now.1 != current.id {
                                                        return;
                                                    }
                                                    if !reason_ok(&review_reason.read()) {
                                                        review_problem.set(Some(
                                                            "Give a review reason of at least 3 characters.".to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                    review_problem.set(None);
                                                    let prior = review_intent.read().clone();
                                                    let reason = review_reason.read().trim().to_owned();
                                                    let wanted = ReviewIntent {
                                                        id: current.id.clone(),
                                                        action: act.to_owned(),
                                                        version: current.version,
                                                        reason,
                                                    };
                                                    let held_key = review_key.read().clone();
                                                    let decision =
                                                        hold_decision(&prior, &wanted, &held_key, live_uncertain(review_uncertain, review_done.pending()));
                                                    let reuse = decision == HoldDecision::Reuse;
                                                    match decision {
                                                        HoldDecision::Blocked => {
                                                            review_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                            return;
                                                        }
                                                        HoldDecision::Fresh => match mint() {
                                                            Some(fresh) => review_key.set(fresh),
                                                            None => {
                                                                review_problem.set(Some(NONCE_TEXT.to_owned()));
                                                                return;
                                                            }
                                                        },
                                                        HoldDecision::Reuse => {}
                                                    }
                                                    review_intent.set(Some(wanted));
                                                    if reuse {
                                                        let mut r = review_done;
                                                        r.restart();
                                                    }
                                                },
                                                "{action_label(act)}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                    View::Ready(Some(_)) if spec_matched && !access_pending => rsx! {},
                    View::Ready(Some(_)) => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Ready(None) if access_pending => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Ready(None) if access_error.is_some() => rsx! {},
                    View::Ready(None) if access_denied => rsx! {
                        p { class: "mfg-error", role: "alert", "This record is unavailable in your current work scope." }
                    },
                    View::Ready(None) if access_read => not_found("Specification not found"),
                    View::Ready(None) => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                }
            }
            if let Some(error) = &access_error {
                { fail_block(error, retry_access) }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SpecRecordSection(
    port: Arc<dyn ManufacturingPort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if spec_record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "mfg-root",
                style { "{CSS}" }
                {head("Specification", &holding_slug)}
                section { class: "mfg-card", aria_label: "Specification record",
                    {not_found("Specification not found")}
                }
            }
        }
    } else {
        SpecRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn OrderPanel(
    port: Arc<dyn ManufacturingPort>,
    initial: Option<String>,
    track: Option<String>,
    lookup: bool,
    fallback: Access,
) -> Element {
    let mut o_lookup = use_signal(|| {
        initial.clone().or_else(|| track.clone()).unwrap_or_default()
    });
    let mut o_order = use_signal(|| initial.clone().or_else(|| track.clone()));
    let mut live_port = use_signal(|| port.clone());
    let mut nav_initial = use_signal(|| initial.clone());
    let mut nav_track = use_signal(|| track.clone());
    let o_events = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let want = o_order.read().clone();
                let out = match want.clone() {
                    Some(id) => Some(p.list_order_events(&id).await),
                    None => None,
                };
                if !pick_stale(&live_port, &p, &o_order, &want) {
                    break out;
                }
            }
        }
    });
    let o_tracking = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let want = o_order.read().clone();
                let out = match want.clone() {
                    Some(id) => match p.get_order(&id).await.ok().flatten() {
                    Some(order) => {
                        let products = p
                            .initial_view(&InitialSelection {
                                warehouse_id: None,
                                product_id: None,
                                count_date: None,
                            })
                            .await
                            .ok()
                            .map(|view| view.products);
                        let output_id = p
                            .get_spec(&order.specification_id)
                            .await
                            .ok()
                            .flatten()
                            .map(|spec| spec.output_product_id);
                        let detail = p.spec_detail(&order.specification_id).await.ok();
                        let lines = detail.as_ref().map(|detail| {
                            detail
                                .lines
                                .iter()
                                .map(|line| line.product_id.clone())
                                .collect::<Vec<String>>()
                        });
                        let operations =
                            detail.map(|detail| detail.operations).unwrap_or_default();
                        Some((id, output_id, lines, products, operations))
                    }
                    None => None,
                    },
                    None => None,
                };
                if !pick_stale(&live_port, &p, &o_order, &want) {
                    break out;
                }
            }
        }
    });
    let mut o_reason = use_signal(|| String::new());
    let mut o_intent = use_signal(|| None::<OrderCancelIntent>);
    let mut o_key = use_signal(|| String::new());
    let mut o_problem = use_signal(|| None::<String>);
    let mut o_c_problem = use_signal(|| None::<String>);
    let o_cancel_done = use_resource(move || {
        async move {
            let cur = o_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live_port.read().clone();
                    let key = o_key.read().clone();
                    Some(
                        p.cancel_order(&intent.id, intent.version, &intent.reason, &key)
                            .await,
                    )
                }
                None => None,
            }
        }
    });
    let mut o_s_reason = use_signal(|| String::new());
    let mut o_s_intent = use_signal(|| None::<OrderScrapIntent>);
    let mut o_s_key = use_signal(|| String::new());
    let mut o_s_problem = use_signal(|| None::<String>);
    let o_scrap_done = use_resource(move || {
        async move {
            let cur = o_s_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live_port.read().clone();
                    let key = o_s_key.read().clone();
                    Some(
                        p.scrap_order(&intent.id, intent.version, &intent.reason, &key)
                            .await,
                    )
                }
                None => None,
            }
        }
    });
    let mut x_intent = use_signal(|| None::<ExecIntent>);
    let mut x_key = use_signal(|| String::new());
    let mut x_problem = use_signal(|| None::<String>);
    let mut x_r_reserve = use_signal(|| String::new());
    let mut x_r_issue = use_signal(|| String::new());
    let mut x_r_report = use_signal(|| String::new());
    let mut x_r_pass = use_signal(|| String::new());
    let mut x_r_fail = use_signal(|| String::new());
    let mut x_r_rework = use_signal(|| String::new());
    let mut x_r_complete = use_signal(|| String::new());
    let mut x_minutes = use_signal(|| "60".to_owned());
    let mut x_output = use_signal(|| String::new());
    let mut x_scrap = use_signal(|| "0".to_owned());
    let mut x_labor = use_signal(|| "0".to_owned());
    let mut x_overhead = use_signal(|| "0".to_owned());
    let mut x_op_id = use_signal(|| String::new());
    use_effect(move || {
        let _selected = o_order.read().clone();
        x_op_id.set(String::new());
    });
    let mut x_op_labor = use_signal(|| "0".to_owned());
    let mut x_op_machine = use_signal(|| "0".to_owned());
    let mut x_issue_allocs = use_signal(|| String::new());
    let mut x_pass_allocs = use_signal(|| String::new());
    let mut x_ev_report = use_signal(|| String::new());
    let mut x_ev_pass = use_signal(|| String::new());
    let mut x_ev_fail = use_signal(|| String::new());
    let mut x_ev_rework = use_signal(|| String::new());
    let x_done = use_resource(move || {
        async move {
            let cur = x_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live_port.read().clone();
                    let key = x_key.read().clone();
                    let done = match &intent.kind {
                        ExecKind::Reserve { expires_at } => {
                            p.reserve_order(
                                &intent.id,
                                intent.version,
                                *expires_at,
                                &intent.reason,
                                None,
                                &key,
                            )
                            .await
                        }
                        ExecKind::Issue { allocations, tracked } => {
                            p.issue_order_tracked(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                allocations,
                                *tracked,
                                &key,
                            )
                            .await
                        }
                        ExecKind::Report { report, evidence } => {
                            p.report_order_evidence(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                report,
                                evidence,
                                &key,
                            )
                            .await
                        }
                        ExecKind::PassQc {
                            allocations,
                            tracking_mode,
                            evidence,
                        } => {
                            p.pass_qc_order_evidence(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                allocations,
                                tracking_mode,
                                evidence,
                                &key,
                            )
                            .await
                        }
                        ExecKind::FailQc { evidence } => {
                            p.fail_qc_order_evidence(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                evidence,
                                &key,
                            )
                            .await
                        }
                        ExecKind::Rework { evidence } => {
                            p.rework_order_evidence(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                evidence,
                                &key,
                            )
                            .await
                        }
                        ExecKind::Complete { operation } => {
                            p.complete_order_operation(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                operation,
                                &key,
                            )
                            .await
                        }
                    };
                    Some(done)
                }
                None => None,
            }
        }
    });
    let scope_pending = {
        let cur_initial = nav_initial.peek();
        let cur_track = nav_track.peek();
        port_stale(&live_port, &port)
            || &*cur_initial != &initial
            || track_moved(&track, &*cur_track)
    };
    let held_uncertain = scope_pending && {
        let o_now = o_intent.read().clone();
        let o_s_now = o_s_intent.read().clone();
        let x_now = x_intent.read().clone();
        held_scope_uncertain(
            o_now.is_some(),
            !o_key.read().is_empty(),
            o_cancel_done.pending(),
            held_settled(&*o_cancel_done.read(), |done| {
                o_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status == "cancelled"
                })
            }),
        ) || held_scope_uncertain(
            o_s_now.is_some(),
            !o_s_key.read().is_empty(),
            o_scrap_done.pending(),
            held_settled(&*o_scrap_done.read(), |done| {
                o_s_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status == "cancelled"
                        && done.journal_id.is_some()
                })
            }),
        ) || held_scope_uncertain(
            x_now.is_some(),
            !x_key.read().is_empty(),
            x_done.pending(),
            held_settled(&*x_done.read(), |done| {
                x_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && order_expected_status(exec_action(&intent.kind))
                            == Some(done.status.as_str())
                })
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        let next_order = if track_moved(&track, &*nav_track.peek()) {
            track.clone()
        } else {
            initial.clone()
        };
        live_port.set(port.clone());
        clear(o_events);
        clear(o_tracking);
        clear(o_cancel_done);
        clear(o_scrap_done);
        clear(x_done);
        nav_initial.set(initial.clone());
        nav_track.set(track.clone());
        o_lookup.set(next_order.clone().unwrap_or_default());
        o_order.set(next_order);
        o_intent.set(None);
        o_key.set(String::new());
        o_reason.set(String::new());
        o_problem.set(None);
        o_c_problem.set(None);
        o_s_intent.set(None);
        o_s_key.set(String::new());
        o_s_reason.set(String::new());
        o_s_problem.set(None);
        x_intent.set(None);
        x_key.set(String::new());
        x_problem.set(None);
        x_r_reserve.set(String::new());
        x_r_issue.set(String::new());
        x_r_report.set(String::new());
        x_r_pass.set(String::new());
        x_r_fail.set(String::new());
        x_r_rework.set(String::new());
        x_r_complete.set(String::new());
        x_minutes.set("60".to_owned());
        x_output.set(String::new());
        x_scrap.set("0".to_owned());
        x_labor.set("0".to_owned());
        x_overhead.set("0".to_owned());
        x_op_id.set(String::new());
        x_op_labor.set("0".to_owned());
        x_op_machine.set("0".to_owned());
        x_issue_allocs.set(String::new());
        x_pass_allocs.set(String::new());
        x_ev_report.set(String::new());
        x_ev_pass.set(String::new());
        x_ev_fail.set(String::new());
        x_ev_rework.set(String::new());
    }
    let got_o_events = o_events.read();
    let (o_page_raw, o_events_error) = match (*got_o_events).as_ref() {
        Some(Some(Ok(page))) => (Some(page.clone()), None),
        Some(Some(Err(error))) if !o_events.pending() => (None, Some(error.clone())),
        _ => (None, None),
    };
    let o_loaded_id = o_order.read().clone();
    let o_page = o_page_raw
        .filter(|page| order_page_matches(o_loaded_id.as_deref(), page));
    let o_current = o_page.as_ref().and_then(order_current);
    let o_access = o_page
        .as_ref()
        .map(|page| page.access.clone())
        .unwrap_or_else(|| fallback.clone());
    let reserve_note = order_note(&o_access, "reserve").unwrap_or_default();
    let issue_note = order_note(&o_access, "issue").unwrap_or_default();
    let exec_note = order_note(&o_access, "complete-operation").unwrap_or_default();
    let pass_note = order_note(&o_access, "pass-qc").unwrap_or_default();
    let fail_note = order_note(&o_access, "fail-qc").unwrap_or_default();
    let rework_note = order_note(&o_access, "rework").unwrap_or_default();
    let order_cancel_note = order_note(&o_access, "cancel").unwrap_or_default();
    let scrap_note = order_note(&o_access, "scrap").unwrap_or_default();
    let got_o_cancel = o_cancel_done.read();
    let o_intent_now = o_intent.read().clone();
    let o_mine = o_intent_now
        .as_ref()
        .zip(o_loaded_id.as_ref())
        .is_some_and(|(intent, loaded)| intent.id == *loaded);
    let (o_receipt, o_error) = if o_mine {
        match (*got_o_cancel).as_ref() {
            Some(Some(Ok(done)))
                if o_intent_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status == "cancelled"
                }) =>
            {
                (Some(done.clone()), None)
            }
            Some(Some(Ok(_))) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "work order command result does not match the submitted change".to_owned(),
                )),
            ),
            Some(Some(Err(error))) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let o_busy = o_intent.read().is_some() && (*got_o_cancel).is_none();
    let got_o_scrap = o_scrap_done.read();
    let o_s_intent_now = o_s_intent.read().clone();
    let o_s_mine = o_s_intent_now
        .as_ref()
        .zip(o_loaded_id.as_ref())
        .is_some_and(|(intent, loaded)| intent.id == *loaded);
    let (o_s_receipt, o_s_error) = if o_s_mine {
        match (*got_o_scrap).as_ref() {
            Some(Some(Ok(done)))
                if o_s_intent_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status == "cancelled"
                        && done.journal_id.is_some()
                }) =>
            {
                (Some(done.clone()), None)
            }
            Some(Some(Ok(_))) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "work order command result does not match the submitted change".to_owned(),
                )),
            ),
            Some(Some(Err(error))) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let o_s_busy = o_s_intent.read().is_some() && (*got_o_scrap).is_none();
    let o_s_reason_now = o_s_reason.read().clone();
    let o_s_problem_now = o_s_problem.read().clone();
    let o_lookup_now = o_lookup.read().clone();
    let o_reason_now = o_reason.read().clone();
    let o_problem_now = o_problem.read().clone();
    let o_c_problem_now = o_c_problem.read().clone();
    let o_uncertain = o_busy || o_error.as_ref().is_some_and(ambiguous);
    let o_s_uncertain = o_s_busy || o_s_error.as_ref().is_some_and(ambiguous);
    let got_x_done = x_done.read();
    let x_intent_now = x_intent.read().clone();
    let x_mine = x_intent_now
        .as_ref()
        .zip(o_loaded_id.as_ref())
        .is_some_and(|(intent, loaded)| intent.id == *loaded);
    let (x_receipt, x_error) = if x_mine {
        match (*got_x_done).as_ref() {
            Some(Some(Ok(done)))
                if x_intent_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && order_expected_status(exec_action(&intent.kind)) == Some(done.status.as_str())
                }) =>
            {
                (Some(done.clone()), None)
            }
            Some(Some(Ok(_))) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "work order command result does not match the submitted change".to_owned(),
                )),
            ),
            Some(Some(Err(error))) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let x_busy = x_intent.read().is_some() && (*got_x_done).is_none();
    let x_uncertain = x_busy || x_error.as_ref().is_some_and(ambiguous);
    let x_problem_now = x_problem.read().clone();
    let x_submit_id_reserve = o_loaded_id.clone().unwrap_or_default();
    let x_submit_id_issue = x_submit_id_reserve.clone();
    let x_submit_id_complete = x_submit_id_reserve.clone();
    let x_submit_id_report = x_submit_id_reserve.clone();
    let x_submit_id_pass = x_submit_id_reserve.clone();
    let x_submit_id_fail = x_submit_id_reserve.clone();
    let x_submit_id_rework = x_submit_id_reserve.clone();
    let x_r_reserve_now = x_r_reserve.read().clone();
    let x_r_issue_now = x_r_issue.read().clone();
    let x_r_report_now = x_r_report.read().clone();
    let x_r_pass_now = x_r_pass.read().clone();
    let x_r_fail_now = x_r_fail.read().clone();
    let x_r_rework_now = x_r_rework.read().clone();
    let x_ev_report_now = x_ev_report.read().clone();
    let x_ev_pass_now = x_ev_pass.read().clone();
    let x_ev_fail_now = x_ev_fail.read().clone();
    let x_ev_rework_now = x_ev_rework.read().clone();
    let x_r_complete_now = x_r_complete.read().clone();
    let x_minutes_now = x_minutes.read().clone();
    let x_output_now = x_output.read().clone();
    let x_scrap_now = x_scrap.read().clone();
    let x_labor_now = x_labor.read().clone();
    let x_overhead_now = x_overhead.read().clone();
    let x_op_id_now = x_op_id.read().clone();
    let x_op_labor_now = x_op_labor.read().clone();
    let x_op_machine_now = x_op_machine.read().clone();
    let x_issue_allocs_now = x_issue_allocs.read().clone();
    let x_pass_allocs_now = x_pass_allocs.read().clone();
    let got_o_tracking = o_tracking.read();
    let (o_output_id, o_line_ids, o_products, o_operations) = match (*got_o_tracking).as_ref() {
        Some(Some((loaded_id, output_id, line_ids, products, operations)))
            if tracking_matches(o_loaded_id.as_deref(), Some(loaded_id.as_str())) =>
        {
            (
                output_id.clone(),
                line_ids.clone(),
                products.clone(),
                operations.clone(),
            )
        }
        _ => (None, None, None, Vec::new()),
    };
    let o_tracking_loaded = matches!(
        (*got_o_tracking).as_ref(),
        Some(Some((loaded_id, ..)))
            if tracking_matches(o_loaded_id.as_deref(), Some(loaded_id.as_str()))
    );
    let o_op_choices = operation_choices(&o_operations);
    let x_op_choice_ids_complete = o_op_choices
        .iter()
        .map(|(op_id, _)| op_id.clone())
        .collect::<Vec<String>>();
    let o_output_mode = output_tracking_mode(o_products.as_deref(), o_output_id.as_deref());
    let o_materials_tracked = materials_tracked(o_products.as_deref(), o_line_ids.as_deref());
    let x_receipt_title = x_intent_now
        .as_ref()
        .map(|intent| order_action_label(exec_action(&intent.kind)))
        .unwrap_or("Work order updated");
    let o_track_click = track.clone();
    let o_version_now = o_current.as_ref().map(|event| event.version).unwrap_or(0);
    let o_submit_id = o_loaded_id.clone().unwrap_or_default();
    let o_submit_id_cancel = o_submit_id.clone();
    let o_events_waiting =
        o_loaded_id.is_some() && o_page.is_none() && o_events_error.is_none();
    let retry_o_events = Callback::new(move |_: ()| {
        let mut r = o_events;
        r.restart();
    });
    let retry_o_cancel = Callback::new(move |_: ()| {
        o_c_problem.set(None);
        let mut r = o_cancel_done;
        r.restart();
        let mut e = o_events;
        e.restart();
    });
    let retry_o_scrap = Callback::new(move |_: ()| {
        o_s_problem.set(None);
        let mut r = o_scrap_done;
        r.restart();
        let mut e = o_events;
        e.restart();
    });
    let retry_x_exec = Callback::new(move |_: ()| {
        x_problem.set(None);
        let mut r = x_done;
        r.restart();
        let mut e = o_events;
        e.restart();
    });
    let reload_order = Callback::new(move |_: ()| {
        o_intent.set(None);
        o_key.set(String::new());
        o_reason.set(String::new());
        o_problem.set(None);
        o_c_problem.set(None);
        o_s_intent.set(None);
        o_s_key.set(String::new());
        o_s_reason.set(String::new());
        o_s_problem.set(None);
        x_intent.set(None);
        x_key.set(String::new());
        x_problem.set(None);
        let mut r = o_cancel_done;
        r.restart();
        let mut s = o_scrap_done;
        s.restart();
        let mut x = x_done;
        x.restart();
        let mut t = o_tracking;
        t.restart();
        let mut e = o_events;
        e.restart();
    });
    let track_order = Callback::new(move |want: String| {
        o_lookup.set(want.clone());
        o_intent.set(None);
        o_key.set(String::new());
        o_reason.set(String::new());
        o_problem.set(None);
        o_c_problem.set(None);
        o_s_intent.set(None);
        o_s_key.set(String::new());
        o_s_reason.set(String::new());
        o_s_problem.set(None);
        x_intent.set(None);
        x_key.set(String::new());
        x_problem.set(None);
        o_order.set(Some(want));
        let mut r = o_cancel_done;
        r.restart();
        let mut s = o_scrap_done;
        s.restart();
        let mut x = x_done;
        x.restart();
        let mut t = o_tracking;
        t.restart();
        let mut e = o_events;
        e.restart();
    });
    rsx! {
        section { class: "mfg-card", aria_label: "Production progress",
            h2 { class: "mfg-h2", "Production progress" }
            p { class: "mfg-muted", "Track a manufacturing work order from its production events. Approving a recommendation creates the order; its id appears on the approval receipt." }
            if o_track_click.is_some() {
                div { class: "mfg-actions",
                    button {
                        class: "mfg-btn mfg-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            if let Some(want) = &o_track_click {
                                track_order.call(want.clone());
                            }
                        },
                        "Track last approved order"
                    }
                }
            }
            if lookup {
                label { class: "mfg-label", for: "mfg-order-lookup",
                    "Work order id"
                    input {
                        id: "mfg-order-lookup",
                        class: "mfg-input",
                        value: "{o_lookup_now}",
                        oninput: move |event| o_lookup.set(event.value()),
                    }
                }
                if let Some(message) = &o_problem_now {
                    p { class: "mfg-error", role: "alert", "{message}" }
                }
                div { class: "mfg-actions",
                    button {
                        class: "mfg-btn",
                        type: "button",
                        disabled: o_lookup_now.trim().is_empty(),
                        onclick: move |_| {
                            match clean_id(&o_lookup.read()) {
                                Some(id) => {
                                    o_intent.set(None);
                                    o_key.set(String::new());
                                    o_reason.set(String::new());
                                    o_problem.set(None);
                                    o_c_problem.set(None);
                                    o_s_intent.set(None);
                                    o_s_key.set(String::new());
                                    o_s_reason.set(String::new());
                                    o_s_problem.set(None);
                                    x_intent.set(None);
                                    x_key.set(String::new());
                                    x_problem.set(None);
                                    o_order.set(Some(id));
                                    let mut r = o_cancel_done;
                                    r.restart();
                                    let mut s = o_scrap_done;
                                    s.restart();
                                    let mut x = x_done;
                                    x.restart();
                                    let mut t = o_tracking;
                                    t.restart();
                                    let mut e = o_events;
                                    e.restart();
                                }
                                None => o_problem.set(Some(
                                    "Give the work order id from the approved recommendation receipt.".to_owned(),
                                )),
                            }
                        },
                        "View production progress"
                    }
                }
            }
            if lookup && o_loaded_id.is_none() {
                p { class: "mfg-muted", "Enter a work order id to see its production progress." }
            }
            if o_events_waiting {
                p { class: "mfg-muted", "Loading..." }
            }
            if let Some(error) = &o_events_error {
                {fail_block(error, retry_o_events)}
            }
            if let Some(page) = &o_page {
                if page.items.is_empty() {
                    p { class: "mfg-muted", "No production events were returned for this work order id. Check the id shown on the approved recommendation receipt." }
                }
                if let Some(current_event) = &o_current {
                    dl { class: "mfg-fields",
                        div { class: "mfg-field", dt { "Work order" } dd { "{current_event.order_id}" } }
                        div { class: "mfg-field", dt { "Status" } dd { "{current_event.status}" } }
                        div { class: "mfg-field", dt { "Version" } dd { "{current_event.version}" } }
                        div { class: "mfg-field", dt { "Last action" } dd { "{current_event.action}" } }
                        if let Some((labor_min, machine_min, labor_cost, overhead_cost, output, scrap)) = labor_totals(page) {
                            div { class: "mfg-field", dt { "Labor minutes" } dd { "{labor_min}" } }
                            div { class: "mfg-field", dt { "Machine minutes" } dd { "{machine_min}" } }
                            div { class: "mfg-field", dt { "Labor cost" } dd { "{labor_cost}" } }
                            div { class: "mfg-field", dt { "Overhead cost" } dd { "{overhead_cost}" } }
                            div { class: "mfg-field", dt { "Reported output" } dd { "{output}" } }
                            div { class: "mfg-field", dt { "Reported scrap" } dd { "{scrap}" } }
                        }
                    }
                    div { class: "mfg-rows",
                        for row in order_event_rows(page) {
                            div {
                                key: "{row.id}",
                                class: "mfg-row",
                                span {
                                    span { class: "mfg-row-title", "{row.title}" }
                                    span { class: "mfg-row-sub", "{row.sub}" }
                                }
                                span { class: "mfg-row-amount", "{row.amount}" }
                            }
                        }
                    }
                    if let Some(message) = &x_problem_now {
                        p { class: "mfg-error", role: "alert", "{message}" }
                    }
                    if let Some(error) = &x_error {
                        {fail_block(error, retry_x_exec)}
                    }
                        if can_discard(x_error.as_ref(), x_busy) {
                            {discard_block(Callback::new(move |_: ()| {
                                clear_hold(x_intent, x_key, x_problem);
                                let mut r = x_done;
                                r.restart();
                            }))}
                        }
                    if let Some(done) = &x_receipt {
                        div { class: "mfg-done", role: "status",
                            p { class: "mfg-empty-title", "{x_receipt_title} recorded" }
                            p { class: "mfg-muted",
                                "Work order is now {done.status} at version {done.version}."
                            }
                            if let Some(journal) = &done.journal_id {
                                p { class: "mfg-muted", "Journal {journal} was posted." }
                            }
                            button {
                                class: "mfg-btn mfg-btn-ghost",
                                type: "button",
                                onclick: move |_| reload_order.call(()),
                                "Reload progress"
                            }
                        }
                    }
                    if x_receipt.is_none() && current_event.status == "planned" && !o_access.can_write() {
                        p { class: "mfg-muted", "{reserve_note}" }
                    }
                    if x_receipt.is_none() && current_event.status == "planned" && o_access.can_write() {
                        div { class: "mfg-review",
                            label { class: "mfg-label", for: "mfg-order-reserve-minutes",
                                "Reservation hold (minutes)"
                                input {
                                    id: "mfg-order-reserve-minutes",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_minutes_now}",
                                    oninput: move |event| x_minutes.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-reserve-reason",
                                "Reservation reason"
                                input {
                                    id: "mfg-order-reserve-reason",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_r_reserve_now}",
                                    oninput: move |event| x_r_reserve.set(event.value()),
                                }
                            }
                            p { class: "mfg-muted",
                                "Reserving version {current_event.version} holds materials for this planned order. A write role is required; without it the server refuses and access help is shown here."
                            }
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    disabled: x_busy,
                                    onclick: move |_| {
                                        let live_selected = o_order.read().clone();
                                        let got_live = o_events.read();
                                        let live_page = match (*got_live).as_ref() {
                                            Some(Some(Ok(page))) => Some(page.clone()),
                                            _ => None,
                                        };
                                        if !order_submit_ok(
                                            live_selected.as_deref(),
                                            live_page.as_ref(),
                                            &x_submit_id_reserve,
                                            o_version_now,
                                        ) {
                                            return;
                                        }
                                        if !reason_ok(&x_r_reserve.read()) {
                                            x_problem.set(Some(
                                                "Give a reservation reason of at least 3 characters.".to_owned(),
                                            ));
                                            return;
                                        }
                                        let minutes: i64 = match x_minutes.read().trim().parse() {
                                            Ok(value) => value,
                                            Err(_) => {
                                                x_problem.set(Some(
                                                    "Reservation hold must be a whole number of minutes.".to_owned(),
                                                ));
                                                return;
                                            }
                                        };
                                        let expires_at = match now_ms().and_then(|now| reserve_expiry(now, minutes)) {
                                            Some(value) => value,
                                            None => {
                                                x_problem.set(Some(
                                                    "Reservation hold must be between 1 and 14400 minutes.".to_owned(),
                                                ));
                                                return;
                                            }
                                        };
                                        x_problem.set(None);
                                        let prior = x_intent.read().clone();
                                        let wanted = reserve_wanted(
                                            &prior,
                                            &x_submit_id_reserve,
                                            o_version_now,
                                            x_r_reserve.read().trim(),
                                            expires_at,
                                        );
                                        let held_key = x_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &wanted, &held_key, live_uncertain(x_uncertain, x_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                x_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => x_key.set(fresh),
                                                None => {
                                                    x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        x_intent.set(Some(wanted));
                                        if reuse {
                                            let mut r = x_done;
                                            r.restart();
                                        }
                                    },
                                    "Reserve materials"
                                }
                            }
                        }
                    }
                    if x_receipt.is_none() && current_event.status == "reserved" && !o_access.can_write() {
                        p { class: "mfg-muted", "{issue_note}" }
                    }
                    if x_receipt.is_none() && current_event.status == "reserved" && o_access.can_write() {
                        div { class: "mfg-review",
                            label { class: "mfg-label", for: "mfg-order-issue-lots",
                                "Material lots (one per line: product id, lot id, quantity, balance version)"
                                textarea {
                                    id: "mfg-order-issue-lots",
                                    class: "mfg-input",
                                    rows: "3",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_issue_allocs_now}",
                                    oninput: move |event| x_issue_allocs.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-issue-reason",
                                "Issue reason"
                                input {
                                    id: "mfg-order-issue-reason",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_r_issue_now}",
                                    oninput: move |event| x_r_issue.set(event.value()),
                                }
                            }
                            p { class: "mfg-muted",
                                "Issuing version {current_event.version} consumes the reservation and starts production. Lot-tracked materials need their lots listed; leave the lines empty only when every material is untracked. A write role is required."
                            }
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    disabled: x_busy || !o_tracking_loaded,
                                    onclick: move |_| {
                                        let live_selected = o_order.read().clone();
                                        let got_live = o_events.read();
                                        let live_page = match (*got_live).as_ref() {
                                            Some(Some(Ok(page))) => Some(page.clone()),
                                            _ => None,
                                        };
                                        if !order_submit_ok(
                                            live_selected.as_deref(),
                                            live_page.as_ref(),
                                            &x_submit_id_issue,
                                            o_version_now,
                                        ) {
                                            return;
                                        }
                                        if !o_tracking_loaded {
                                            x_problem.set(Some(
                                                "Order tracking has not loaded for this order yet. Reload progress, then try again."
                                                    .to_owned(),
                                            ));
                                            return;
                                        }
                                        if !reason_ok(&x_r_issue.read()) {
                                            x_problem.set(Some(
                                                "Give an issue reason of at least 3 characters.".to_owned(),
                                            ));
                                            return;
                                        }
                                        let allocations = match draft_material_allocations(&x_issue_allocs.read()) {
                                            Ok(value) => value,
                                            Err(message) => {
                                                x_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        if let Err(message) = require_material_allocations(&allocations, o_materials_tracked) {
                                            x_problem.set(Some(message));
                                            return;
                                        }
                                        x_problem.set(None);
                                        let prior = x_intent.read().clone();
                                        let wanted = ExecIntent {
                                            id: x_submit_id_issue.clone(),
                                            version: o_version_now,
                                            reason: x_r_issue.read().trim().to_owned(),
                                            kind: ExecKind::Issue {
                                                allocations,
                                                tracked: o_materials_tracked,
                                            },
                                        };
                                        let held_key = x_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &wanted, &held_key, live_uncertain(x_uncertain, x_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                x_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => x_key.set(fresh),
                                                None => {
                                                    x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        x_intent.set(Some(wanted));
                                        if reuse {
                                            let mut r = x_done;
                                            r.restart();
                                        }
                                    },
                                    "Issue materials"
                                }
                            }
                        }
                    }
                    if x_receipt.is_none() && current_event.status == "in_progress" && !o_access.can_write() {
                        p { class: "mfg-muted", "{exec_note}" }
                    }
                    if x_receipt.is_none() && current_event.status == "in_progress" && o_access.can_write() {
                        div { class: "mfg-review",
                            label { class: "mfg-label", for: "mfg-order-op-id",
                                "Routing operation"
                                select {
                                    id: "mfg-order-op-id",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain || o_op_choices.is_empty(),
                                    value: "{x_op_id_now}",
                                    onchange: move |event| x_op_id.set(event.value()),
                                    option { value: "", "Choose a routing operation" }
                                    for (op_id, op_label) in o_op_choices.clone() {
                                        option { key: "{op_id}", value: "{op_id}", "{op_label}" }
                                    }
                                }
                            }
                            if o_op_choices.is_empty() {
                                p { class: "mfg-muted", "Routing operations could not be loaded for this order. Reload progress, then choose an operation." }
                            }
                            label { class: "mfg-label", for: "mfg-order-op-labor",
                                "Actual labor minutes"
                                input {
                                    id: "mfg-order-op-labor",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_op_labor_now}",
                                    oninput: move |event| x_op_labor.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-op-machine",
                                "Actual machine minutes"
                                input {
                                    id: "mfg-order-op-machine",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_op_machine_now}",
                                    oninput: move |event| x_op_machine.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-complete-reason",
                                "Completion evidence"
                                input {
                                    id: "mfg-order-complete-reason",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_r_complete_now}",
                                    oninput: move |event| x_r_complete.set(event.value()),
                                }
                            }
                            p { class: "mfg-muted",
                                "Recording operation time at version {current_event.version} keeps the run in progress. Choose the routing operation from this order's specification and give the actual minutes. Operations complete in routing order, and the server refuses a step whose earlier work is not done. A write role is required."
                            }
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    disabled: x_busy || !o_tracking_loaded,
                                    onclick: move |_| {
                                        let live_selected = o_order.read().clone();
                                        let got_live = o_events.read();
                                        let live_page = match (*got_live).as_ref() {
                                            Some(Some(Ok(page))) => Some(page.clone()),
                                            _ => None,
                                        };
                                        if !order_submit_ok(
                                            live_selected.as_deref(),
                                            live_page.as_ref(),
                                            &x_submit_id_complete,
                                            o_version_now,
                                        ) {
                                            return;
                                        }
                                        if !o_tracking_loaded {
                                            x_problem.set(Some(
                                                "Order tracking has not loaded for this order yet. Reload progress, then try again."
                                                    .to_owned(),
                                            ));
                                            return;
                                        }
                                        if !reason_ok(&x_r_complete.read()) {
                                            x_problem.set(Some(
                                                "Give completion evidence of at least 3 characters.".to_owned(),
                                            ));
                                            return;
                                        }
                                        if !x_op_choice_ids_complete.contains(&x_op_id.read().clone()) {
                                            x_problem.set(Some(
                                                "Choose a routing operation from this order's specification.".to_owned(),
                                            ));
                                            return;
                                        }
                                        let operation = match draft_complete(&x_op_id.read(), &x_op_labor.read(), &x_op_machine.read()) {
                                            Ok(value) => value,
                                            Err(message) => {
                                                x_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        x_problem.set(None);
                                        let prior = x_intent.read().clone();
                                        let wanted = ExecIntent {
                                            id: x_submit_id_complete.clone(),
                                            version: o_version_now,
                                            reason: x_r_complete.read().trim().to_owned(),
                                            kind: ExecKind::Complete { operation },
                                        };
                                        let held_key = x_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &wanted, &held_key, live_uncertain(x_uncertain, x_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                x_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => x_key.set(fresh),
                                                None => {
                                                    x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        x_intent.set(Some(wanted));
                                        if reuse {
                                            let mut r = x_done;
                                            r.restart();
                                        }
                                    },
                                    "Complete operation"
                                }
                            }
                        }
                        div { class: "mfg-review",
                            label { class: "mfg-label", for: "mfg-order-output",
                                "Output quantity"
                                input {
                                    id: "mfg-order-output",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_output_now}",
                                    oninput: move |event| x_output.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-scrap-qty",
                                "Scrap quantity"
                                input {
                                    id: "mfg-order-scrap-qty",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_scrap_now}",
                                    oninput: move |event| x_scrap.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-labor-cost",
                                "Labor cost"
                                input {
                                    id: "mfg-order-labor-cost",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_labor_now}",
                                    oninput: move |event| x_labor.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-overhead-cost",
                                "Overhead cost"
                                input {
                                    id: "mfg-order-overhead-cost",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_overhead_now}",
                                    oninput: move |event| x_overhead.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-report-reason",
                                "Report evidence"
                                input {
                                    id: "mfg-order-report-reason",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_r_report_now}",
                                    oninput: move |event| x_r_report.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-report-evidence",
                                "Evidence attachment sets (optional, comma separated)"
                                input {
                                    id: "mfg-order-report-evidence",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_ev_report_now}",
                                    oninput: move |event| x_ev_report.set(event.value()),
                                }
                            }
                            p { class: "mfg-muted",
                                "Reporting output at version {current_event.version} sends the run to QC. Scrap and costs may be zero; output must be positive. A write role is required."
                            }
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    disabled: x_busy,
                                    onclick: move |_| {
                                        let live_selected = o_order.read().clone();
                                        let got_live = o_events.read();
                                        let live_page = match (*got_live).as_ref() {
                                            Some(Some(Ok(page))) => Some(page.clone()),
                                            _ => None,
                                        };
                                        if !order_submit_ok(
                                            live_selected.as_deref(),
                                            live_page.as_ref(),
                                            &x_submit_id_report,
                                            o_version_now,
                                        ) {
                                            return;
                                        }
                                        if !reason_ok(&x_r_report.read()) {
                                            x_problem.set(Some(
                                                "Give report evidence of at least 3 characters.".to_owned(),
                                            ));
                                            return;
                                        }
                                        let report = match draft_report(&x_output.read(), &x_scrap.read(), &x_labor.read(), &x_overhead.read()) {
                                            Ok(value) => value,
                                            Err(message) => {
                                                x_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        let evidence = match draft_evidence_set(&x_ev_report.read()) {
                                            Ok(value) => value,
                                            Err(message) => {
                                                x_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        x_problem.set(None);
                                        let prior = x_intent.read().clone();
                                        let wanted = ExecIntent {
                                            id: x_submit_id_report.clone(),
                                            version: o_version_now,
                                            reason: x_r_report.read().trim().to_owned(),
                                            kind: ExecKind::Report { report, evidence },
                                        };
                                        let held_key = x_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &wanted, &held_key, live_uncertain(x_uncertain, x_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                x_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => x_key.set(fresh),
                                                None => {
                                                    x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        x_intent.set(Some(wanted));
                                        if reuse {
                                            let mut r = x_done;
                                            r.restart();
                                        }
                                    },
                                    "Report output"
                                }
                            }
                        }
                    }
                    if x_receipt.is_none() && current_event.status == "awaiting_qc" && !o_access.can_write() && !o_access.can_review() {
                        p { class: "mfg-muted", "{pass_note}" }
                        p { class: "mfg-muted", "{fail_note}" }
                    }
                    if x_receipt.is_none() && current_event.status == "awaiting_qc" && (o_access.can_write() || o_access.can_review()) {
                        if o_access.can_review() {
                        div { class: "mfg-review",
                            label { class: "mfg-label", for: "mfg-order-pass-lots",
                                "Finished output (one per line: quantity, lot code, serial number, expiry date)"
                                textarea {
                                    id: "mfg-order-pass-lots",
                                    class: "mfg-input",
                                    rows: "3",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_pass_allocs_now}",
                                    oninput: move |event| x_pass_allocs.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-pass-reason",
                                "QC pass reason"
                                input {
                                    id: "mfg-order-pass-reason",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_r_pass_now}",
                                    oninput: move |event| x_r_pass.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-pass-evidence",
                                "Evidence attachment sets (optional, comma separated)"
                                input {
                                    id: "mfg-order-pass-evidence",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_ev_pass_now}",
                                    oninput: move |event| x_ev_pass.set(event.value()),
                                }
                            }
                            p { class: "mfg-muted",
                                "Passing QC at version {current_event.version} completes the order and capitalizes the output. Independent review is required: the person who reported output cannot pass it. Lot-tracked output needs its lots listed. Without review access the server refuses and access help is shown here."
                            }
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    disabled: x_busy || !o_tracking_loaded,
                                    onclick: move |_| {
                                        let live_selected = o_order.read().clone();
                                        let got_live = o_events.read();
                                        let live_page = match (*got_live).as_ref() {
                                            Some(Some(Ok(page))) => Some(page.clone()),
                                            _ => None,
                                        };
                                        if !order_submit_ok(
                                            live_selected.as_deref(),
                                            live_page.as_ref(),
                                            &x_submit_id_pass,
                                            o_version_now,
                                        ) {
                                            return;
                                        }
                                        if !o_tracking_loaded {
                                            x_problem.set(Some(
                                                "Order tracking has not loaded for this order yet. Reload progress, then try again."
                                                    .to_owned(),
                                            ));
                                            return;
                                        }
                                        if !reason_ok(&x_r_pass.read()) {
                                            x_problem.set(Some(
                                                "Give a QC pass reason of at least 3 characters.".to_owned(),
                                            ));
                                            return;
                                        }
                                        let allocations = match draft_output_allocations(&x_pass_allocs.read()) {
                                            Ok(value) => value,
                                            Err(message) => {
                                                x_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        if let Err(message) = require_output_allocations(&allocations, &o_output_mode) {
                                            x_problem.set(Some(message));
                                            return;
                                        }
                                        let evidence = match draft_evidence_set(&x_ev_pass.read()) {
                                            Ok(value) => value,
                                            Err(message) => {
                                                x_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        x_problem.set(None);
                                        let prior = x_intent.read().clone();
                                        let wanted = ExecIntent {
                                            id: x_submit_id_pass.clone(),
                                            version: o_version_now,
                                            reason: x_r_pass.read().trim().to_owned(),
                                            kind: ExecKind::PassQc {
                                                allocations,
                                                tracking_mode: o_output_mode.clone(),
                                                evidence,
                                            },
                                        };
                                        let held_key = x_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &wanted, &held_key, live_uncertain(x_uncertain, x_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                x_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => x_key.set(fresh),
                                                None => {
                                                    x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        x_intent.set(Some(wanted));
                                        if reuse {
                                            let mut r = x_done;
                                            r.restart();
                                        }
                                    },
                                    "Pass QC"
                                }
                            }
                        }
                        }
                        if !o_access.can_review() {
                            p { class: "mfg-muted", "{pass_note}" }
                        }
                        if o_access.can_review() {
                        div { class: "mfg-review",
                            label { class: "mfg-label", for: "mfg-order-fail-reason",
                                "QC fail reason"
                                input {
                                    id: "mfg-order-fail-reason",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_r_fail_now}",
                                    oninput: move |event| x_r_fail.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-fail-evidence",
                                "Evidence attachment sets (optional, comma separated)"
                                input {
                                    id: "mfg-order-fail-evidence",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_ev_fail_now}",
                                    oninput: move |event| x_ev_fail.set(event.value()),
                                }
                            }
                            p { class: "mfg-muted",
                                "Failing QC at version {current_event.version} sends the output to rework or scrap. Independent review is required: the person who reported output cannot fail it."
                            }
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    disabled: x_busy,
                                    onclick: move |_| {
                                        let live_selected = o_order.read().clone();
                                        let got_live = o_events.read();
                                        let live_page = match (*got_live).as_ref() {
                                            Some(Some(Ok(page))) => Some(page.clone()),
                                            _ => None,
                                        };
                                        if !order_submit_ok(
                                            live_selected.as_deref(),
                                            live_page.as_ref(),
                                            &x_submit_id_fail,
                                            o_version_now,
                                        ) {
                                            return;
                                        }
                                        if !reason_ok(&x_r_fail.read()) {
                                            x_problem.set(Some(
                                                "Give a QC fail reason of at least 3 characters.".to_owned(),
                                            ));
                                            return;
                                        }
                                        let evidence = match draft_evidence_set(&x_ev_fail.read()) {
                                            Ok(value) => value,
                                            Err(message) => {
                                                x_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        x_problem.set(None);
                                        let prior = x_intent.read().clone();
                                        let wanted = ExecIntent {
                                            id: x_submit_id_fail.clone(),
                                            version: o_version_now,
                                            reason: x_r_fail.read().trim().to_owned(),
                                            kind: ExecKind::FailQc { evidence },
                                        };
                                        let held_key = x_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &wanted, &held_key, live_uncertain(x_uncertain, x_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                x_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => x_key.set(fresh),
                                                None => {
                                                    x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        x_intent.set(Some(wanted));
                                        if reuse {
                                            let mut r = x_done;
                                            r.restart();
                                        }
                                    },
                                    "Fail QC"
                                }
                            }
                        }
                        }
                        if !o_access.can_review() {
                            p { class: "mfg-muted", "{fail_note}" }
                        }
                    }
                    if x_receipt.is_none() && current_event.status == "qc_failed" && !o_access.can_write() {
                        p { class: "mfg-muted", "{rework_note}" }
                    }
                    if x_receipt.is_none() && current_event.status == "qc_failed" && o_access.can_write() {
                        div { class: "mfg-review",
                            label { class: "mfg-label", for: "mfg-order-rework-reason",
                                "Rework reason"
                                input {
                                    id: "mfg-order-rework-reason",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_r_rework_now}",
                                    oninput: move |event| x_r_rework.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-order-rework-evidence",
                                "Evidence attachment sets (optional, comma separated)"
                                input {
                                    id: "mfg-order-rework-evidence",
                                    class: "mfg-input",
                                    disabled: x_busy || x_uncertain,
                                    value: "{x_ev_rework_now}",
                                    oninput: move |event| x_ev_rework.set(event.value()),
                                }
                            }
                            p { class: "mfg-muted",
                                "Rework at version {current_event.version} returns QC-failed output to production. A write role is required."
                            }
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    disabled: x_busy,
                                    onclick: move |_| {
                                        let live_selected = o_order.read().clone();
                                        let got_live = o_events.read();
                                        let live_page = match (*got_live).as_ref() {
                                            Some(Some(Ok(page))) => Some(page.clone()),
                                            _ => None,
                                        };
                                        if !order_submit_ok(
                                            live_selected.as_deref(),
                                            live_page.as_ref(),
                                            &x_submit_id_rework,
                                            o_version_now,
                                        ) {
                                            return;
                                        }
                                        if !reason_ok(&x_r_rework.read()) {
                                            x_problem.set(Some(
                                                "Give a rework reason of at least 3 characters.".to_owned(),
                                            ));
                                            return;
                                        }
                                        let evidence = match draft_evidence_set(&x_ev_rework.read()) {
                                            Ok(value) => value,
                                            Err(message) => {
                                                x_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        x_problem.set(None);
                                        let prior = x_intent.read().clone();
                                        let wanted = ExecIntent {
                                            id: x_submit_id_rework.clone(),
                                            version: o_version_now,
                                            reason: x_r_rework.read().trim().to_owned(),
                                            kind: ExecKind::Rework { evidence },
                                        };
                                        let held_key = x_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &wanted, &held_key, live_uncertain(x_uncertain, x_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                x_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => x_key.set(fresh),
                                                None => {
                                                    x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        x_intent.set(Some(wanted));
                                        if reuse {
                                            let mut r = x_done;
                                            r.restart();
                                        }
                                    },
                                    "Rework"
                                }
                            }
                        }
                    }
                    if can_cancel_order(&current_event.status) && !o_access.can_write() {
                        p { class: "mfg-muted", "{order_cancel_note}" }
                    }
                    if can_cancel_order(&current_event.status) && o_access.can_write() {
                        div { class: "mfg-review",
                            label { class: "mfg-label", for: "mfg-order-cancel-reason",
                                "Cancellation reason"
                                input {
                                    id: "mfg-order-cancel-reason",
                                    class: "mfg-input",
                                    disabled: o_busy || o_uncertain,
                                    value: "{o_reason_now}",
                                    oninput: move |event| o_reason.set(event.value()),
                                }
                            }
                            p { class: "mfg-muted",
                                "Cancelling version {current_event.version}. An unissued order releases its reservations; a released in-progress order returns its issued materials to inventory."
                            }
                            if let Some(message) = &o_c_problem_now {
                                p { class: "mfg-error", role: "alert", "{message}" }
                            }
                            if let Some(error) = &o_error {
                                {fail_block(error, retry_o_cancel)}
                            }
                                if can_discard(o_error.as_ref(), o_busy) {
                                    {discard_block(Callback::new(move |_: ()| {
                                        clear_hold(o_intent, o_key, o_c_problem);
                                        let mut r = o_cancel_done;
                                        r.restart();
                                    }))}
                                }
                            if let Some(done) = &o_receipt {
                                div { class: "mfg-done", role: "status",
                                    p { class: "mfg-empty-title", "Work order cancelled" }
                                    p { class: "mfg-muted",
                                        "Work order is now {done.status} at version {done.version}."
                                    }
                                    button {
                                        class: "mfg-btn mfg-btn-ghost",
                                        type: "button",
                                        onclick: move |_| reload_order.call(()),
                                        "Reload progress"
                                    }
                                }
                            } else {
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: o_busy,
                                        onclick: move |_| {
                                            let live_selected = o_order.read().clone();
                                            let got_live = o_events.read();
                                            let live_page = match (*got_live).as_ref() {
                                                Some(Some(Ok(page))) => Some(page.clone()),
                                                _ => None,
                                            };
                                            if !order_submit_ok(
                                                live_selected.as_deref(),
                                                live_page.as_ref(),
                                                &o_submit_id_cancel,
                                                o_version_now,
                                            ) {
                                                return;
                                            }
                                            if !reason_ok(&o_reason.read()) {
                                                o_c_problem.set(Some(
                                                    "Give a cancellation reason of at least 3 characters.".to_owned(),
                                                ));
                                                return;
                                            }
                                            o_c_problem.set(None);
                                            let prior = o_intent.read().clone();
                                            let reason = o_reason.read().trim().to_owned();
                                            let wanted = OrderCancelIntent {
                                                id: o_submit_id_cancel.clone(),
                                                version: o_version_now,
                                                reason,
                                            };
                                            let held_key = o_key.read().clone();
                                            let decision =
                                                hold_decision(&prior, &wanted, &held_key, live_uncertain(o_uncertain, o_cancel_done.pending()));
                                            let reuse = decision == HoldDecision::Reuse;
                                            match decision {
                                                HoldDecision::Blocked => {
                                                    o_c_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                    return;
                                                }
                                                HoldDecision::Fresh => match mint() {
                                                    Some(fresh) => o_key.set(fresh),
                                                    None => {
                                                        o_c_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                },
                                                HoldDecision::Reuse => {}
                                            }
                                            o_intent.set(Some(wanted));
                                            if reuse {
                                                let mut r = o_cancel_done;
                                                r.restart();
                                            }
                                        },
                                        "Cancel work order"
                                    }
                                }
                            }
                        }
                    }
                    if can_scrap_order(&current_event.status) && !o_access.can_review() {
                        p { class: "mfg-muted", "{scrap_note}" }
                    }
                    if can_scrap_order(&current_event.status) && o_access.can_review() {
                        div { class: "mfg-review",
                            label { class: "mfg-label", for: "mfg-order-scrap-reason",
                                "Scrap reason"
                                input {
                                    id: "mfg-order-scrap-reason",
                                    class: "mfg-input",
                                    disabled: o_s_busy || o_s_uncertain,
                                    value: "{o_s_reason_now}",
                                    oninput: move |event| o_s_reason.set(event.value()),
                                }
                            }
                            p { class: "mfg-muted",
                                "Scrapping version {current_event.version} writes off QC-failed output and posts its cost as abnormal scrap. Independent review is required: the person who reported production cannot scrap it. This needs review access; without it the server refuses and sign-in or access help is shown."
                            }
                            if let Some(message) = &o_s_problem_now {
                                p { class: "mfg-error", role: "alert", "{message}" }
                            }
                            if let Some(error) = &o_s_error {
                                {fail_block(error, retry_o_scrap)}
                            }
                                if can_discard(o_s_error.as_ref(), o_s_busy) {
                                    {discard_block(Callback::new(move |_: ()| {
                                        clear_hold(o_s_intent, o_s_key, o_s_problem);
                                        let mut r = o_scrap_done;
                                        r.restart();
                                    }))}
                                }
                            if let Some(done) = &o_s_receipt {
                                div { class: "mfg-done", role: "status",
                                    p { class: "mfg-empty-title", "Work order scrapped" }
                                    p { class: "mfg-muted",
                                        "Work order is now {done.status} at version {done.version}."
                                    }
                                    if let Some(journal) = &done.journal_id {
                                        p { class: "mfg-muted",
                                            "Journal {journal} was posted for the write-off."
                                        }
                                    }
                                    button {
                                        class: "mfg-btn mfg-btn-ghost",
                                        type: "button",
                                        onclick: move |_| reload_order.call(()),
                                        "Reload progress"
                                    }
                                }
                            } else {
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: o_s_busy,
                                        onclick: move |_| {
                                            let live_selected = o_order.read().clone();
                                            let got_live = o_events.read();
                                            let live_page = match (*got_live).as_ref() {
                                                Some(Some(Ok(page))) => Some(page.clone()),
                                                _ => None,
                                            };
                                            if !order_submit_ok(
                                                live_selected.as_deref(),
                                                live_page.as_ref(),
                                                &o_submit_id,
                                                o_version_now,
                                            ) {
                                                return;
                                            }
                                            if !reason_ok(&o_s_reason.read()) {
                                                o_s_problem.set(Some(
                                                    "Give a scrap reason of at least 3 characters.".to_owned(),
                                                ));
                                                return;
                                            }
                                            o_s_problem.set(None);
                                            let prior = o_s_intent.read().clone();
                                            let reason = o_s_reason.read().trim().to_owned();
                                            let wanted = OrderScrapIntent {
                                                id: o_submit_id.clone(),
                                                version: o_version_now,
                                                reason,
                                            };
                                            let held_key = o_s_key.read().clone();
                                            let decision =
                                                hold_decision(&prior, &wanted, &held_key, live_uncertain(o_s_uncertain, o_scrap_done.pending()));
                                            let reuse = decision == HoldDecision::Reuse;
                                            match decision {
                                                HoldDecision::Blocked => {
                                                    o_s_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                    return;
                                                }
                                                HoldDecision::Fresh => match mint() {
                                                    Some(fresh) => o_s_key.set(fresh),
                                                    None => {
                                                        o_s_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                },
                                                HoldDecision::Reuse => {}
                                            }
                                            o_s_intent.set(Some(wanted));
                                            if reuse {
                                                let mut r = o_scrap_done;
                                                r.restart();
                                            }
                                        },
                                        "Scrap work order"
                                    }
                                }
                            }
                        }
                    }
                    if order_actions(&current_event.status).is_empty()
                        && x_receipt.is_none()
                        && o_receipt.is_none()
                        && o_s_receipt.is_none() {
                        p { class: "mfg-muted", "This work order is {current_event.status} at version {current_event.version}, so no further production step is available here." }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ScenarioList(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_scenarios().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let record = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let want = picked.read().clone();
                let out = match want.clone() {
                    Some(id) => p.get_scenario(&id).await,
                    None => Ok(None),
                };
                if !pick_stale(&live_port, &p, &picked, &want) {
                    break out;
                }
            }
        }
    });
    let detail = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let want = picked.read().clone();
                let out = match want.clone() {
                    Some(id) => Some(p.scenario_detail(&id).await),
                    None => None,
                };
                if !pick_stale(&live_port, &p, &picked, &want) {
                    break out;
                }
            }
        }
    });
    let specs = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_specs().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let recs = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let want = picked.read().clone();
                let out = match want.clone() {
                    Some(id) => p.list_scenario_recommendations(&id).await,
                    None => Ok(RecommendationPage {
                        items: Vec::new(),
                        access: Access::none(),
                    }),
                };
                if !pick_stale(&live_port, &p, &picked, &want) {
                    break out;
                }
            }
        }
    });
    let mut rec_reason = use_signal(|| String::new());
    let mut rec_intent = use_signal(|| None::<RecIntent>);
    let mut rec_key = use_signal(|| String::new());
    let mut rec_problem = use_signal(|| None::<String>);
    let rec_done = use_resource(move || {
        async move {
            let cur = rec_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live_port.read().clone();
                    let key = rec_key.read().clone();
                    Some(
                        p.review_recommendation(
                            &intent.id,
                            &intent.action,
                            intent.version,
                            &intent.reason,
                            &key,
                        )
                        .await,
                    )
                }
                None => None,
            }
        }
    });
    let mut cancel_reason = use_signal(|| String::new());
    let mut cancel_intent = use_signal(|| None::<CancelIntent>);
    let mut cancel_key = use_signal(|| String::new());
    let mut cancel_problem = use_signal(|| None::<String>);
    let cancel_done = use_resource(move || {
        async move {
            let cur = cancel_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live_port.read().clone();
                    let key = cancel_key.read().clone();
                    Some(
                        p.cancel_scenario(&intent.id, intent.version, &intent.reason, &key)
                            .await,
                    )
                }
                None => None,
            }
        }
    });
    let mut form_open = use_signal(|| false);
    let mut c_warehouse = use_signal(|| String::new());
    let mut c_spec = use_signal(|| None::<String>);
    let mut c_demand = use_signal(|| String::new());
    let mut c_due = use_signal(|| String::new());
    let mut c_start = use_signal(|| String::new());
    let mut c_capacity = use_signal(|| String::new());
    let mut c_compare = use_signal(|| None::<String>);
    let mut calc_intent = use_signal(|| None::<CalculateScenario>);
    let mut calc_key = use_signal(|| String::new());
    let mut calc_problem = use_signal(|| None::<String>);
    let calc_done = use_resource(move || {
        async move {
            let cur = calc_intent.read().clone();
            match cur {
                Some(draft) => {
                    let p = live_port.read().clone();
                    let key = calc_key.read().clone();
                    Some(p.calculate_scenario(&draft, &key).await)
                }
                None => None,
            }
        }
    });
    let scope_pending = port_stale(&live_port, &port);
    let held_uncertain = scope_pending && {
        let rec_now = rec_intent.read().clone();
        let cancel_now = cancel_intent.read().clone();
        held_scope_uncertain(
            rec_now.is_some(),
            !rec_key.read().is_empty(),
            rec_done.pending(),
            held_settled(&*rec_done.read(), |done| {
                rec_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status
                            == match intent.action.as_str() {
                                "approve" => "approved",
                                "reject" => "rejected",
                                _ => "",
                            }
                })
            }),
        ) || held_scope_uncertain(
            cancel_now.is_some(),
            !cancel_key.read().is_empty(),
            cancel_done.pending(),
            held_settled(&*cancel_done.read(), |done| {
                cancel_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status == "cancelled"
                })
            }),
        ) || held_scope_uncertain(
            calc_intent.read().is_some(),
            !calc_key.read().is_empty(),
            calc_done.pending(),
            held_settled(&*calc_done.read(), |done| {
                done.status == "calculated" && done.version == 1
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live_port.set(port.clone());
        clear(list);
        clear(record);
        clear(detail);
        clear(specs);
        clear(recs);
        clear(rec_done);
        clear(cancel_done);
        clear(calc_done);
        picked.set(None);
        rec_reason.set(String::new());
        rec_intent.set(None);
        rec_key.set(String::new());
        rec_problem.set(None);
        cancel_reason.set(String::new());
        cancel_intent.set(None);
        cancel_key.set(String::new());
        cancel_problem.set(None);
        calc_intent.set(None);
        calc_key.set(String::new());
        calc_problem.set(None);
        form_open.set(false);
        c_warehouse.set(String::new());
        c_spec.set(None);
        c_demand.set(String::new());
        c_due.set(String::new());
        c_start.set(String::new());
        c_capacity.set(String::new());
        c_compare.set(None);
    }
    let got = list.read();
    let (rows, list_error, list_access) = match view((*got).as_ref()) {
        View::Ready(page) => (scenario_rows(page), None, page.access.clone()),
        View::Fail(error) => (Vec::new(), Some(error.clone()), Access::none()),
        View::Wait => (Vec::new(), None, Access::none()),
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
        let mut d = detail;
        d.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut d = detail;
        d.restart();
    });
    let got_detail = detail.read();
    let mut current = use_signal(|| None::<Scenario>);
    if scope_changed {
        current.set(None);
    }
    use_effect(move || {
        let want = picked.read().clone();
        let next = match (*record.read()).as_ref() {
            Some(Ok(Some(scenario))) if want.as_ref() == Some(&scenario.id) => {
                Some(scenario.clone())
            }
            _ => None,
        };
        current.set(next);
    });
    let got_cancel = cancel_done.read();
    let cancel_intent_now = cancel_intent.read().clone();
    let cancel_mine = cancel_intent_now
        .as_ref()
        .zip(want.as_ref())
        .is_some_and(|(intent, selected)| intent.id == *selected);
    let (cancel_receipt, cancel_error) = if cancel_mine {
        match (*got_cancel).as_ref() {
            Some(Some(Ok(done)))
                if cancel_intent_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status == "cancelled"
                }) =>
            {
                (Some(done.clone()), None)
            }
            Some(Some(Ok(_))) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "planning scenario command result does not match the submitted change"
                        .to_owned(),
                )),
            ),
            Some(Some(Err(error))) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let cancel_busy = cancel_intent.read().is_some() && (*got_cancel).is_none();
    let cancel_uncertain = cancel_busy || cancel_error.as_ref().is_some_and(ambiguous);
    let got_calc = calc_done.read();
    let (calc_receipt, calc_error) = match ((*got_calc).as_ref(), calc_intent.read().clone()) {
        (Some(Some(Ok(done))), Some(_))
            if done.status == "calculated" && done.version == 1 =>
        {
            (Some(done.clone()), None)
        }
        (Some(Some(Ok(_))), Some(_)) => (
            None,
            Some(ManufacturingError::Unavailable(
                "planning scenario command result does not match the submitted change".to_owned(),
            )),
        ),
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let calc_busy = calc_intent.read().is_some() && (*got_calc).is_none();
    let calc_uncertain = calc_busy || calc_error.as_ref().is_some_and(ambiguous);
    let created_id = calc_receipt.as_ref().map(|done| done.id.clone()).unwrap_or_default();
    let cancel_reason_now = cancel_reason.read().clone();
    let cancel_problem_now = cancel_problem.read().clone();
    let calc_problem_now = calc_problem.read().clone();
    let form_now = form_open.read().clone();
    let warehouse_now = c_warehouse.read().clone();
    let demand_now = c_demand.read().clone();
    let due_now = c_due.read().clone();
    let start_now = c_start.read().clone();
    let capacity_now = c_capacity.read().clone();
    let compare_now = c_compare.read().clone();
    let compare_value_now = compare_now.clone().unwrap_or_default();
    let compare_spec_ready = c_spec.read().is_some();
    let spec_now = c_spec.read().clone();
    let spec_value_now = spec_now.clone().unwrap_or_default();
    let compare_spec_now = spec_value_now.clone();
    let got_specs = specs.read();
    let retry_specs = Callback::new(move |_: ()| {
        let mut r = specs;
        r.restart();
    });
    let retry_cancel = Callback::new(move |_: ()| {
        cancel_problem.set(None);
        let mut r = cancel_done;
        r.restart();
        let mut d = record;
        d.restart();
        let mut e = detail;
        e.restart();
        let mut l = list;
        l.restart();
    });
    let retry_calc = Callback::new(move |_: ()| {
        calc_problem.set(None);
        let mut r = calc_done;
        r.restart();
        let mut l = list;
        l.restart();
    });
    let got_recs = recs.read();
    let got_rec_done = rec_done.read();
    let rec_intent_now = rec_intent.read().clone();
    let rec_mine = rec_intent_now.as_ref().is_some_and(|intent| {
        want.as_ref().is_some_and(|selected| {
            matches!(view((*got_recs).as_ref()), View::Ready(page) if page.items.iter().any(|rec| rec.id == intent.id && rec.scenario_id == *selected))
        })
    });
    let (rec_receipt, rec_error) = if rec_mine {
        match (*got_rec_done).as_ref() {
            Some(Some(Ok(done)))
                if rec_intent_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status
                            == match intent.action.as_str() {
                                "approve" => "approved",
                                "reject" => "rejected",
                                _ => "",
                            }
                }) =>
            {
                (Some(done.clone()), None)
            }
            Some(Some(Ok(_))) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "recommendation command result does not match the submitted change".to_owned(),
                )),
            ),
            Some(Some(Err(error))) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let rec_busy = rec_intent.read().is_some() && (*got_rec_done).is_none();
    let retry_recs = Callback::new(move |_: ()| {
        let mut r = recs;
        r.restart();
    });
    let retry_rec_review = Callback::new(move |_: ()| {
        rec_problem.set(None);
        let mut r = rec_done;
        r.restart();
        let mut d = recs;
        d.restart();
        let mut e = record;
        e.restart();
        let mut l = list;
        l.restart();
    });
    let rec_restart = Callback::new(move |_: ()| {
        let mut r = rec_done;
        r.restart();
    });
    let reload_rec = Callback::new(move |_: ()| {
        rec_intent.set(None);
        rec_key.set(String::new());
        rec_reason.set(String::new());
        rec_problem.set(None);
        let mut r = rec_done;
        r.restart();
        let mut d = recs;
        d.restart();
        let mut e = record;
        e.restart();
        let mut l = list;
        l.restart();
    });
    let o_track = rec_receipt.as_ref().and_then(|done| done.order_id.clone());
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Planning scenarios", &holding_slug)}
            { resource_panel(port.clone()) }
            section { class: "mfg-card", aria_label: "Planning scenarios",
                h2 { class: "mfg-h2", "Planning scenarios" }
                if scenario_list_ready(list_error.as_ref(), waiting) {
                    if let Some(note) = create_note(&list_access, "planning scenarios") {
                        p { class: "mfg-muted", "{note}" }
                    }
                }
                if list_access.can_write() {
                div { class: "mfg-actions",
                    button {
                        class: "mfg-btn",
                        type: "button",
                        onclick: move |_| {
                            if !calc_uncertain {
                                calc_intent.set(None);
                                match mint() {
                                    Some(fresh) => {
                                        calc_key.set(fresh);
                                        calc_problem.set(None);
                                    }
                                    None => {
                                        calc_key.set(String::new());
                                        calc_problem.set(Some(NONCE_TEXT.to_owned()));
                                    }
                                }
                            }
                            form_open.set(true);
                        },
                        "New planning scenario"
                    }
                }
                }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "mfg-empty",
                        p { class: "mfg-empty-title", "No planning scenarios yet" }
                        p { class: "mfg-muted", "New planning scenarios will appear here as soon as they arrive." }
                    }
                }
                div { class: "mfg-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "mfg-row mfg-row-active" } else { "mfg-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "mfg-row-title", "{row.title}" }
                                span { class: "mfg-row-sub", "{row.sub}" }
                            }
                            span { class: "mfg-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "mfg-card", aria_label: "Planning scenario record",
                    h2 { class: "mfg-h2", "Planning scenario {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Fail(error) if !record.pending() => fail_block(error, retry_record),
                        View::Fail(_) => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Ready(Some(scenario)) if scenario.id == *id => rsx! {
                            {scenario_detail(scenario)}
                            match (*got_detail).as_ref() {
                                Some(Some(Ok(detail))) if detail.scenario_id == scenario.id => scenario_shortages(detail),
                                Some(Some(Err(error))) if scenario_detail_denied(error) && !detail.pending() => fail_block(error, retry_detail),
                                Some(Some(Err(_))) | Some(Some(Ok(_))) => scenario_shortages_note(),
                                _ => rsx! { p { class: "mfg-muted", "Loading shortages…" } },
                            }
                            match view((*got_recs).as_ref()) {
                                View::Wait => rsx! { p { class: "mfg-muted", "Loading recommendations…" } },
                                View::Fail(error) if !recs.pending() => fail_block(error, retry_recs),
                                View::Fail(_) => rsx! { p { class: "mfg-muted", "Loading recommendations…" } },
                                View::Ready(page) => rsx! {
                                    for rec in recommendations_for(page, &scenario.id) {
                                        {recommendation_panel(rec, list_access.clone(), rec_reason, rec_intent, rec_key, rec_problem, rec_receipt.clone(), rec_error.clone(), rec_busy, rec_busy || rec_error.as_ref().is_some_and(ambiguous), rec_done, reload_rec, retry_rec_review, rec_restart)}
                                    }
                                    if recommendations_for(page, &scenario.id).is_empty() {
                                        p { class: "mfg-muted", "No recommendation for this scenario yet." }
                                    }
                                },
                            }
                            if let Some(note) = scenario_cancel_note(&list_access, &scenario.state) {
                                p { class: "mfg-muted", "{note}" }
                            }
                            if can_cancel(&scenario.state) && list_access.can_write() {
                                div { class: "mfg-review",
                                    label { class: "mfg-label", for: "mfg-cancel-reason",
                                        "Cancellation reason"
                                        input {
                                            id: "mfg-cancel-reason",
                                            class: "mfg-input",
                                            disabled: cancel_busy || cancel_uncertain,
                                            value: "{cancel_reason_now}",
                                            oninput: move |event| cancel_reason.set(event.value()),
                                        }
                                    }
                                    p { class: "mfg-muted",
                                        "Cancelling version {scenario.version}. Only the planner or a reviewer can cancel a calculated scenario."
                                    }
                                    if let Some(message) = &cancel_problem_now {
                                        p { class: "mfg-error", role: "alert", "{message}" }
                                    }
                                    if let Some(error) = &cancel_error {
                                        {fail_block(error, retry_cancel)}
                                    }
                                        if can_discard(cancel_error.as_ref(), cancel_busy) {
                                            {discard_block(Callback::new(move |_: ()| {
                                                clear_hold(cancel_intent, cancel_key, cancel_problem);
                                                let mut r = cancel_done;
                                                r.restart();
                                            }))}
                                        }
                                    if let Some(done) = &cancel_receipt {
                                        div { class: "mfg-done", role: "status",
                                            p { class: "mfg-empty-title", "Scenario cancelled" }
                                            p { class: "mfg-muted",
                                                "Scenario is now {done.status} at version {done.version}."
                                            }
                                            button {
                                                class: "mfg-btn mfg-btn-ghost",
                                                type: "button",
                                                onclick: move |_| {
                                                    cancel_intent.set(None);
                                                    cancel_key.set(String::new());
                                                    cancel_reason.set(String::new());
                                                    cancel_problem.set(None);
                                                    let mut r = cancel_done;
                                                    r.restart();
                                                    let mut d = record;
                                                    d.restart();
                                                    let mut e = detail;
                                                    e.restart();
                                                    let mut l = list;
                                                    l.restart();
                                                },
                                                "Reload record"
                                            }
                                        }
                                    } else {
                                        div { class: "mfg-actions",
                                            button {
                                                class: "mfg-btn mfg-btn-ghost",
                                                type: "button",
                                                disabled: cancel_busy,
                                                onclick: move |_| {
                                                    let Some(current) = current.read().clone() else {
                                                        return;
                                                    };
                                                    let picked_now = picked.read().clone();
                                                    if picked_now.as_ref() != Some(&current.id) {
                                                        return;
                                                    }
                                                    if !reason_ok(&cancel_reason.read()) {
                                                        cancel_problem.set(Some(
                                                            "Give a cancellation reason of at least 3 characters.".to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                    cancel_problem.set(None);
                                                    let prior = cancel_intent.read().clone();
                                                    let reason = cancel_reason.read().trim().to_owned();
                                                    let wanted = CancelIntent {
                                                        id: current.id.clone(),
                                                        version: current.version,
                                                        reason,
                                                    };
                                                    let held_key = cancel_key.read().clone();
                                                    let decision =
                                                        hold_decision(&prior, &wanted, &held_key, live_uncertain(cancel_uncertain, cancel_done.pending()));
                                                    let reuse = decision == HoldDecision::Reuse;
                                                    match decision {
                                                        HoldDecision::Blocked => {
                                                            cancel_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                            return;
                                                        }
                                                        HoldDecision::Fresh => match mint() {
                                                            Some(fresh) => cancel_key.set(fresh),
                                                            None => {
                                                                cancel_problem.set(Some(NONCE_TEXT.to_owned()));
                                                                return;
                                                            }
                                                        },
                                                        HoldDecision::Reuse => {}
                                                    }
                                                    cancel_intent.set(Some(wanted));
                                                    if reuse {
                                                        let mut r = cancel_done;
                                                        r.restart();
                                                    }
                                                },
                                                "Cancel scenario"
                                            }
                                        }
                                    }
                                }
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Ready(None) => not_found("Planning scenario not found"),
                    }
                }
            }
            { OrderPanel(port.clone(), None, o_track.clone(), true, list_access.clone()) }
            if form_now {
                button {
                    class: "mfg-scrim",
                    type: "button",
                    aria_label: "Close new planning scenario",
                    onclick: move |_| {
                        form_open.set(false);
                        calc_problem.set(None);
                    },
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            form_open.set(false);
                            calc_problem.set(None);
                        }
                    },
                }
                section { class: "mfg-drawer", role: "dialog", aria_modal: "true", aria_label: "New planning scenario",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            form_open.set(false);
                            calc_problem.set(None);
                        }
                    },
                    div { class: "mfg-drawer-head",
                        h2 { class: "mfg-h2", "New planning scenario" }
                        button {
                            class: "mfg-btn mfg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                form_open.set(false);
                                calc_problem.set(None);
                            },
                            "Close"
                        }
                    }
                    p { class: "mfg-muted", "Calculates shortages and a recommendation for an approved specification. Saving works only with planning write access." }
                    label { class: "mfg-label", for: "mfg-calc-warehouse",
                        "Warehouse id"
                        input {
                            id: "mfg-calc-warehouse",
                            class: "mfg-input",
                            autofocus: true,
                            disabled: calc_busy || calc_uncertain,
                            value: "{warehouse_now}",
                            oninput: move |event| c_warehouse.set(event.value()),
                        }
                    }
                    match view((*got_specs).as_ref()) {
                        View::Wait => rsx! { p { class: "mfg-muted", "Loading specifications…" } },
                        View::Fail(error) => fail_block(error, retry_specs),
                        View::Ready(page) => rsx! {
                            label { class: "mfg-label", for: "mfg-calc-spec",
                                "Approved specification"
                                select {
                                    id: "mfg-calc-spec",
                                    class: "mfg-input",
                                    disabled: calc_busy || calc_uncertain,
                                    value: "{spec_value_now}",
                                    onchange: move |event| {
                                        let chosen = event.value();
                                        c_compare.set(None);
                                        if chosen.is_empty() {
                                            c_spec.set(None);
                                        } else {
                                            c_spec.set(Some(chosen));
                                        }
                                    },
                                    option { value: "", "Choose an approved specification" }
                                    for spec in approved_specs(page) {
                                        option { key: "{spec.id}", value: "{spec.id}", "{spec.name} · v{spec.version}" }
                                    }
                                }
                            }
                            if approved_specs(page).is_empty() {
                                p { class: "mfg-muted", "No approved specifications yet. Approve a specification first, then calculate a scenario." }
                            }
                        },
                    }
                    label { class: "mfg-label", for: "mfg-calc-demand",
                        "Demand quantity"
                        input {
                            id: "mfg-calc-demand",
                            class: "mfg-input",
                            disabled: calc_busy || calc_uncertain,
                            value: "{demand_now}",
                            oninput: move |event| c_demand.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-calc-due",
                        "Due date"
                        input {
                            id: "mfg-calc-due",
                            class: "mfg-input",
                            disabled: calc_busy || calc_uncertain,
                            value: "{due_now}",
                            oninput: move |event| c_due.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-calc-start",
                        "Start date (optional)"
                        input {
                            id: "mfg-calc-start",
                            class: "mfg-input",
                            disabled: calc_busy || calc_uncertain,
                            value: "{start_now}",
                            oninput: move |event| c_start.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-calc-capacity",
                        "Capacity minutes (optional)"
                        input {
                            id: "mfg-calc-capacity",
                            class: "mfg-input",
                            disabled: calc_busy || calc_uncertain,
                            value: "{capacity_now}",
                            oninput: move |event| c_capacity.set(event.value()),
                        }
                    }
                    match view((*got).as_ref()) {
                        View::Wait => rsx! { p { class: "mfg-muted", "Loading scenarios…" } },
                        View::Fail(error) => fail_block(error, retry_list),
                        View::Ready(page) => rsx! {
                            label { class: "mfg-label", for: "mfg-calc-compare",
                                "Compare to (optional)"
                                select {
                                    id: "mfg-calc-compare",
                                    class: "mfg-input",
                                    disabled: calc_busy || calc_uncertain || !compare_spec_ready,
                                    value: "{compare_value_now}",
                                    onchange: move |event| {
                                        let chosen = event.value();
                                        if chosen.is_empty() {
                                            c_compare.set(None);
                                        } else {
                                            c_compare.set(Some(chosen));
                                        }
                                    },
                                    option { value: "", "No comparison" }
                                    for scenario in comparison_choices(page, &compare_spec_now) {
                                        option { key: "{scenario.id}", value: "{scenario.id}", "{scenario.id} · due {scenario.due_date}" }
                                    }
                                }
                            }
                            if compare_spec_ready && comparison_choices(page, &compare_spec_now).is_empty() {
                                p { class: "mfg-muted", "No loaded scenarios for this specification to compare with." }
                            }
                        },
                    }
                    if let Some(message) = &calc_problem_now {
                        p { class: "mfg-error", role: "alert", "{message}" }
                    }
                    if let Some(error) = &calc_error {
                        {fail_block(error, retry_calc)}
                    }
                        if can_discard(calc_error.as_ref(), calc_busy) {
                            {discard_block(Callback::new(move |_: ()| {
                                clear_hold(calc_intent, calc_key, calc_problem);
                                let mut r = calc_done;
                                r.restart();
                            }))}
                        }
                    if let Some(done) = &calc_receipt {
                        div { class: "mfg-done", role: "status",
                            p { class: "mfg-empty-title", "Scenario calculated" }
                            p { class: "mfg-muted",
                                "Scenario {done.id} is {done.status} at version {done.version}. Recommendation {done.recommendation_id} is feasible on {done.feasible_date} with {done.required_minutes} required minutes and {done.shortage_count} shortages."
                            }
                            if let Some(comparison) = &done.comparison {
                                p { class: "mfg-muted", "{comparison_text(comparison)}" }
                            }
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    onclick: move |_| {
                                        if !created_id.is_empty() {
                                            picked.set(Some(created_id.clone()));
                                        }
                                        form_open.set(false);
                                        calc_intent.set(None);
                                        calc_key.set(String::new());
                                        calc_problem.set(None);
                                        let mut r = calc_done;
                                        r.restart();
                                        let mut l = list;
                                        l.restart();
                                        let mut d = record;
                                        d.restart();
                                        let mut e = detail;
                                        e.restart();
                                    },
                                    "View scenario"
                                }
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        calc_intent.set(None);
                                        match mint() {
                                            Some(fresh) => {
                                                calc_key.set(fresh);
                                                calc_problem.set(None);
                                            }
                                            None => {
                                                calc_key.set(String::new());
                                                calc_problem.set(Some(NONCE_TEXT.to_owned()));
                                            }
                                        }
                                        let mut r = calc_done;
                                        r.restart();
                                    },
                                    "Calculate another"
                                }
                            }
                        }
                    } else {
                        button {
                            class: "mfg-btn",
                            type: "button",
                            disabled: calc_busy,
                            onclick: move |_| {
                                let v_warehouse = c_warehouse.read().clone();
                                let v_demand = c_demand.read().clone();
                                let v_due = c_due.read().clone();
                                let v_start = c_start.read().clone();
                                let v_capacity = c_capacity.read().clone();
                                let v_compare = c_compare.read().clone().unwrap_or_default();
                                let v_spec_id = c_spec.read().clone().unwrap_or_default();
                                let v_spec_version = match (*specs.read()).as_ref() {
                                    Some(Ok(page)) => find_spec(
                                        page,
                                        &v_spec_id,
                                    )
                                    .map(|spec| spec.version)
                                    .unwrap_or(0),
                                    _ => 0,
                                };
                                let compare_ok = match (*list.read()).as_ref() {
                                    Some(Ok(page)) => {
                                        comparison_pick_ok(page, &v_spec_id, &v_compare)
                                    }
                                    _ => v_compare.trim().is_empty(),
                                };
                                if !compare_ok {
                                    calc_problem.set(Some(
                                        "Choose a loaded scenario for the same specification to compare, or clear the comparison."
                                            .to_owned(),
                                    ));
                                    return;
                                }
                                match draft_calculate(
                                    &v_warehouse,
                                    &v_spec_id,
                                    v_spec_version,
                                    &v_demand,
                                    &v_due,
                                    &v_start,
                                    &v_capacity,
                                    &v_compare,
                                ) {
                                    Ok(draft) => {
                                        let prior = calc_intent.read().clone();
                                        let held_key = calc_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &draft, &held_key, live_uncertain(calc_uncertain, calc_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                calc_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => calc_key.set(fresh),
                                                None => {
                                                    calc_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        calc_intent.set(Some(draft));
                                        if reuse {
                                            let mut r = calc_done;
                                            r.restart();
                                        }
                                    }
                                    Err(message) => calc_problem.set(Some(message)),
                                }
                            },
                            "Calculate scenario"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ScenarioRecord(
    port: Arc<dyn ManufacturingPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut live = use_signal(|| (port.clone(), id.clone()));
    let access = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let out = p.access().await;
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let access_gate = access;
    let record = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let got_access = (*access_gate.read()).clone();
                let out = if want.is_empty() {
                    Ok(None)
                } else if matches!(got_access.as_ref(), Some(Ok(found)) if found.read) {
                    if pair_stale(&live, &p, &want) {
                        continue;
                    }
                    p.get_scenario(&want).await
                } else {
                    Ok(None)
                };
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let detail = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let got_access = (*access_gate.read()).clone();
                let out = if want.is_empty() {
                    Err(ManufacturingError::Invalid(
                        "planning scenario id is required".to_owned(),
                    ))
                } else if matches!(got_access.as_ref(), Some(Ok(found)) if found.read) {
                    if pair_stale(&live, &p, &want) {
                        continue;
                    }
                    p.scenario_detail(&want).await
                } else {
                    Err(ManufacturingError::Invalid(
                        "planning scenario detail is unavailable here".to_owned(),
                    ))
                };
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let recs = use_resource(move || {
        async move {
            loop {
                let (p, rec_want) = live.read().clone();
                let got_access = (*access_gate.read()).clone();
                let out = if rec_want.is_empty() {
                    Ok(RecommendationPage {
                        items: Vec::new(),
                        access: Access::none(),
                    })
                } else if matches!(got_access.as_ref(), Some(Ok(found)) if found.read) {
                    if pair_stale(&live, &p, &rec_want) {
                        continue;
                    }
                    p.list_scenario_recommendations(&rec_want).await
                } else {
                    Ok(RecommendationPage {
                        items: Vec::new(),
                        access: Access::none(),
                    })
                };
                if !pair_stale(&live, &p, &rec_want) {
                    break out;
                }
            }
        }
    });
    let mut rec_reason = use_signal(|| String::new());
    let mut rec_intent = use_signal(|| None::<RecIntent>);
    let mut rec_key = use_signal(|| String::new());
    let mut rec_problem = use_signal(|| None::<String>);
    let rec_done = use_resource(move || {
        async move {
            let cur = rec_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live.read().clone().0;
                    let key = rec_key.read().clone();
                    Some(
                        p.review_recommendation(
                            &intent.id,
                            &intent.action,
                            intent.version,
                            &intent.reason,
                            &key,
                        )
                        .await,
                    )
                }
                None => None,
            }
        }
    });
    let mut cancel_reason = use_signal(|| String::new());
    let mut cancel_intent = use_signal(|| None::<CancelIntent>);
    let mut cancel_key = use_signal(|| String::new());
    let mut cancel_problem = use_signal(|| None::<String>);
    let cancel_done = use_resource(move || {
        async move {
            let cur = cancel_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live.read().clone().0;
                    let key = cancel_key.read().clone();
                    Some(
                        p.cancel_scenario(&intent.id, intent.version, &intent.reason, &key)
                            .await,
                    )
                }
                None => None,
            }
        }
    });
    let scope_pending = pair_stale(&live, &port, &id);
    let held_uncertain = scope_pending && {
        let rec_now = rec_intent.read().clone();
        let cancel_now = cancel_intent.read().clone();
        held_scope_uncertain(
            rec_now.is_some(),
            !rec_key.read().is_empty(),
            rec_done.pending(),
            held_settled(&*rec_done.read(), |done| {
                rec_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status
                            == match intent.action.as_str() {
                                "approve" => "approved",
                                "reject" => "rejected",
                                _ => "",
                            }
                })
            }),
        ) || held_scope_uncertain(
            cancel_now.is_some(),
            !cancel_key.read().is_empty(),
            cancel_done.pending(),
            held_settled(&*cancel_done.read(), |done| {
                cancel_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status == "cancelled"
                })
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live.set((port.clone(), id.clone()));
        clear(record);
        clear(detail);
        clear(access);
        clear(recs);
        clear(rec_done);
        clear(cancel_done);
        rec_reason.set(String::new());
        rec_intent.set(None);
        rec_key.set(String::new());
        rec_problem.set(None);
        cancel_reason.set(String::new());
        cancel_intent.set(None);
        cancel_key.set(String::new());
        cancel_problem.set(None);
    }
    let got = record.read();
    let got_detail = detail.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut d = detail;
        d.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut d = detail;
        d.restart();
    });
    let mut current = use_signal(|| None::<Scenario>);
    if scope_changed {
        current.set(None);
    }
    use_effect(move || {
        let want = live.read().clone().1;
        let next = match (*record.read()).as_ref() {
            Some(Ok(Some(scenario))) if scenario.id == want => Some(scenario.clone()),
            _ => None,
        };
        current.set(next);
    });
    let got_cancel = cancel_done.read();
    let (cancel_receipt, cancel_error) =
        match ((*got_cancel).as_ref(), cancel_intent.read().clone()) {
            (Some(Some(Ok(done))), Some(intent))
                if done.id == intent.id
                    && intent.version.checked_add(1) == Some(done.version)
                    && done.status == "cancelled" =>
            {
                (Some(done.clone()), None)
            }
            (Some(Some(Ok(_))), Some(_)) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "planning scenario command result does not match the submitted change"
                        .to_owned(),
                )),
            ),
            (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let cancel_busy = cancel_intent.read().is_some() && (*got_cancel).is_none();
    let cancel_uncertain = cancel_busy || cancel_error.as_ref().is_some_and(ambiguous);
    let cancel_reason_now = cancel_reason.read().clone();
    let cancel_problem_now = cancel_problem.read().clone();
    let retry_cancel = Callback::new(move |_: ()| {
        cancel_problem.set(None);
        let mut r = cancel_done;
        r.restart();
        let mut d = record;
        d.restart();
        let mut e = detail;
        e.restart();
    });
    let got_recs = recs.read();
    let got_rec_done = rec_done.read();
    let rec_intent_now = rec_intent.read().clone();
    let rec_mine = rec_intent_now.as_ref().is_some_and(|intent| {
        matches!(view((*got_recs).as_ref()), View::Ready(page) if page.items.iter().any(|rec| rec.id == intent.id && rec.scenario_id == id))
    });
    let (rec_receipt, rec_error) = if rec_mine {
        match ((*got_rec_done).as_ref(), &rec_intent_now) {
            (Some(Some(Ok(done))), Some(intent))
                if done.id == intent.id
                    && intent.version.checked_add(1) == Some(done.version)
                    && done.status
                        == match intent.action.as_str() {
                            "approve" => "approved",
                            "reject" => "rejected",
                            _ => "",
                        } =>
            {
                (Some(done.clone()), None)
            }
            (Some(Some(Ok(_))), Some(_)) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "recommendation command result does not match the submitted change".to_owned(),
                )),
            ),
            (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let rec_busy = rec_intent.read().is_some() && (*got_rec_done).is_none();
    let retry_recs = Callback::new(move |_: ()| {
        let mut r = recs;
        r.restart();
    });
    let retry_rec_review = Callback::new(move |_: ()| {
        rec_problem.set(None);
        let mut r = rec_done;
        r.restart();
        let mut d = recs;
        d.restart();
        let mut e = record;
        e.restart();
    });
    let rec_restart = Callback::new(move |_: ()| {
        let mut r = rec_done;
        r.restart();
    });
    let reload_rec = Callback::new(move |_: ()| {
        rec_intent.set(None);
        rec_key.set(String::new());
        rec_reason.set(String::new());
        rec_problem.set(None);
        let mut r = rec_done;
        r.restart();
        let mut d = recs;
        d.restart();
        let mut e = record;
        e.restart();
    });
    let got_access = access.read();
    let access_now = match (*got_access).as_ref() {
        Some(Ok(access)) => access.clone(),
        _ => Access::none(),
    };
    let rec_track = rec_receipt.as_ref().and_then(|done| done.order_id.clone());
    let matched = !scope_changed
        && match (*got).as_ref() {
            Some(Ok(Some(scenario))) => {
                scenario_record_matches(Some(scenario.id.as_str()), &id)
            }
            _ => false,
        };
    let access_pending = access.pending();
    let access_error = if access_pending {
        None
    } else {
        access_failure((*got_access).as_ref())
    };
    let retry_access = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut d = detail;
        d.restart();
        let mut a = access;
        a.restart();
    });
    let access_read = matches!((*got_access).as_ref(), Some(Ok(found)) if found.read);
    let access_denied = matches!((*got_access).as_ref(), Some(Ok(found)) if !found.read);
    let data_visible =
        record_data_visible(matched, (*got_access).as_ref(), access_pending) && access_read;
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Planning scenario", &holding_slug)}
            section { class: "mfg-card", aria_label: "Planning scenario record",
                match view(if scope_changed { None } else { (*got).as_ref() }) {
                    View::Wait => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Fail(error) if scenario_record_denied(error) => rsx! {
                        p { class: "mfg-error", role: "alert", "This record is unavailable in your current work scope." }
                    },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(scenario)) if data_visible => rsx! {
                        {scenario_detail(scenario)}
                        match view((*got_detail).as_ref()) {
                            View::Ready(detail) if detail.scenario_id == scenario.id => scenario_shortages(detail),
                            View::Fail(error) if scenario_detail_denied(error) && !detail.pending() => fail_block(error, retry_detail),
                            View::Ready(_) | View::Fail(_) => scenario_shortages_note(),
                            View::Wait => rsx! { p { class: "mfg-muted", "Loading shortages…" } },
                        }
                        match view((*got_recs).as_ref()) {
                            View::Wait => rsx! { p { class: "mfg-muted", "Loading recommendations…" } },
                            View::Fail(error) if !recs.pending() => fail_block(error, retry_recs),
                            View::Fail(_) => rsx! { p { class: "mfg-muted", "Loading recommendations…" } },
                            View::Ready(page) => rsx! {
                                for rec in recommendations_for(page, &scenario.id) {
                                    {recommendation_panel(rec, access_now.clone(), rec_reason, rec_intent, rec_key, rec_problem, rec_receipt.clone(), rec_error.clone(), rec_busy, rec_busy || rec_error.as_ref().is_some_and(ambiguous), rec_done, reload_rec, retry_rec_review, rec_restart)}
                                }
                                if recommendations_for(page, &scenario.id).is_empty() {
                                    p { class: "mfg-muted", "No recommendation for this scenario yet." }
                                }
                            },
                        }
                        if let Some(note) = scenario_cancel_note(&access_now, &scenario.state) {
                            p { class: "mfg-muted", "{note}" }
                        }
                        if can_cancel(&scenario.state) && access_now.can_write() {
                            div { class: "mfg-review",
                                label { class: "mfg-label", for: "mfg-record-cancel-reason",
                                    "Cancellation reason"
                                    input {
                                        id: "mfg-record-cancel-reason",
                                        class: "mfg-input",
                                        disabled: cancel_busy || cancel_uncertain,
                                        value: "{cancel_reason_now}",
                                        oninput: move |event| cancel_reason.set(event.value()),
                                    }
                                }
                                p { class: "mfg-muted",
                                    "Cancelling version {scenario.version}. Only the planner or a reviewer can cancel a calculated scenario."
                                }
                                if let Some(message) = &cancel_problem_now {
                                    p { class: "mfg-error", role: "alert", "{message}" }
                                }
                                if let Some(error) = &cancel_error {
                                    {fail_block(error, retry_cancel)}
                                }
                                    if can_discard(cancel_error.as_ref(), cancel_busy) {
                                        {discard_block(Callback::new(move |_: ()| {
                                            clear_hold(cancel_intent, cancel_key, cancel_problem);
                                            let mut r = cancel_done;
                                            r.restart();
                                        }))}
                                    }
                                if let Some(done) = &cancel_receipt {
                                    div { class: "mfg-done", role: "status",
                                        p { class: "mfg-empty-title", "Scenario cancelled" }
                                        p { class: "mfg-muted",
                                            "Scenario is now {done.status} at version {done.version}."
                                        }
                                        button {
                                            class: "mfg-btn mfg-btn-ghost",
                                            type: "button",
                                            onclick: move |_| {
                                                cancel_intent.set(None);
                                                cancel_key.set(String::new());
                                                cancel_reason.set(String::new());
                                                cancel_problem.set(None);
                                                let mut r = cancel_done;
                                                r.restart();
                                                let mut d = record;
                                                d.restart();
                                                let mut e = detail;
                                                e.restart();
                                            },
                                            "Reload record"
                                        }
                                    }
                                } else {
                                    div { class: "mfg-actions",
                                        button {
                                            class: "mfg-btn mfg-btn-ghost",
                                            type: "button",
                                            disabled: cancel_busy,
                                            onclick: move |_| {
                                                let Some(current) = current.read().clone() else {
                                                    return;
                                                };
                                                let live_now = live.read().clone();
                                                if live_now.1 != current.id {
                                                    return;
                                                }
                                                if !reason_ok(&cancel_reason.read()) {
                                                    cancel_problem.set(Some(
                                                        "Give a cancellation reason of at least 3 characters.".to_owned(),
                                                    ));
                                                    return;
                                                }
                                                cancel_problem.set(None);
                                                let prior = cancel_intent.read().clone();
                                                let reason = cancel_reason.read().trim().to_owned();
                                                let wanted = CancelIntent {
                                                    id: current.id.clone(),
                                                    version: current.version,
                                                    reason,
                                                };
                                                let held_key = cancel_key.read().clone();
                                                let decision =
                                                    hold_decision(&prior, &wanted, &held_key, live_uncertain(cancel_uncertain, cancel_done.pending()));
                                                let reuse = decision == HoldDecision::Reuse;
                                                match decision {
                                                    HoldDecision::Blocked => {
                                                        cancel_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                        return;
                                                    }
                                                    HoldDecision::Fresh => match mint() {
                                                        Some(fresh) => cancel_key.set(fresh),
                                                        None => {
                                                            cancel_problem.set(Some(NONCE_TEXT.to_owned()));
                                                            return;
                                                        }
                                                    },
                                                    HoldDecision::Reuse => {}
                                                }
                                                cancel_intent.set(Some(wanted));
                                                if reuse {
                                                    let mut r = cancel_done;
                                                    r.restart();
                                                }
                                            },
                                            "Cancel scenario"
                                        }
                                    }
                                }
                            }
                        }
                    },
                    View::Ready(Some(_)) if matched && !access_pending => rsx! {},
                    View::Ready(Some(_)) => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Ready(None) if access_pending => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Ready(None) if access_error.is_some() => rsx! {},
                    View::Ready(None) if access_denied => rsx! {
                        p { class: "mfg-error", role: "alert", "This record is unavailable in your current work scope." }
                    },
                    View::Ready(None) if access_read => not_found("Planning scenario not found"),
                    View::Ready(None) => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                }
            }
            if let Some(error) = &access_error {
                { fail_block(error, retry_access) }
            }
            if data_visible {
                { OrderPanel(port.clone(), None, rec_track.clone(), true, access_now.clone()) }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ScenarioRecordSection(
    port: Arc<dyn ManufacturingPort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if scenario_record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "mfg-root",
                style { "{CSS}" }
                {head("Planning scenario", &holding_slug)}
                section { class: "mfg-card", aria_label: "Planning scenario record",
                    {not_found("Planning scenario not found")}
                }
            }
        }
    } else {
        ScenarioRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn RecommendationRecord(
    port: Arc<dyn ManufacturingPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut live = use_signal(|| (port.clone(), id.clone()));
    let access = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let out = p.access().await;
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let access_gate = access;
    let record = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let got_access = (*access_gate.read()).clone();
                let out = if want.is_empty() {
                    Ok(None)
                } else if matches!(got_access.as_ref(), Some(Ok(found)) if found.read) {
                    if pair_stale(&live, &p, &want) {
                        continue;
                    }
                    p.get_recommendation(&want).await
                } else {
                    Ok(None)
                };
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let mut rec_reason = use_signal(|| String::new());
    let mut rec_intent = use_signal(|| None::<RecIntent>);
    let mut rec_key = use_signal(|| String::new());
    let mut rec_problem = use_signal(|| None::<String>);
    let rec_done = use_resource(move || {
        async move {
            let cur = rec_intent.read().clone();
            match cur {
                Some(intent) => {
                    let p = live.read().clone().0;
                    let key = rec_key.read().clone();
                    Some(
                        p.review_recommendation(
                            &intent.id,
                            &intent.action,
                            intent.version,
                            &intent.reason,
                            &key,
                        )
                        .await,
                    )
                }
                None => None,
            }
        }
    });
    let scope_pending = pair_stale(&live, &port, &id);
    let held_uncertain = scope_pending && {
        let rec_now = rec_intent.read().clone();
        held_scope_uncertain(
            rec_now.is_some(),
            !rec_key.read().is_empty(),
            rec_done.pending(),
            held_settled(&*rec_done.read(), |done| {
                rec_now.as_ref().is_some_and(|intent| {
                    done.id == intent.id
                        && intent.version.checked_add(1) == Some(done.version)
                        && done.status
                            == match intent.action.as_str() {
                                "approve" => "approved",
                                "reject" => "rejected",
                                _ => "",
                            }
                })
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live.set((port.clone(), id.clone()));
        clear(record);
        clear(access);
        clear(rec_done);
        rec_reason.set(String::new());
        rec_intent.set(None);
        rec_key.set(String::new());
        rec_problem.set(None);
    }
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut a = access;
        a.restart();
    });
    let got_rec_done = rec_done.read();
    let rec_intent_now = rec_intent.read().clone();
    let loaded_id = match (*got).as_ref() {
        Some(Ok(Some(rec))) => Some(rec.id.clone()),
        _ => None,
    };
    let rec_mine = rec_intent_now.as_ref().is_some_and(|intent| {
        loaded_id
            .as_deref()
            .is_some_and(|loaded| recommendation_matches(Some(loaded), &intent.id))
    });
    let (rec_receipt, rec_error) = if rec_mine {
        match ((*got_rec_done).as_ref(), &rec_intent_now) {
            (Some(Some(Ok(done))), Some(intent))
                if done.id == intent.id
                    && intent.version.checked_add(1) == Some(done.version)
                    && done.status
                        == match intent.action.as_str() {
                            "approve" => "approved",
                            "reject" => "rejected",
                            _ => "",
                        } =>
            {
                (Some(done.clone()), None)
            }
            (Some(Some(Ok(_))), Some(_)) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "recommendation command result does not match the submitted change"
                        .to_owned(),
                )),
            ),
            (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let rec_busy = rec_intent.read().is_some() && (*got_rec_done).is_none();
    let retry_rec_review = Callback::new(move |_: ()| {
        rec_problem.set(None);
        let mut r = rec_done;
        r.restart();
        let mut d = record;
        d.restart();
    });
    let rec_restart = Callback::new(move |_: ()| {
        let mut r = rec_done;
        r.restart();
    });
    let reload_rec = Callback::new(move |_: ()| {
        rec_intent.set(None);
        rec_key.set(String::new());
        rec_reason.set(String::new());
        rec_problem.set(None);
        let mut r = rec_done;
        r.restart();
        let mut d = record;
        d.restart();
    });
    let got_access = access.read();
    let access_now = match (*got_access).as_ref() {
        Some(Ok(access)) => access.clone(),
        _ => Access::none(),
    };
    let access_pending = access.pending();
    let access_error = if access_pending {
        None
    } else {
        access_failure((*got_access).as_ref())
    };
    let retry_access = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut a = access;
        a.restart();
    });
    let matched = !scope_changed
        && match (*got).as_ref() {
            Some(Ok(Some(rec))) => recommendation_matches(Some(rec.id.as_str()), &id),
            _ => false,
        };
    let data_visible = matched
        && !access_pending
        && matches!((*got_access).as_ref(), Some(Ok(found)) if found.read);
    let access_read = matches!((*got_access).as_ref(), Some(Ok(found)) if found.read);
    let access_denied = matches!((*got_access).as_ref(), Some(Ok(found)) if !found.read);
    let rec_track = rec_receipt.as_ref().and_then(|done| done.order_id.clone());
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Planning recommendation", &holding_slug)}
            section { class: "mfg-card", aria_label: "Planning recommendation record",
                match view(if scope_changed { None } else { (*got).as_ref() }) {
                    View::Wait => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(rec)) if data_visible => rsx! {
                        {recommendation_panel(rec.clone(), access_now.clone(), rec_reason, rec_intent, rec_key, rec_problem, rec_receipt.clone(), rec_error.clone(), rec_busy, rec_busy || rec_error.as_ref().is_some_and(ambiguous), rec_done, reload_rec, retry_rec_review, rec_restart)}
                    },
                    View::Ready(Some(_)) if matched && !access_pending => rsx! {},
                    View::Ready(Some(_)) => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Ready(None) if access_pending => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Ready(None) if access_error.is_some() => rsx! {},
                    View::Ready(None) if access_denied => rsx! {
                        p { class: "mfg-error", role: "alert", "This record is unavailable in your current work scope." }
                    },
                    View::Ready(None) if access_read => not_found("Planning recommendation not found"),
                    View::Ready(None) => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                }
            }
            if let Some(error) = &access_error {
                { fail_block(error, retry_access) }
            }
            if data_visible {
                { OrderPanel(port.clone(), None, rec_track.clone(), true, access_now.clone()) }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn OrderRecord(
    port: Arc<dyn ManufacturingPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut live = use_signal(|| (port.clone(), id.clone()));
    let access = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let out = p.access().await;
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let access_gate = access;
    let record = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let got_access = (*access_gate.read()).clone();
                let out = if want.is_empty() {
                    Ok(None)
                } else if matches!(got_access.as_ref(), Some(Ok(found)) if found.read) {
                    if pair_stale(&live, &p, &want) {
                        continue;
                    }
                    p.order_detail(&want).await.map(Some)
                } else {
                    Ok(None)
                };
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let scope_changed = pair_stale(&live, &port, &id);
    if scope_changed {
        live.set((port.clone(), id.clone()));
        clear(record);
        clear(access);
    }
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut a = access;
        a.restart();
    });
    let got_access = access.read();
    let access_now = match (*got_access).as_ref() {
        Some(Ok(access)) => access.clone(),
        _ => Access::none(),
    };
    let access_pending = access.pending();
    let access_error = if access_pending {
        None
    } else {
        order_access_failure((*got_access).as_ref())
    };
    let retry_access = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut a = access;
        a.restart();
    });
    let matched = !scope_changed
        && match (*got).as_ref() {
            Some(Ok(Some(detail))) => order_record_matches(Some(detail.order.id.as_str()), &id),
            _ => false,
        };
    let data_visible =
        order_record_data_visible(matched, (*got_access).as_ref(), access_pending);
    let access_read = matches!((*got_access).as_ref(), Some(Ok(found)) if found.read);
    let access_denied = matches!((*got_access).as_ref(), Some(Ok(found)) if !found.read);
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Work order", &holding_slug)}
            section { class: "mfg-card", aria_label: "Work order record",
                match view(if scope_changed { None } else { (*got).as_ref() }) {
                    View::Wait => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Fail(error) if order_record_denied(error) => rsx! {
                        p { class: "mfg-error", role: "alert", "This record is unavailable in your current work scope." }
                    },
                    View::Fail(error) if *error == ManufacturingError::NotFound && access_read => not_found("Work order not found"),
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) if data_visible => rsx! {
                        {order_detail(&detail.order)}
                    },
                    View::Ready(Some(_)) if matched && !access_pending => rsx! {},
                    View::Ready(Some(_)) => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Ready(None) if access_pending => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                    View::Ready(None) if access_error.is_some() => rsx! {},
                    View::Ready(None) if access_denied => rsx! {
                        p { class: "mfg-error", role: "alert", "This record is unavailable in your current work scope." }
                    },
                    View::Ready(None) if access_read => not_found("Work order not found"),
                    View::Ready(None) => rsx! { p { class: "mfg-muted", { "Loading…" } } },
                }
            }
            if matched && access_pending {
                p { class: "mfg-muted", { "Loading…" } }
            }
            if let Some(error) = &access_error {
                { fail_block(error, retry_access) }
            }
            if matched && !access_pending {
                if access_read {
                    { OrderPanel(port.clone(), Some(id.clone()), None, false, access_now.clone()) }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn OrderRecordSection(
    port: Arc<dyn ManufacturingPort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if order_record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "mfg-root",
                style { "{CSS}" }
                {head("Work order", &holding_slug)}
                section { class: "mfg-card", aria_label: "Work order record",
                    {not_found("Work order not found")}
                }
            }
        }
    } else {
        OrderRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn OrderList(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_orders().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let record = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let want = picked.read().clone();
                let out = match want.clone() {
                    Some(id) => p.order_detail(&id).await.map(Some),
                    None => Ok(None),
                };
                if !pick_stale(&live_port, &p, &picked, &want) {
                    break out;
                }
            }
        }
    });
    let scope_changed = port_stale(&live_port, &port);
    if scope_changed {
        live_port.set(port.clone());
        clear(list);
        clear(record);
        picked.set(None);
    }
    let got = list.read();
    let (rows, list_error, list_access) = match view((*got).as_ref()) {
        View::Ready(page) => (order_rows(page), None, page.access.clone()),
        View::Fail(error) => (Vec::new(), Some(error.clone()), Access::none()),
        View::Wait => (Vec::new(), None, Access::none()),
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
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Manufacturing orders", &holding_slug)}
            section { class: "mfg-card", aria_label: "Manufacturing orders",
                h2 { class: "mfg-h2", "Manufacturing orders" }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "mfg-empty",
                        p { class: "mfg-empty-title", "No work orders yet" }
                        p { class: "mfg-muted", "Work orders created from approved recommendations will appear here as soon as they arrive." }
                    }
                }
                div { class: "mfg-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "mfg-row mfg-row-active" } else { "mfg-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "mfg-row-title", "{row.title}" }
                                span { class: "mfg-row-sub", "{row.sub}" }
                            }
                            span { class: "mfg-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "mfg-card", aria_label: "Work order record",
                    h2 { class: "mfg-h2", "Work order {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Fail(error) if *error == ManufacturingError::NotFound && !record.pending() => not_found("Work order not found"),
                        View::Fail(error) if !record.pending() => fail_block(error, retry_record),
                        View::Fail(_) => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Ready(Some(detail)) if detail.order.id == *id => rsx! {
                            {order_detail(&detail.order)}
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "mfg-muted", "Loading…" } },
                        View::Ready(None) => not_found("Work order not found"),
                    }
                }
            }
            { OrderPanel(port.clone(), None, want.clone(), true, list_access.clone()) }
        }
    }
}

#[allow(non_snake_case)]
pub fn ManufacturingSettings(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    PostingSettings(port, holding_slug)
}

#[allow(non_snake_case)]
pub fn PostingSettings(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let setup = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.posting_view().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let mut f_chart = use_signal(|| String::new());
    let mut f_currency = use_signal(|| String::new());
    let mut f_reason = use_signal(|| String::new());
    let mut f_accounts = use_signal(|| vec![String::new(); POSTING_ROLES.len()]);
    let mut f_seed = use_signal(|| None::<PostingSeed>);
    let mut intent = use_signal(|| None::<PostingInput>);
    let mut intent_key = use_signal(|| String::new());
    let mut problem = use_signal(|| None::<String>);
    let init_done = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let cur = intent.read().clone();
            match cur {
                Some(draft) => {
                    let key = intent_key.read().clone();
                    Some(p.init_posting(&draft, &key).await)
                }
                None => None,
            }
        }
    });
    let scope_pending = port_stale(&live_port, &port);
    let held_uncertain = scope_pending && {
        let now = intent.read().clone();
        held_scope_uncertain(
            now.is_some(),
            !intent_key.read().is_empty(),
            init_done.pending(),
            held_settled(&*init_done.read(), |done| {
                now.as_ref()
                    .is_some_and(|draft| posting_receipt_ok(draft, done))
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live_port.set(port.clone());
        clear(setup);
        clear(init_done);
        f_chart.set(String::new());
        f_currency.set(String::new());
        f_reason.set(String::new());
        f_accounts.set(vec![String::new(); POSTING_ROLES.len()]);
        f_seed.set(None);
        intent.set(None);
        intent_key.set(String::new());
        problem.set(None);
    }
    let got = setup.read();
    let (page_now, view_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let retry_setup = Callback::new(move |_: ()| {
        let mut r = setup;
        r.restart();
    });
    let retry_init = Callback::new(move |_: ()| {
        problem.set(None);
        let mut r = init_done;
        r.restart();
        let mut d = setup;
        d.restart();
    });
    let got_init = init_done.read();
    let intent_now = intent.read().clone();
    let (receipt, init_error) = match ((*got_init).as_ref(), &intent_now) {
        (Some(Some(Ok(done))), Some(draft)) if posting_receipt_ok(draft, done) => {
            (Some(done.clone()), None)
        }
        (Some(Some(Ok(_))), Some(_)) => (
            None,
            Some(ManufacturingError::Unavailable(
                "manufacturing posting receipt does not match the submitted setup".to_owned(),
            )),
        ),
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let busy = intent.read().is_some() && (*got_init).is_none();
    let uncertain = busy || init_error.as_ref().is_some_and(ambiguous);
    let problem_now = problem.read().clone();
    let chart_now = f_chart.read().clone();
    let currency_now = f_currency.read().clone();
    let reason_now = f_reason.read().clone();
    let accounts_now = f_accounts.read().clone();
    if f_seed.peek().is_none() {
        if let Some(page) = &page_now {
            f_seed.set(Some(posting_seed(page)));
        }
    }
    let seed_now = f_seed.read().clone();
    let dirty_now = posting_dirty(&chart_now, &currency_now, &reason_now, &accounts_now);
    let stale_now = dirty_now
        && seed_now.as_ref().is_some_and(|seed| {
            page_now
                .as_ref()
                .is_some_and(|page| posting_seed_stale(seed, page))
        });
    let same_company_now = seed_now.as_ref().is_some_and(|seed| {
        page_now
            .as_ref()
            .is_some_and(|page| posting_seed_same_company(seed, page))
    });
    let current_seed = page_now.as_ref().map(posting_seed);
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Manufacturing posting settings", &holding_slug)}
            section { class: "mfg-card", aria_label: "Manufacturing posting settings",
                h2 { class: "mfg-h2", "Manufacturing posting settings" }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    {fail_block(error, retry_setup)}
                }
                if let Some(page) = &page_now {
                    if let Some(note) = posting_note(page) {
                        p { class: "mfg-muted", "{note}" }
                    }
                    if let Some(note) = posting_refs_note(page) {
                        p { class: "mfg-muted", "{note}" }
                    }
                    if posting_values_visible(page) {
                        if let Some(config) = &page.configuration {
                            dl { class: "mfg-fields",
                                div { class: "mfg-field", dt { "Chart" } dd { "{config.chart_id}" } }
                                div { class: "mfg-field", dt { "Currency" } dd { "{config.currency}" } }
                                for (field, label, _, _) in POSTING_ROLES {
                                    div { class: "mfg-field",
                                        dt { "{label}" }
                                        dd { "{posting_account_name(page, posting_config_value(config, field))}" }
                                    }
                                }
                            }
                            p { class: "mfg-muted", "Saved Manufacturing mapping · Read-only" }
                        }
                    }
                    if page.can_configure {
                        if let Some(defaults) = &page.expected_sales_defaults {
                            p { class: "mfg-muted",
                                "Approved Sales defaults edition {defaults.id} · v{defaults.version}. This request binds the current approved Sales defaults, which continue to control receivables, revenue and Sales VAT; selecting a posting VAT account does not override an approved no-VAT default."
                            }
                        }
                        if stale_now {
                            p { class: "mfg-muted",
                                "The draft retains its original Company and references. Return to its context or explicitly review current references."
                            }
                            if same_company_now {
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    disabled: busy || uncertain,
                                    onclick: move |_| {
                                        if let Some(seed) = &current_seed {
                                            f_seed.set(Some(seed.clone()));
                                            problem.set(None);
                                        }
                                    },
                                    "Review current references and keep draft"
                                }
                            }
                        }
                        label { class: "mfg-label", for: "mfg-posting-chart",
                            "Actual chart"
                            select {
                                id: "mfg-posting-chart",
                                class: "mfg-input",
                                disabled: busy || uncertain,
                                value: "{chart_now}",
                                onchange: move |event| {
                                    f_chart.set(event.value());
                                    f_accounts.set(vec![String::new(); POSTING_ROLES.len()]);
                                },
                                option { value: "", "Choose an actual chart" }
                                for chart in page.charts.iter().filter(|item| item.base_currency == "THB") {
                                    option { key: "{chart.id}", value: "{chart.id}", "{chart.name} · {chart.base_currency}" }
                                }
                            }
                        }
                        label { class: "mfg-label", for: "mfg-posting-currency",
                            "Document currency"
                            input {
                                id: "mfg-posting-currency",
                                class: "mfg-input",
                                disabled: busy || uncertain,
                                value: "{currency_now}",
                                oninput: move |event| f_currency.set(event.value().to_uppercase()),
                            }
                        }
                        label { class: "mfg-label", for: "mfg-posting-reason",
                            "Setup reason"
                            input {
                                id: "mfg-posting-reason",
                                class: "mfg-input",
                                disabled: busy || uncertain,
                                value: "{reason_now}",
                                oninput: move |event| f_reason.set(event.value()),
                            }
                        }
                        for (index, (field, label, _, _)) in POSTING_ROLES.iter().enumerate() {
                            label { class: "mfg-label", for: "mfg-posting-account-{index}",
                                "{label}"
                                select {
                                    id: "mfg-posting-account-{index}",
                                    class: "mfg-input",
                                    disabled: busy || uncertain,
                                    value: "{accounts_now[index]}",
                                    onchange: move |event| {
                                        let mut next = f_accounts.read().clone();
                                        if index < next.len() {
                                            next[index] = event.value();
                                            f_accounts.set(next);
                                        }
                                    },
                                    option { value: "", "Choose an actual account" }
                                    for account in posting_options(page, &chart_now, &currency_now, field) {
                                        option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name} · {account.currency}" }
                                    }
                                }
                            }
                        }
                        if let Some(message) = &problem_now {
                            p { class: "mfg-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &init_error {
                            {fail_block(error, retry_init)}
                        }
                            if can_discard(init_error.as_ref(), busy) {
                                {discard_block(Callback::new(move |_: ()| {
                                    clear_hold(intent, intent_key, problem);
                                    let mut r = init_done;
                                    r.restart();
                                    let mut d = setup;
                                    d.restart();
                                }))}
                            }
                        if let Some(done) = &receipt {
                            div { class: "mfg-done", role: "status",
                                p { class: "mfg-empty-title", "Manufacturing posting configured" }
                                p { class: "mfg-muted",
                                    "Company {done.id} is now {done.status} at version {done.version}. Reload to review the saved mapping."
                                }
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        intent.set(None);
                                        intent_key.set(String::new());
                                        problem.set(None);
                                        let mut r = init_done;
                                        r.restart();
                                        let mut d = setup;
                                        d.restart();
                                    },
                                    "Reload setup"
                                }
                            }
                        } else {
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    disabled: busy,
                                    onclick: move |_| {
                                        let Some(current) = page_now.clone() else {
                                            return;
                                        };
                                        let held_seed = f_seed.read().clone();
                                        let held_dirty = posting_dirty(
                                            &f_chart.read(),
                                            &f_currency.read(),
                                            &f_reason.read(),
                                            &f_accounts.read(),
                                        );
                                        if !uncertain
                                            && held_dirty
                                            && held_seed.as_ref().is_some_and(|seed| {
                                                posting_seed_stale(seed, &current)
                                            })
                                        {
                                            problem.set(Some(
                                                "The setup context changed. Your original draft is retained; review current references."
                                                    .to_owned(),
                                            ));
                                            return;
                                        }
                                        let draft = match draft_posting(
                                            &current,
                                            &f_chart.read(),
                                            &f_currency.read(),
                                            &f_reason.read(),
                                            &f_accounts.read(),
                                        ) {
                                            Ok(draft) => draft,
                                            Err(message) => {
                                                problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        problem.set(None);
                                        let held_intent = intent.read().clone();
                                        let held_key = intent_key.read().clone();
                                        let decision =
                                            hold_decision(&held_intent, &draft, &held_key, live_uncertain(uncertain, init_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => intent_key.set(fresh),
                                                None => {
                                                    problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        intent.set(Some(draft));
                                        if reuse {
                                            let mut r = init_done;
                                            r.restart();
                                        }
                                    },
                                    "Configure Manufacturing posting"
                                }
                            }
                        }
                    }
                    div { class: "mfg-actions",
                        button {
                            class: "mfg-btn mfg-btn-ghost",
                            type: "button",
                            disabled: busy,
                            onclick: move |_| {
                                let mut r = setup;
                                r.restart();
                            },
                            "Reload Manufacturing status and keep draft"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InitialStockSettings(
    port: Arc<dyn ManufacturingPort>,
    holding_slug: String,
    selection: InitialSelection,
) -> Element {
    let seed = (selection != InitialSelection::default()).then_some(selection);
    let mut reviewed = use_signal(|| seed.clone());
    let mut live_port = use_signal(|| port.clone());
    let source = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let sel = reviewed.read().clone();
                let out = p.initial_view(&sel.clone().unwrap_or_default()).await;
                if !port_stale(&live_port, &p) && &*reviewed.peek() == &sel {
                    break out;
                }
            }
        }
    });
    let mut f_wh_sel = use_signal(|| seed.as_ref().and_then(|s| s.warehouse_id.clone()).unwrap_or_default());
    let mut f_prod_sel = use_signal(|| seed.as_ref().and_then(|s| s.product_id.clone()).unwrap_or_default());
    let mut f_date_sel = use_signal(|| seed.as_ref().and_then(|s| s.count_date.clone()).unwrap_or_default());
    let mut f_reason = use_signal(|| String::new());
    let mut f_qty = use_signal(|| String::new());
    let mut f_cost = use_signal(|| String::new());
    let mut f_lots = use_signal(|| String::new());
    let mut review_problem = use_signal(|| None::<String>);
    let mut prep_intent = use_signal(|| None::<PrepareInitial>);
    let mut prep_key = use_signal(|| String::new());
    let mut prep_problem = use_signal(|| None::<String>);
    let prep_done = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let cur = prep_intent.read().clone();
            match cur {
                Some(draft) => {
                    let key = prep_key.read().clone();
                    Some(p.prepare_initial(&draft, &key).await)
                }
                None => None,
            }
        }
    });
    let mut show_wh = use_signal(|| false);
    let mut f_wh_code = use_signal(|| String::new());
    let mut f_wh_name = use_signal(|| String::new());
    let mut f_wh_branch = use_signal(|| String::new());
    let mut wh_intent = use_signal(|| None::<MasterWarehouse>);
    let mut wh_key = use_signal(|| String::new());
    let mut wh_problem = use_signal(|| None::<String>);
    let wh_done = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let cur = wh_intent.read().clone();
            match cur {
                Some(draft) => {
                    let key = wh_key.read().clone();
                    Some(p.create_master_warehouse(&draft, &key).await)
                }
                None => None,
            }
        }
    });
    let mut show_prod = use_signal(|| false);
    let mut f_p_sku = use_signal(|| String::new());
    let mut f_p_name = use_signal(|| String::new());
    let mut f_p_unit = use_signal(|| String::new());
    let mut f_p_price = use_signal(|| String::new());
    let mut f_p_track = use_signal(|| "none".to_owned());
    let mut f_p_tax = use_signal(|| "0".to_owned());
    let mut prod_intent = use_signal(|| None::<MasterProduct>);
    let mut prod_key = use_signal(|| String::new());
    let mut prod_problem = use_signal(|| None::<String>);
    let prod_done = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let cur = prod_intent.read().clone();
            match cur {
                Some(draft) => {
                    let key = prod_key.read().clone();
                    Some(p.create_master_product(&draft, &key).await)
                }
                None => None,
            }
        }
    });
    let scope_pending = port_stale(&live_port, &port);
    let held_uncertain = scope_pending && {
        let prep_now = prep_intent.read().clone();
        let prep_held_key = prep_key.read().clone();
        let wh_now = wh_intent.read().clone();
        let wh_held_key = wh_key.read().clone();
        let prod_now = prod_intent.read().clone();
        let prod_held_key = prod_key.read().clone();
        held_scope_uncertain(
            prep_now.is_some(),
            !prep_held_key.is_empty(),
            prep_done.pending(),
            held_settled(&*prep_done.read(), |done| {
                prep_now.as_ref().is_some_and(|draft| {
                    initial_prepare_receipt_ok(draft, &prep_held_key, done)
                })
            }),
        ) || held_scope_uncertain(
            wh_now.is_some(),
            !wh_held_key.is_empty(),
            wh_done.pending(),
            held_settled(&*wh_done.read(), |done| {
                wh_now.is_some()
                    && initial_master_receipt_ok("warehouses", &wh_held_key, done)
            }),
        ) || held_scope_uncertain(
            prod_now.is_some(),
            !prod_held_key.is_empty(),
            prod_done.pending(),
            held_settled(&*prod_done.read(), |done| {
                prod_now.is_some()
                    && initial_master_receipt_ok("products", &prod_held_key, done)
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live_port.set(port.clone());
        clear(source);
        clear(prep_done);
        clear(wh_done);
        clear(prod_done);
        reviewed.set(None);
        f_wh_sel.set(String::new());
        f_prod_sel.set(String::new());
        f_date_sel.set(String::new());
        f_reason.set(String::new());
        f_qty.set(String::new());
        f_cost.set(String::new());
        f_lots.set(String::new());
        review_problem.set(None);
        prep_intent.set(None);
        prep_key.set(String::new());
        prep_problem.set(None);
        show_wh.set(false);
        f_wh_code.set(String::new());
        f_wh_name.set(String::new());
        f_wh_branch.set(String::new());
        wh_intent.set(None);
        wh_key.set(String::new());
        wh_problem.set(None);
        show_prod.set(false);
        f_p_sku.set(String::new());
        f_p_name.set(String::new());
        f_p_unit.set(String::new());
        f_p_price.set(String::new());
        f_p_track.set("none".to_owned());
        f_p_tax.set("0".to_owned());
        prod_intent.set(None);
        prod_key.set(String::new());
        prod_problem.set(None);
    }
    let got = source.read();
    let (page_now, view_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let retry_source = Callback::new(move |_: ()| {
        let mut r = source;
        r.restart();
    });
    let got_prep = prep_done.read();
    let prep_now = prep_intent.read().clone();
    let (prep_receipt, prep_error) = match ((*got_prep).as_ref(), &prep_now) {
        (Some(Some(Ok(done))), Some(draft)) => {
            let key = prep_key.read().clone();
            if initial_prepare_receipt_ok(draft, &key, done) {
                (Some(done.clone()), None)
            } else {
                (
                    None,
                    Some(ManufacturingError::Unavailable(
                        "initial physical stock receipt does not match the submitted count"
                            .to_owned(),
                    )),
                )
            }
        }
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let prep_busy = prep_intent.read().is_some() && (*got_prep).is_none();
    let prep_uncertain = prep_busy || prep_error.as_ref().is_some_and(ambiguous);
    let got_wh = wh_done.read();
    let wh_now = wh_intent.read().clone();
    let (wh_receipt, wh_error) = match ((*got_wh).as_ref(), &wh_now) {
        (Some(Some(Ok(done))), Some(_)) => {
            let key = wh_key.read().clone();
            if initial_master_receipt_ok("warehouses", &key, done) {
                (Some(done.clone()), None)
            } else {
                (
                    None,
                    Some(ManufacturingError::Unavailable(
                        "warehouse receipt does not match the submitted warehouse".to_owned(),
                    )),
                )
            }
        }
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let wh_busy = wh_intent.read().is_some() && (*got_wh).is_none();
    let wh_uncertain = wh_busy || wh_error.as_ref().is_some_and(ambiguous);
    let got_prod = prod_done.read();
    let prod_now = prod_intent.read().clone();
    let (prod_receipt, prod_error) = match ((*got_prod).as_ref(), &prod_now) {
        (Some(Some(Ok(done))), Some(_)) => {
            let key = prod_key.read().clone();
            if initial_master_receipt_ok("products", &key, done) {
                (Some(done.clone()), None)
            } else {
                (
                    None,
                    Some(ManufacturingError::Unavailable(
                        "product receipt does not match the submitted stock item".to_owned(),
                    )),
                )
            }
        }
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let prod_busy = prod_intent.read().is_some() && (*got_prod).is_none();
    let prod_uncertain = prod_busy || prod_error.as_ref().is_some_and(ambiguous);
    let retry_prep = Callback::new(move |_: ()| {
        prep_problem.set(None);
        let mut r = prep_done;
        r.restart();
    });
    let retry_wh = Callback::new(move |_: ()| {
        wh_problem.set(None);
        let mut r = wh_done;
        r.restart();
    });
    let retry_prod = Callback::new(move |_: ()| {
        prod_problem.set(None);
        let mut r = prod_done;
        r.restart();
    });
    let wh_sel_now = f_wh_sel.read().clone();
    let prod_sel_now = f_prod_sel.read().clone();
    let date_sel_now = f_date_sel.read().clone();
    let tracked = page_now
        .as_ref()
        .and_then(|page| {
            page.products
                .iter()
                .find(|item| item.id == prod_sel_now)
                .or_else(|| {
                    page.selection
                        .product_id
                        .as_ref()
                        .and_then(|id| page.products.iter().find(|item| &item.id == id))
                })
        })
        .map(|item| item.tracking_mode != "none")
        .unwrap_or(false);
    let prep_ready = page_now
        .as_ref()
        .map(|page| {
            page.available
                && page.can_prepare
                && page.context_key.is_some()
                && initial_selection_reviewed(page, &wh_sel_now, &prod_sel_now, &date_sel_now)
        })
        .unwrap_or(false);
    let show_wh_now = *show_wh.read();
    let show_prod_now = *show_prod.read();
    let review_problem_now = review_problem.read().clone();
    let prep_problem_now = prep_problem.read().clone();
    let wh_problem_now = wh_problem.read().clone();
    let prod_problem_now = prod_problem.read().clone();
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Manufacturing initial stock settings", &holding_slug)}
            section { class: "mfg-card", aria_label: "Manufacturing initial physical stock",
                h2 { class: "mfg-h2", "Manufacturing initial physical stock" }
                p { class: "mfg-muted",
                    "Record actual counted quantities and verified costs. An independent Stock reviewer approves and posts the current-period variance."
                }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    {fail_block(error, retry_source)}
                }
                if let Some(page) = &page_now {
                    if let Some(note) = initial_note(page) {
                        p { class: "mfg-muted", "{note}" }
                    }
                    if initial_can_prepare_section(page) {
                        p { class: "mfg-muted",
                            "Production posting: {readiness_word(page.readiness.posting_configured, \"Configured\")} · Variance account 5400: {initial_readiness_word(page.readiness.variance_account_available, initial_selection_reviewed(page, &wh_sel_now, &prod_sel_now, &date_sel_now))} · Open period: {initial_readiness_word(page.readiness.posting_period_available, initial_selection_reviewed(page, &wh_sel_now, &prod_sel_now, &date_sel_now))}"
                        }
                    }
                    if let Some(record) = &page.record {
                        div { class: "mfg-done", role: "status",
                            p { class: "mfg-empty-title", "Initial count {record.number} · {record.status}" }
                            p { class: "mfg-muted", "Open the count record to submit, review or post it." }
                        }
                    }
                    if initial_can_prepare_section(page) {
                        if page.warehouses.is_empty() {
                            p { class: "mfg-muted", "No eligible warehouse exists. Create one for a real branch; no default warehouse is created automatically." }
                        }
                        if page.branches.is_empty() {
                            p { class: "mfg-muted", "No actual branch is available in this scope. An authorized organization manager must prepare a real branch first." }
                        }
                        div { class: "mfg-actions",
                            if page.can_create_warehouse && !page.branches.is_empty() {
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    disabled: waiting || prep_busy,
                                    onclick: move |_| {
                                        let next = !*show_wh.read();
                                        show_wh.set(next);
                                    },
                                    "Create actual branch warehouse"
                                }
                            }
                            if page.can_create_product {
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    disabled: waiting || prep_busy,
                                    onclick: move |_| {
                                        let next = !*show_prod.read();
                                        show_prod.set(next);
                                    },
                                    "Create stock catalogue item"
                                }
                            }
                        }
                        if show_wh_now && page.can_create_warehouse {
                            label { class: "mfg-label", for: "mfg-init-wh-code",
                                "Warehouse code"
                                input {
                                    id: "mfg-init-wh-code",
                                    class: "mfg-input",
                                    disabled: wh_busy || wh_uncertain,
                                    value: "{f_wh_code.read()}",
                                    oninput: move |event| f_wh_code.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-init-wh-name",
                                "Warehouse name"
                                input {
                                    id: "mfg-init-wh-name",
                                    class: "mfg-input",
                                    disabled: wh_busy || wh_uncertain,
                                    value: "{f_wh_name.read()}",
                                    oninput: move |event| f_wh_name.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-init-wh-branch",
                                "Actual branch"
                                select {
                                    id: "mfg-init-wh-branch",
                                    class: "mfg-input",
                                    disabled: wh_busy || wh_uncertain,
                                    value: "{f_wh_branch.read()}",
                                    onchange: move |event| f_wh_branch.set(event.value()),
                                    option { value: "", "Choose actual branch" }
                                    for branch in &page.branches {
                                        option { key: "{branch.id}", value: "{branch.id}", "{branch.name}" }
                                    }
                                }
                            }
                            if let Some(message) = &wh_problem_now {
                                p { class: "mfg-error", role: "alert", "{message}" }
                            }
                            if let Some(error) = &wh_error {
                                {fail_block(error, retry_wh)}
                            }
                                if can_discard(wh_error.as_ref(), wh_busy) {
                                    {discard_block(Callback::new(move |_: ()| {
                                        clear_hold(wh_intent, wh_key, wh_problem);
                                        let mut r = wh_done;
                                        r.restart();
                                    }))}
                                }
                            if let Some(done) = &wh_receipt {
                                div { class: "mfg-done", role: "status",
                                    p { class: "mfg-empty-title", "Warehouse created" }
                                    p { class: "mfg-muted", "Warehouse {done.id} is ready at version {done.version}." }
                                }
                            } else {
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: wh_busy,
                                        onclick: move |_| {
                                            let draft = match draft_master_warehouse(
                                                &f_wh_code.read(),
                                                &f_wh_name.read(),
                                                &f_wh_branch.read(),
                                            ) {
                                                Ok(draft) => draft,
                                                Err(message) => {
                                                    wh_problem.set(Some(message));
                                                    return;
                                                }
                                            };
                                            wh_problem.set(None);
                                            let prior = wh_intent.read().clone();
                                            let held_key = wh_key.read().clone();
                                            let decision =
                                                hold_decision(&prior, &draft, &held_key, live_uncertain(wh_uncertain, wh_done.pending()));
                                            let reuse = decision == HoldDecision::Reuse;
                                            match decision {
                                                HoldDecision::Blocked => {
                                                    wh_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                    return;
                                                }
                                                HoldDecision::Fresh => match mint() {
                                                    Some(fresh) => wh_key.set(fresh),
                                                    None => {
                                                        wh_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                },
                                                HoldDecision::Reuse => {}
                                            }
                                            wh_intent.set(Some(draft));
                                            if reuse {
                                                let mut r = wh_done;
                                                r.restart();
                                            }
                                        },
                                        "Create warehouse"
                                    }
                                }
                            }
                        }
                        if show_prod_now && page.can_create_product {
                            label { class: "mfg-label", for: "mfg-init-p-sku",
                                "SKU"
                                input {
                                    id: "mfg-init-p-sku",
                                    class: "mfg-input",
                                    disabled: prod_busy || prod_uncertain,
                                    value: "{f_p_sku.read()}",
                                    oninput: move |event| f_p_sku.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-init-p-name",
                                "Stock item name"
                                input {
                                    id: "mfg-init-p-name",
                                    class: "mfg-input",
                                    disabled: prod_busy || prod_uncertain,
                                    value: "{f_p_name.read()}",
                                    oninput: move |event| f_p_name.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-init-p-unit",
                                "Unit"
                                input {
                                    id: "mfg-init-p-unit",
                                    class: "mfg-input",
                                    disabled: prod_busy || prod_uncertain,
                                    value: "{f_p_unit.read()}",
                                    oninput: move |event| f_p_unit.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-init-p-price",
                                "Catalogue sale price"
                                input {
                                    id: "mfg-init-p-price",
                                    class: "mfg-input",
                                    disabled: prod_busy || prod_uncertain,
                                    value: "{f_p_price.read()}",
                                    oninput: move |event| f_p_price.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-init-p-track",
                                "Tracking"
                                select {
                                    id: "mfg-init-p-track",
                                    class: "mfg-input",
                                    disabled: prod_busy || prod_uncertain,
                                    value: "{f_p_track.read()}",
                                    onchange: move |event| f_p_track.set(event.value()),
                                    option { value: "none", "No lot or serial tracking" }
                                    option { value: "lot", "Lot" }
                                    option { value: "serial", "Serial" }
                                }
                            }
                            label { class: "mfg-label", for: "mfg-init-p-tax",
                                "Sales tax (basis points)"
                                input {
                                    id: "mfg-init-p-tax",
                                    class: "mfg-input",
                                    disabled: prod_busy || prod_uncertain,
                                    value: "{f_p_tax.read()}",
                                    oninput: move |event| f_p_tax.set(event.value()),
                                }
                            }
                            if let Some(message) = &prod_problem_now {
                                p { class: "mfg-error", role: "alert", "{message}" }
                            }
                            if let Some(error) = &prod_error {
                                {fail_block(error, retry_prod)}
                            }
                                if can_discard(prod_error.as_ref(), prod_busy) {
                                    {discard_block(Callback::new(move |_: ()| {
                                        clear_hold(prod_intent, prod_key, prod_problem);
                                        let mut r = prod_done;
                                        r.restart();
                                    }))}
                                }
                            if let Some(done) = &prod_receipt {
                                div { class: "mfg-done", role: "status",
                                    p { class: "mfg-empty-title", "Stock item created" }
                                    p { class: "mfg-muted", "Stock item {done.id} is ready at version {done.version}." }
                                }
                            } else {
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: prod_busy,
                                        onclick: move |_| {
                                            let draft = match draft_master_product(
                                                &f_p_sku.read(),
                                                &f_p_name.read(),
                                                &f_p_unit.read(),
                                                &f_p_price.read(),
                                                &f_p_track.read(),
                                                &f_p_tax.read(),
                                            ) {
                                                Ok(draft) => draft,
                                                Err(message) => {
                                                    prod_problem.set(Some(message));
                                                    return;
                                                }
                                            };
                                            prod_problem.set(None);
                                            let prior = prod_intent.read().clone();
                                            let held_key = prod_key.read().clone();
                                            let decision =
                                                hold_decision(&prior, &draft, &held_key, live_uncertain(prod_uncertain, prod_done.pending()));
                                            let reuse = decision == HoldDecision::Reuse;
                                            match decision {
                                                HoldDecision::Blocked => {
                                                    prod_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                    return;
                                                }
                                                HoldDecision::Fresh => match mint() {
                                                    Some(fresh) => prod_key.set(fresh),
                                                    None => {
                                                        prod_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                },
                                                HoldDecision::Reuse => {}
                                            }
                                            prod_intent.set(Some(draft));
                                            if reuse {
                                                let mut r = prod_done;
                                                r.restart();
                                            }
                                        },
                                        "Create stock item"
                                    }
                                }
                            }
                        }
                        label { class: "mfg-label", for: "mfg-init-sel-wh",
                            "Actual warehouse"
                            select {
                                id: "mfg-init-sel-wh",
                                class: "mfg-input",
                                disabled: prep_busy || prep_uncertain,
                                value: "{wh_sel_now}",
                                onchange: move |event| f_wh_sel.set(event.value()),
                                option { value: "", "Choose warehouse" }
                                for warehouse in &page.warehouses {
                                    option { key: "{warehouse.id}", value: "{warehouse.id}", "{warehouse.name}" }
                                }
                            }
                        }
                        label { class: "mfg-label", for: "mfg-init-sel-prod",
                            "Stock item"
                            select {
                                id: "mfg-init-sel-prod",
                                class: "mfg-input",
                                disabled: prep_busy || prep_uncertain,
                                value: "{prod_sel_now}",
                                onchange: move |event| f_prod_sel.set(event.value()),
                                option { value: "", "Choose stock item" }
                                for product in &page.products {
                                    option { key: "{product.id}", value: "{product.id}", "{product.sku} · {product.name}" }
                                }
                            }
                        }
                        label { class: "mfg-label", for: "mfg-init-sel-date",
                            "Physical count date"
                            input {
                                id: "mfg-init-sel-date",
                                class: "mfg-input",
                                disabled: prep_busy || prep_uncertain,
                                value: "{date_sel_now}",
                                oninput: move |event| f_date_sel.set(event.value()),
                            }
                        }
                        if let Some(message) = &review_problem_now {
                            p { class: "mfg-error", role: "alert", "{message}" }
                        }
                        div { class: "mfg-actions",
                            button {
                                class: "mfg-btn",
                                type: "button",
                                disabled: waiting,
                                onclick: move |_| {
                                    let draft = match selection_draft(
                                        &f_wh_sel.read(),
                                        &f_prod_sel.read(),
                                        &f_date_sel.read(),
                                    ) {
                                        Ok(draft) => draft,
                                        Err(message) => {
                                            review_problem.set(Some(message));
                                            return;
                                        }
                                    };
                                    review_problem.set(None);
                                    reviewed.set(Some(draft));
                                    let mut r = source;
                                    r.restart();
                                },
                                "Review warehouse, item, accounts and current period"
                            }
                        }
                        if let Some(note) = initial_prepare_note(page) {
                            p { class: "mfg-muted", "{note}" }
                        }
                        label { class: "mfg-label", for: "mfg-init-reason",
                            "Physical-count evidence and reason"
                            input {
                                id: "mfg-init-reason",
                                class: "mfg-input",
                                disabled: prep_busy || prep_uncertain,
                                value: "{f_reason.read()}",
                                oninput: move |event| f_reason.set(event.value()),
                            }
                        }
                        if tracked {
                            label { class: "mfg-label", for: "mfg-init-lots",
                                "Counted lots, one per line as lot code, serial number, manufactured date, expiry date, quantity, unit cost"
                                textarea {
                                    id: "mfg-init-lots",
                                    class: "mfg-input",
                                    disabled: prep_busy || prep_uncertain,
                                    value: "{f_lots.read()}",
                                    oninput: move |event| f_lots.set(event.value()),
                                }
                            }
                        } else {
                            label { class: "mfg-label", for: "mfg-init-qty",
                                "Counted quantity"
                                input {
                                    id: "mfg-init-qty",
                                    class: "mfg-input",
                                    disabled: prep_busy || prep_uncertain,
                                    value: "{f_qty.read()}",
                                    oninput: move |event| f_qty.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-init-cost",
                                "Verified unit cost"
                                input {
                                    id: "mfg-init-cost",
                                    class: "mfg-input",
                                    disabled: prep_busy || prep_uncertain,
                                    value: "{f_cost.read()}",
                                    oninput: move |event| f_cost.set(event.value()),
                                }
                            }
                        }
                        if let Some(message) = &prep_problem_now {
                            p { class: "mfg-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &prep_error {
                            {fail_block(error, retry_prep)}
                        }
                            if can_discard(prep_error.as_ref(), prep_busy) {
                                {discard_block(Callback::new(move |_: ()| {
                                    clear_hold(prep_intent, prep_key, prep_problem);
                                    let mut r = prep_done;
                                    r.restart();
                                }))}
                            }
                        if let Some(done) = &prep_receipt {
                            div { class: "mfg-done", role: "status",
                                p { class: "mfg-empty-title", "Initial count recorded" }
                                p { class: "mfg-muted",
                                    "Count {done.id} is {done.status.clone().unwrap_or_default()} at version {done.version}. Reload to review the saved count."
                                }
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        prep_intent.set(None);
                                        prep_key.set(String::new());
                                        prep_problem.set(None);
                                        let mut r = prep_done;
                                        r.restart();
                                        let mut s = source;
                                        s.restart();
                                    },
                                    "Reload count"
                                }
                            }
                        } else {
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    disabled: prep_busy || !prep_ready,
                                    onclick: move |_| {
                                        let Some(current) = page_now.clone() else {
                                            return;
                                        };
                                        let draft = match draft_prepare(
                                            &current,
                                            &f_wh_sel.read(),
                                            &f_prod_sel.read(),
                                            &f_date_sel.read(),
                                            &f_reason.read(),
                                            &f_qty.read(),
                                            &f_cost.read(),
                                            &f_lots.read(),
                                        ) {
                                            Ok(draft) => draft,
                                            Err(message) => {
                                                prep_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        prep_problem.set(None);
                                        let prior = prep_intent.read().clone();
                                        let held_key = prep_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &draft, &held_key, live_uncertain(prep_uncertain, prep_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                prep_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => prep_key.set(fresh),
                                                None => {
                                                    prep_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        prep_intent.set(Some(draft));
                                        if reuse {
                                            let mut r = prep_done;
                                            r.restart();
                                        }
                                    },
                                    "Record counted quantity and verified cost"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InitialStockRecord(
    port: Arc<dyn ManufacturingPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut live = use_signal(|| (port.clone(), id.clone()));
    let source = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let out = p.initial_record(&want).await;
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let flow_source = use_resource(move || {
        async move {
            loop {
                let (p, want) = live.read().clone();
                let out = p.initial_flow(&want).await;
                if !pair_stale(&live, &p, &want) {
                    break out;
                }
            }
        }
    });
    let mut f_action = use_signal(|| String::new());
    let mut f_dec_reason = use_signal(|| String::new());
    let mut f_attach = use_signal(|| String::new());
    let mut dec_intent = use_signal(|| None::<DecideDraft>);
    let mut dec_key = use_signal(|| String::new());
    let mut dec_problem = use_signal(|| None::<String>);
    let dec_done = use_resource(move || {
        async move {
            let cur = dec_intent.read().clone();
            match cur {
                Some(draft) => {
                    let (p, want) = live.read().clone();
                    let key = dec_key.read().clone();
                    Some(
                        p.decide_initial(
                            &want,
                            &draft.action,
                            draft.expected_version,
                            draft.reason.as_deref(),
                            &draft.attachments,
                            &key,
                        )
                        .await,
                    )
                }
                None => None,
            }
        }
    });
    let mut f_step = use_signal(|| String::new());
    let mut f_user = use_signal(|| String::new());
    let mut f_flow_reason = use_signal(|| String::new());
    let mut flow_intent = use_signal(|| None::<FlowAssign>);
    let mut flow_key = use_signal(|| String::new());
    let mut flow_problem = use_signal(|| None::<String>);
    let assign_done = use_resource(move || {
        async move {
            let cur = flow_intent.read().clone();
            match cur {
                Some(draft) => {
                    let (p, want) = live.read().clone();
                    let key = flow_key.read().clone();
                    Some(p.assign_initial_flow(&want, &draft, &key).await)
                }
                None => None,
            }
        }
    });
    let scope_pending = pair_stale(&live, &port, &id);
    let held_uncertain = scope_pending && {
        let dec_now = dec_intent.read().clone();
        let flow_now = flow_intent.read().clone();
        held_scope_uncertain(
            dec_now.is_some(),
            !dec_key.read().is_empty(),
            dec_done.pending(),
            held_settled(&*dec_done.read(), |done| {
                dec_now.as_ref().is_some_and(|draft| {
                    initial_decide_receipt_ok(draft, &id, done)
                })
            }),
        ) || held_scope_uncertain(
            flow_now.is_some(),
            !flow_key.read().is_empty(),
            assign_done.pending(),
            held_settled(&*assign_done.read(), |done| {
                flow_now.as_ref().is_some_and(|draft| {
                    initial_flow_receipt_ok(draft.expected_version, &id, done)
                })
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live.set((port.clone(), id.clone()));
        clear(source);
        clear(flow_source);
        clear(dec_done);
        clear(assign_done);
        f_action.set(String::new());
        f_dec_reason.set(String::new());
        f_attach.set(String::new());
        dec_intent.set(None);
        dec_key.set(String::new());
        dec_problem.set(None);
        f_step.set(String::new());
        f_user.set(String::new());
        f_flow_reason.set(String::new());
        flow_intent.set(None);
        flow_key.set(String::new());
        flow_problem.set(None);
    }
    let got = source.read();
    let (page_now, view_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let page_now = page_now.filter(|page| {
        page.record
            .as_ref()
            .is_none_or(|record| record.id == id)
    });
    let waiting = (*got).is_none();
    let retry_source = Callback::new(move |_: ()| {
        let mut r = source;
        r.restart();
    });
    let got_flow = flow_source.read();
    let (flow_now, flow_error) = match view((*got_flow).as_ref()) {
        View::Ready(flow) => (Some(flow.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let flow_now = flow_now.filter(|flow| flow.record_id == id);
    let retry_flow = Callback::new(move |_: ()| {
        let mut r = flow_source;
        r.restart();
    });
    let got_dec = dec_done.read();
    let dec_now = dec_intent.read().clone();
    let (dec_receipt, dec_error) = match ((*got_dec).as_ref(), &dec_now) {
        (Some(Some(Ok(done))), Some(draft)) => {
            if initial_decide_receipt_ok(draft, &id, done) {
                (Some(done.clone()), None)
            } else {
                (
                    None,
                    Some(ManufacturingError::Unavailable(
                        "initial count receipt does not match the submitted decision".to_owned(),
                    )),
                )
            }
        }
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let dec_busy = dec_intent.read().is_some() && (*got_dec).is_none();
    let dec_uncertain = dec_busy || dec_error.as_ref().is_some_and(ambiguous);
    let got_assign = assign_done.read();
    let assign_now = flow_intent.read().clone();
    let (assign_receipt, assign_error) = match ((*got_assign).as_ref(), &assign_now) {
        (Some(Some(Ok(done))), Some(draft)) => {
            if initial_flow_receipt_ok(draft.expected_version, &id, done) {
                (Some(done.clone()), None)
            } else {
                (
                    None,
                    Some(ManufacturingError::Unavailable(
                        "flow receipt does not match the submitted assignment".to_owned(),
                    )),
                )
            }
        }
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let assign_busy = flow_intent.read().is_some() && (*got_assign).is_none();
    let assign_uncertain = assign_busy || assign_error.as_ref().is_some_and(ambiguous);
    let retry_dec = Callback::new(move |_: ()| {
        dec_problem.set(None);
        let mut r = dec_done;
        r.restart();
        let mut s = source;
        s.restart();
    });
    let retry_assign = Callback::new(move |_: ()| {
        flow_problem.set(None);
        let mut r = assign_done;
        r.restart();
        let mut s = flow_source;
        s.restart();
    });
    let record_now = page_now.as_ref().and_then(|page| page.record.clone());
    let actions_now = record_now
        .as_ref()
        .map(|record| initial_actions(record))
        .unwrap_or_default();
    let action_now = f_action.read().clone();
    let page_for_dec = page_now.clone();
    let dec_problem_now = dec_problem.read().clone();
    let flow_problem_now = flow_problem.read().clone();
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Manufacturing initial stock count", &holding_slug)}
            section { class: "mfg-card", aria_label: "Manufacturing initial physical stock count",
                h2 { class: "mfg-h2", "Manufacturing initial physical stock count" }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    {fail_block(error, retry_source)}
                }
                if let Some(page) = &page_now {
                    if let Some(note) = initial_note(page) {
                        p { class: "mfg-muted", "{note}" }
                    }
                    if let Some(record) = &page.record {
                        h3 { class: "mfg-h3", "{record.number} · {record.status}" }
                        dl { class: "mfg-fields",
                            div { class: "mfg-field",
                                dt { "Warehouse and item" }
                                dd { "{record.warehouse_name} · {record.sku} · {record.product_name}" }
                            }
                            div { class: "mfg-field",
                                dt { "Physical quantity / value" }
                                dd { "{record.counted_quantity} {record.unit} · {page_currency(page)} {record.counted_value}" }
                            }
                            div { class: "mfg-field",
                                dt { "Count date and evidence" }
                                dd { "{record.count_date} · {record.reason}" }
                            }
                            if let Some(journal) = &record.journal_id {
                                div { class: "mfg-field",
                                    dt { "Posted journal" }
                                    dd { "{journal}" }
                                }
                            }
                        }
                        for lot in &record.lots {
                            p { class: "mfg-muted",
                                "{lot.lot_code.clone().or_else(|| lot.serial_number.clone()).unwrap_or_default()} · {lot.counted_quantity} · {lot.unit_cost.clone().unwrap_or_default()}"
                            }
                        }
                        for decision in &record.decisions {
                            p { class: "mfg-muted",
                                "{decision.action} · {decision.actor_name} · {decision.reason.clone().unwrap_or_default()}"
                            }
                        }
                        if actions_now.is_empty() {
                            p { class: "mfg-muted", "No decision is currently available for this count." }
                        } else {
                            label { class: "mfg-label", for: "mfg-init-dec-action",
                                "Count decision"
                                select {
                                    id: "mfg-init-dec-action",
                                    class: "mfg-input",
                                    disabled: dec_busy || dec_uncertain,
                                    value: "{action_now}",
                                    onchange: move |event| f_action.set(event.value()),
                                    option { value: "", "Choose a decision" }
                                    for action in &actions_now {
                                        option { key: "{action}", value: "{action}", "{initial_action_label(action)}" }
                                    }
                                }
                            }
                            if action_now == "submit" {
                                label { class: "mfg-label", for: "mfg-init-dec-attach",
                                    "Attachment set ids, comma separated"
                                    input {
                                        id: "mfg-init-dec-attach",
                                        class: "mfg-input",
                                        disabled: dec_busy || dec_uncertain,
                                        value: "{f_attach.read()}",
                                        oninput: move |event| f_attach.set(event.value()),
                                    }
                                }
                            } else {
                                label { class: "mfg-label", for: "mfg-init-dec-reason",
                                    "Decision reason"
                                    input {
                                        id: "mfg-init-dec-reason",
                                        class: "mfg-input",
                                        disabled: dec_busy || dec_uncertain,
                                        value: "{f_dec_reason.read()}",
                                        oninput: move |event| f_dec_reason.set(event.value()),
                                    }
                                }
                            }
                            if let Some(message) = &dec_problem_now {
                                p { class: "mfg-error", role: "alert", "{message}" }
                            }
                            if let Some(error) = &dec_error {
                                {fail_block(error, retry_dec)}
                            }
                                if can_discard(dec_error.as_ref(), dec_busy) {
                                    {discard_block(Callback::new(move |_: ()| {
                                        clear_hold(dec_intent, dec_key, dec_problem);
                                        let mut r = dec_done;
                                        r.restart();
                                    }))}
                                }
                            if let Some(done) = &dec_receipt {
                                div { class: "mfg-done", role: "status",
                                    p { class: "mfg-empty-title", "Count decision saved" }
                                    p { class: "mfg-muted",
                                        "Count {done.id} is {done.status.clone().unwrap_or_default()} at version {done.version}. Reload to review the current count."
                                    }
                                    button {
                                        class: "mfg-btn mfg-btn-ghost",
                                        type: "button",
                                        onclick: move |_| {
                                            dec_intent.set(None);
                                            dec_key.set(String::new());
                                            dec_problem.set(None);
                                            let mut r = dec_done;
                                            r.restart();
                                            let mut s = source;
                                            s.restart();
                                        },
                                        "Reload count"
                                    }
                                }
                            } else {
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: dec_busy,
                                        onclick: move |_| {
                                            let Some(current) = page_for_dec.clone() else {
                                                return;
                                            };
                                            let Some(record) = current.record.clone() else {
                                                return;
                                            };
                                            let draft = match draft_decide(
                                                &record,
                                                &f_action.read(),
                                                &f_dec_reason.read(),
                                                &f_attach.read(),
                                            ) {
                                                Ok(draft) => draft,
                                                Err(message) => {
                                                    dec_problem.set(Some(message));
                                                    return;
                                                }
                                            };
                                            dec_problem.set(None);
                                            let prior = dec_intent.read().clone();
                                            let held_key = dec_key.read().clone();
                                            let decision =
                                                hold_decision(&prior, &draft, &held_key, live_uncertain(dec_uncertain, dec_done.pending()));
                                            let reuse = decision == HoldDecision::Reuse;
                                            match decision {
                                                HoldDecision::Blocked => {
                                                    dec_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                    return;
                                                }
                                                HoldDecision::Fresh => match mint() {
                                                    Some(fresh) => dec_key.set(fresh),
                                                    None => {
                                                        dec_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                },
                                                HoldDecision::Reuse => {}
                                            }
                                            dec_intent.set(Some(draft));
                                            if reuse {
                                                let mut r = dec_done;
                                                r.restart();
                                            }
                                        },
                                        "Save count decision"
                                    }
                                }
                            }
                        }
                    }
                    if page.record.is_none() {
                        {not_found("Initial physical stock count not found")}
                    }
                }
            }
            section { class: "mfg-card", aria_label: "Count workflow",
                h2 { class: "mfg-h2", "Count workflow" }
                if let Some(error) = &flow_error {
                    {fail_block(error, retry_flow)}
                }
                if let Some(flow) = &flow_now {
                    for step in &flow.steps {
                        p { class: "mfg-muted",
                            "{step.action} · {step.primary_name.clone().unwrap_or_else(|| \"Unassigned\".to_owned())} · {step.blocker.clone().unwrap_or_default()}"
                        }
                    }
                    if flow.can_manage {
                        label { class: "mfg-label", for: "mfg-init-flow-step",
                            "Flow step"
                            select {
                                id: "mfg-init-flow-step",
                                class: "mfg-input",
                                disabled: assign_busy || assign_uncertain,
                                value: "{f_step.read()}",
                                onchange: move |event| f_step.set(event.value()),
                                option { value: "", "Choose flow step" }
                                for step in &flow.steps {
                                    option { key: "{step.key}", value: "{step.key}", "{step.action}" }
                                }
                            }
                        }
                        label { class: "mfg-label", for: "mfg-init-flow-user",
                            "Responsible user id"
                            input {
                                id: "mfg-init-flow-user",
                                class: "mfg-input",
                                disabled: assign_busy || assign_uncertain,
                                value: "{f_user.read()}",
                                oninput: move |event| f_user.set(event.value()),
                            }
                        }
                        label { class: "mfg-label", for: "mfg-init-flow-reason",
                            "Assignment reason"
                            input {
                                id: "mfg-init-flow-reason",
                                class: "mfg-input",
                                disabled: assign_busy || assign_uncertain,
                                value: "{f_flow_reason.read()}",
                                oninput: move |event| f_flow_reason.set(event.value()),
                            }
                        }
                        if let Some(message) = &flow_problem_now {
                            p { class: "mfg-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &assign_error {
                            {fail_block(error, retry_assign)}
                        }
                            if can_discard(assign_error.as_ref(), assign_busy) {
                                {discard_block(Callback::new(move |_: ()| {
                                    clear_hold(flow_intent, flow_key, flow_problem);
                                    let mut r = assign_done;
                                    r.restart();
                                }))}
                            }
                        if let Some(done) = &assign_receipt {
                            div { class: "mfg-done", role: "status",
                                p { class: "mfg-empty-title", "Flow assigned" }
                                p { class: "mfg-muted",
                                    "Count {done.id} flow is at version {done.version}. Reload to review the assignment."
                                }
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        flow_intent.set(None);
                                        flow_key.set(String::new());
                                        flow_problem.set(None);
                                        let mut r = assign_done;
                                        r.restart();
                                        let mut s = flow_source;
                                        s.restart();
                                    },
                                    "Reload flow"
                                }
                            }
                        } else {
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    disabled: assign_busy,
                                    onclick: move |_| {
                                        let Some(current_flow) = flow_now.clone() else {
                                            return;
                                        };
                                        let draft = match draft_flow_assign(
                                            &current_flow,
                                            &f_step.read(),
                                            &f_user.read(),
                                            &f_flow_reason.read(),
                                        ) {
                                            Ok(draft) => draft,
                                            Err(message) => {
                                                flow_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        flow_problem.set(None);
                                        let prior = flow_intent.read().clone();
                                        let held_key = flow_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &draft, &held_key, live_uncertain(assign_uncertain, assign_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                flow_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => flow_key.set(fresh),
                                                None => {
                                                    flow_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        flow_intent.set(Some(draft));
                                        if reuse {
                                            let mut r = assign_done;
                                            r.restart();
                                        }
                                    },
                                    "Assign this count only"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn page_currency(page: &InitialView) -> String {
    page.currency.clone().unwrap_or_default()
}

fn readiness_word(ready: bool, word: &str) -> &'static str {
    match (ready, word) {
        (true, "Configured") => "Configured",
        (true, _) => "Ready",
        (false, _) => "Not ready",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UpdateIntent {
    id: String,
    input: ResourceInput,
    expected: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CalIntent {
    id: String,
    input: SaveCalendar,
}

fn weekdays_text(days: &[i64]) -> String {
    days.iter()
        .map(|day| day.to_string())
        .collect::<Vec<String>>()
        .join(",")
}

#[allow(non_snake_case)]
fn resource_panel(port: Arc<dyn ManufacturingPort>) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let list = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.list_resources().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut form_open = use_signal(|| false);
    let mut c_branch = use_signal(|| String::new());
    let mut c_code = use_signal(|| String::new());
    let mut c_name = use_signal(|| String::new());
    let mut c_daily = use_signal(|| String::new());
    let mut c_weekdays = use_signal(|| "1,2,3,4,5".to_owned());
    let mut c_status = use_signal(|| "active".to_owned());
    let mut create_intent = use_signal(|| None::<ResourceInput>);
    let mut create_key = use_signal(|| String::new());
    let mut create_problem = use_signal(|| None::<String>);
    let create_done = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let cur = create_intent.read().clone();
            match cur {
                Some(draft) => {
                    let key = create_key.read().clone();
                    Some(p.create_resource(&draft, &key).await)
                }
                None => None,
            }
        }
    });
    let mut u_code = use_signal(|| String::new());
    let mut u_name = use_signal(|| String::new());
    let mut u_daily = use_signal(|| String::new());
    let mut u_weekdays = use_signal(|| "1,2,3,4,5".to_owned());
    let mut u_status = use_signal(|| "active".to_owned());
    let mut update_intent = use_signal(|| None::<UpdateIntent>);
    let mut update_key = use_signal(|| String::new());
    let mut update_problem = use_signal(|| None::<String>);
    let update_done = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let cur = update_intent.read().clone();
            match cur {
                Some(intent) => {
                    let key = update_key.read().clone();
                    Some(
                        p.update_resource(&intent.id, &intent.input, intent.expected, &key)
                            .await,
                    )
                }
                None => None,
            }
        }
    });
    let mut k_date = use_signal(|| String::new());
    let mut k_minutes = use_signal(|| String::new());
    let mut k_reason = use_signal(|| String::new());
    let mut cal_intent = use_signal(|| None::<CalIntent>);
    let mut cal_key = use_signal(|| String::new());
    let mut cal_problem = use_signal(|| None::<String>);
    let cal_done = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let cur = cal_intent.read().clone();
            match cur {
                Some(intent) => {
                    let key = cal_key.read().clone();
                    Some(p.save_calendar(&intent.id, &intent.input, &key).await)
                }
                None => None,
            }
        }
    });
    let scope_pending = port_stale(&live_port, &port);
    let held_uncertain = scope_pending && {
        let create_now = create_intent.read().clone();
        let create_held_key = create_key.read().clone();
        let update_now = update_intent.read().clone();
        let cal_now = cal_intent.read().clone();
        held_scope_uncertain(
            create_now.is_some(),
            !create_held_key.is_empty(),
            create_done.pending(),
            held_settled(&*create_done.read(), |done| {
                create_now.as_ref().is_some_and(|intent| {
                    resource_create_receipt_ok(intent, &create_held_key, done)
                })
            }),
        ) || held_scope_uncertain(
            update_now.is_some(),
            !update_key.read().is_empty(),
            update_done.pending(),
            held_settled(&*update_done.read(), |done| {
                update_now.as_ref().is_some_and(|intent| {
                    resource_update_receipt_ok(&intent.id, &intent.input, intent.expected, done)
                })
            }),
        ) || held_scope_uncertain(
            cal_now.is_some(),
            !cal_key.read().is_empty(),
            cal_done.pending(),
            held_settled(&*cal_done.read(), |done| {
                cal_now.as_ref().is_some_and(|intent| {
                    calendar_receipt_ok(&intent.id, &intent.input, done)
                })
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live_port.set(port.clone());
        clear(list);
        clear(create_done);
        clear(update_done);
        clear(cal_done);
        picked.set(None);
        form_open.set(false);
        c_branch.set(String::new());
        c_code.set(String::new());
        c_name.set(String::new());
        c_daily.set(String::new());
        c_weekdays.set("1,2,3,4,5".to_owned());
        c_status.set("active".to_owned());
        create_intent.set(None);
        create_key.set(String::new());
        create_problem.set(None);
        u_code.set(String::new());
        u_name.set(String::new());
        u_daily.set(String::new());
        u_weekdays.set("1,2,3,4,5".to_owned());
        u_status.set("active".to_owned());
        update_intent.set(None);
        update_key.set(String::new());
        update_problem.set(None);
        k_date.set(String::new());
        k_minutes.set(String::new());
        k_reason.set(String::new());
        cal_intent.set(None);
        cal_key.set(String::new());
        cal_problem.set(None);
    }
    let got = list.read();
    let (rows, items, list_error, list_access, page_now) = match view((*got).as_ref()) {
        View::Ready(page) => (
            resource_rows(page),
            page.items.clone(),
            None,
            page.access.clone(),
            Some(page.clone()),
        ),
        View::Fail(error) => (Vec::new(), Vec::new(), Some(error.clone()), Access::none(), None),
        View::Wait => (Vec::new(), Vec::new(), None, Access::none(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let current = want
        .as_ref()
        .and_then(|id| items.iter().find(|item| &item.id == id).cloned());
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_create = Callback::new(move |_: ()| {
        create_problem.set(None);
        let mut r = create_done;
        r.restart();
        let mut l = list;
        l.restart();
    });
    let retry_update = Callback::new(move |_: ()| {
        update_problem.set(None);
        let mut r = update_done;
        r.restart();
        let mut l = list;
        l.restart();
    });
    let retry_cal = Callback::new(move |_: ()| {
        cal_problem.set(None);
        let mut r = cal_done;
        r.restart();
        let mut l = list;
        l.restart();
    });
    let got_create = create_done.read();
    let create_intent_now = create_intent.read().clone();
    let create_key_now = create_key.read().clone();
    let (create_receipt, create_error) = match ((*got_create).as_ref(), &create_intent_now) {
        (Some(Some(Ok(done))), Some(intent))
            if resource_create_receipt_ok(intent, &create_key_now, done) =>
        {
            (Some(done.clone()), None)
        }
        (Some(Some(Ok(_))), Some(_)) => (
            None,
            Some(ManufacturingError::Unavailable(
                "planning resource command result does not match the submitted change".to_owned(),
            )),
        ),
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let create_busy = create_intent_now.is_some() && (*got_create).is_none();
    let create_uncertain = create_busy || create_error.as_ref().is_some_and(ambiguous);
    let got_update = update_done.read();
    let update_intent_now = update_intent.read().clone();
    let update_mine = update_intent_now
        .as_ref()
        .zip(want.as_ref())
        .is_some_and(|(intent, selected)| intent.id == *selected);
    let (update_receipt, update_error) = if update_mine {
        match ((*got_update).as_ref(), &update_intent_now) {
            (Some(Some(Ok(done))), Some(intent))
                if resource_update_receipt_ok(&intent.id, &intent.input, intent.expected, done) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Some(Ok(_))), Some(_)) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "planning resource command result does not match the submitted change"
                        .to_owned(),
                )),
            ),
            (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let update_busy = update_mine && (*got_update).is_none();
    let update_uncertain = update_busy || update_error.as_ref().is_some_and(ambiguous);
    let got_cal = cal_done.read();
    let cal_intent_now = cal_intent.read().clone();
    let cal_mine = cal_intent_now
        .as_ref()
        .zip(want.as_ref())
        .is_some_and(|(intent, selected)| intent.id == *selected);
    let (cal_receipt, cal_error) = if cal_mine {
        match ((*got_cal).as_ref(), &cal_intent_now) {
            (Some(Some(Ok(done))), Some(intent))
                if calendar_receipt_ok(&intent.id, &intent.input, done) =>
            {
                (Some(done.clone()), None)
            }
            (Some(Some(Ok(_))), Some(_)) => (
                None,
                Some(ManufacturingError::Unavailable(
                    "planning calendar command result does not match the submitted change"
                        .to_owned(),
                )),
            ),
            (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        }
    } else {
        (None, None)
    };
    let cal_busy = cal_mine && (*got_cal).is_none();
    let cal_uncertain = cal_busy || cal_error.as_ref().is_some_and(ambiguous);
    let access_ok = resource_access_ok(&list_access);
    let form_now = *form_open.read();
    let branch_now = c_branch.read().clone();
    let code_now = c_code.read().clone();
    let name_now = c_name.read().clone();
    let daily_now = c_daily.read().clone();
    let weekdays_now = c_weekdays.read().clone();
    let status_now = c_status.read().clone();
    let create_problem_now = create_problem.read().clone();
    let u_code_now = u_code.read().clone();
    let u_name_now = u_name.read().clone();
    let u_daily_now = u_daily.read().clone();
    let u_weekdays_now = u_weekdays.read().clone();
    let u_status_now = u_status.read().clone();
    let update_problem_now = update_problem.read().clone();
    let k_date_now = k_date.read().clone();
    let k_minutes_now = k_minutes.read().clone();
    let k_reason_now = k_reason.read().clone();
    let cal_problem_now = cal_problem.read().clone();
    let days_now = match (&page_now, &want) {
        (Some(page), Some(id)) => calendar_for(page, id),
        _ => Vec::new(),
    };
    rsx! {
            section { class: "mfg-card", aria_label: "Production resources",
                h2 { class: "mfg-h2", "Production resources" }
                if let Some(note) = resource_note(&list_access) {
                    p { class: "mfg-muted", "{note}" }
                }
                if access_ok {
                div { class: "mfg-actions",
                    button {
                        class: "mfg-btn",
                        type: "button",
                        onclick: move |_| {
                            if !create_uncertain {
                                create_intent.set(None);
                                match mint() {
                                    Some(fresh) => {
                                        create_key.set(fresh);
                                        create_problem.set(None);
                                    }
                                    None => {
                                        create_key.set(String::new());
                                        create_problem.set(Some(NONCE_TEXT.to_owned()));
                                    }
                                }
                            }
                            form_open.set(true);
                        },
                        "New production resource"
                    }
                }
                }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "mfg-empty",
                        p { class: "mfg-empty-title", "No production resources yet" }
                        p { class: "mfg-muted", "New production resources will appear here as soon as they arrive." }
                    }
                }
                div { class: "mfg-rows",
                    for resource in items.clone() {
                        button {
                            key: "{resource.id}",
                            class: if want.as_ref() == Some(&resource.id) { "mfg-row mfg-row-active" } else { "mfg-row" },
                            aria_pressed: if want.as_ref() == Some(&resource.id) { "true" } else { "false" },
                            onclick: {
                                let rid = resource.id.clone();
                                let rcode = resource.code.clone();
                                let rname = resource.name.clone();
                                let rdaily = resource.daily_minutes.to_string();
                                let rdays = weekdays_text(&resource.work_weekdays);
                                let rstatus = resource.status.clone();
                                move |_| {
                                    u_code.set(rcode.clone());
                                    u_name.set(rname.clone());
                                    u_daily.set(rdaily.clone());
                                    u_weekdays.set(rdays.clone());
                                    u_status.set(rstatus.clone());
                                    update_intent.set(None);
                                    update_key.set(String::new());
                                    update_problem.set(None);
                                    cal_intent.set(None);
                                    cal_key.set(String::new());
                                    cal_problem.set(None);
                                    picked.set(Some(rid.clone()));
                                }
                            },
                            span {
                                span { class: "mfg-row-title", "{resource.name}" }
                                span { class: "mfg-row-sub", "{resource.code} · {resource.status} · {resource.branch_id}" }
                            }
                            span { class: "mfg-row-amount", "{resource.daily_minutes} min/day" }
                        }
                    }
                }
                if form_now && access_ok {
                    div { class: "mfg-review",
                        label { class: "mfg-label", for: "mfg-res-branch",
                            "Branch id"
                            input {
                                id: "mfg-res-branch",
                                class: "mfg-input",
                                disabled: create_busy || create_uncertain,
                                value: "{branch_now}",
                                oninput: move |event| c_branch.set(event.value()),
                            }
                        }
                        label { class: "mfg-label", for: "mfg-res-code",
                            "Resource code"
                            input {
                                id: "mfg-res-code",
                                class: "mfg-input",
                                disabled: create_busy || create_uncertain,
                                value: "{code_now}",
                                oninput: move |event| c_code.set(event.value()),
                            }
                        }
                        label { class: "mfg-label", for: "mfg-res-name",
                            "Resource name"
                            input {
                                id: "mfg-res-name",
                                class: "mfg-input",
                                disabled: create_busy || create_uncertain,
                                value: "{name_now}",
                                oninput: move |event| c_name.set(event.value()),
                            }
                        }
                        label { class: "mfg-label", for: "mfg-res-daily",
                            "Daily minutes"
                            input {
                                id: "mfg-res-daily",
                                class: "mfg-input",
                                disabled: create_busy || create_uncertain,
                                value: "{daily_now}",
                                oninput: move |event| c_daily.set(event.value()),
                            }
                        }
                        label { class: "mfg-label", for: "mfg-res-weekdays",
                            "Working weekdays, 0 is Sunday to 6 is Saturday"
                            input {
                                id: "mfg-res-weekdays",
                                class: "mfg-input",
                                disabled: create_busy || create_uncertain,
                                value: "{weekdays_now}",
                                oninput: move |event| c_weekdays.set(event.value()),
                            }
                        }
                        label { class: "mfg-label", for: "mfg-res-status",
                            "Status"
                            select {
                                id: "mfg-res-status",
                                class: "mfg-input",
                                disabled: create_busy || create_uncertain,
                                value: "{status_now}",
                                onchange: move |event| c_status.set(event.value()),
                                option { value: "active", "Active" }
                                option { value: "archived", "Archived" }
                            }
                        }
                        if let Some(message) = &create_problem_now {
                            p { class: "mfg-error", role: "alert", "{message}" }
                        }
                        if let Some(error) = &create_error {
                            {fail_block(error, retry_create)}
                        }
                            if can_discard(create_error.as_ref(), create_busy) {
                                {discard_block(Callback::new(move |_: ()| {
                                    clear_hold(create_intent, create_key, create_problem);
                                    let mut r = create_done;
                                    r.restart();
                                }))}
                            }
                        if let Some(done) = &create_receipt {
                            div { class: "mfg-done", role: "status",
                                p { class: "mfg-empty-title", "Resource created" }
                                p { class: "mfg-muted",
                                    "Resource is now {done.status} at version {done.version}."
                                }
                                button {
                                    class: "mfg-btn mfg-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        create_intent.set(None);
                                        create_key.set(String::new());
                                        create_problem.set(None);
                                        form_open.set(false);
                                        let mut r = create_done;
                                        r.restart();
                                        let mut l = list;
                                        l.restart();
                                    },
                                    "Reload resources"
                                }
                            }
                        } else {
                            div { class: "mfg-actions",
                                button {
                                    class: "mfg-btn",
                                    type: "button",
                                    disabled: create_busy,
                                    onclick: move |_| {
                                        let draft = match draft_resource(
                                            &c_branch.read(),
                                            &c_code.read(),
                                            &c_name.read(),
                                            &c_daily.read(),
                                            &c_weekdays.read(),
                                            &c_status.read(),
                                        ) {
                                            Ok(draft) => draft,
                                            Err(message) => {
                                                create_problem.set(Some(message));
                                                return;
                                            }
                                        };
                                        create_problem.set(None);
                                        let prior = create_intent.read().clone();
                                        let held_key = create_key.read().clone();
                                        let decision =
                                            hold_decision(&prior, &draft, &held_key, live_uncertain(create_uncertain, create_done.pending()));
                                        let reuse = decision == HoldDecision::Reuse;
                                        match decision {
                                            HoldDecision::Blocked => {
                                                create_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                return;
                                            }
                                            HoldDecision::Fresh => match mint() {
                                                Some(fresh) => create_key.set(fresh),
                                                None => {
                                                    create_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            },
                                            HoldDecision::Reuse => {}
                                        }
                                        create_intent.set(Some(draft));
                                        if reuse {
                                            let mut r = create_done;
                                            r.restart();
                                        }
                                    },
                                    "Create resource"
                                }
                            }
                        }
                    }
                }
            }
            if let Some(resource) = &current {
                section { class: "mfg-card", aria_label: "Production resource record",
                    h2 { class: "mfg-h2", "Resource {resource.name}" }
                    dl { class: "mfg-fields",
                        div { class: "mfg-field",
                            dt { "Code" }
                            dd { "{resource.code}" }
                        }
                        div { class: "mfg-field",
                            dt { "Branch" }
                            dd { "{resource.branch_id}" }
                        }
                        div { class: "mfg-field",
                            dt { "Daily minutes" }
                            dd { "{resource.daily_minutes}" }
                        }
                        div { class: "mfg-field",
                            dt { "Working weekdays" }
                            dd { "{weekdays_text(&resource.work_weekdays)}" }
                        }
                        div { class: "mfg-field",
                            dt { "Status" }
                            dd { "{resource.status}" }
                        }
                        div { class: "mfg-field",
                            dt { "Version" }
                            dd { "{resource.version}" }
                        }
                    }
                    h3 { class: "mfg-h2", "Calendar overrides" }
                    if days_now.is_empty() {
                        p { class: "mfg-muted", "No calendar overrides for this resource yet." }
                    }
                    for day in days_now.clone() {
                        p { class: "mfg-muted", "{day.work_date} · {day.available_minutes} min · version {day.version} · {day.reason}" }
                    }
                    if access_ok {
                        div { class: "mfg-review",
                            h3 { class: "mfg-h2", "Update resource version {resource.version}" }
                            label { class: "mfg-label", for: "mfg-res-u-code",
                                "Resource code"
                                input {
                                    id: "mfg-res-u-code",
                                    class: "mfg-input",
                                    disabled: update_busy || update_uncertain,
                                    value: "{u_code_now}",
                                    oninput: move |event| u_code.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-res-u-name",
                                "Resource name"
                                input {
                                    id: "mfg-res-u-name",
                                    class: "mfg-input",
                                    disabled: update_busy || update_uncertain,
                                    value: "{u_name_now}",
                                    oninput: move |event| u_name.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-res-u-daily",
                                "Daily minutes"
                                input {
                                    id: "mfg-res-u-daily",
                                    class: "mfg-input",
                                    disabled: update_busy || update_uncertain,
                                    value: "{u_daily_now}",
                                    oninput: move |event| u_daily.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-res-u-weekdays",
                                "Working weekdays, 0 is Sunday to 6 is Saturday"
                                input {
                                    id: "mfg-res-u-weekdays",
                                    class: "mfg-input",
                                    disabled: update_busy || update_uncertain,
                                    value: "{u_weekdays_now}",
                                    oninput: move |event| u_weekdays.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-res-u-status",
                                "Status"
                                select {
                                    id: "mfg-res-u-status",
                                    class: "mfg-input",
                                    disabled: update_busy || update_uncertain,
                                    value: "{u_status_now}",
                                    onchange: move |event| u_status.set(event.value()),
                                    option { value: "active", "Active" }
                                    option { value: "archived", "Archived" }
                                }
                            }
                            if let Some(message) = &update_problem_now {
                                p { class: "mfg-error", role: "alert", "{message}" }
                            }
                            if let Some(error) = &update_error {
                                {fail_block(error, retry_update)}
                            }
                                if can_discard(update_error.as_ref(), update_busy) {
                                    {discard_block(Callback::new(move |_: ()| {
                                        clear_hold(update_intent, update_key, update_problem);
                                        let mut r = update_done;
                                        r.restart();
                                    }))}
                                }
                            if let Some(done) = &update_receipt {
                                div { class: "mfg-done", role: "status",
                                    p { class: "mfg-empty-title", "Resource updated" }
                                    p { class: "mfg-muted",
                                        "Resource is now {done.status} at version {done.version}."
                                    }
                                    button {
                                        class: "mfg-btn mfg-btn-ghost",
                                        type: "button",
                                        onclick: move |_| {
                                            update_intent.set(None);
                                            update_key.set(String::new());
                                            update_problem.set(None);
                                            let mut r = update_done;
                                            r.restart();
                                            let mut l = list;
                                            l.restart();
                                        },
                                        "Reload resource"
                                    }
                                }
                            } else {
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: update_busy,
                                        onclick: {
                                            let branch_id = resource.branch_id.clone();
                                            let rid = resource.id.clone();
                                            let rversion = resource.version;
                                            move |_| {
                                                let draft = match draft_resource(
                                                    &branch_id,
                                                    &u_code.read(),
                                                    &u_name.read(),
                                                    &u_daily.read(),
                                                    &u_weekdays.read(),
                                                    &u_status.read(),
                                                ) {
                                                    Ok(draft) => draft,
                                                    Err(message) => {
                                                        update_problem.set(Some(message));
                                                        return;
                                                    }
                                                };
                                                update_problem.set(None);
                                                let intent = UpdateIntent {
                                                    id: rid.clone(),
                                                    input: draft,
                                                    expected: rversion,
                                                };
                                                let prior = update_intent.read().clone();
                                                let held_key = update_key.read().clone();
                                                let decision =
                                                    hold_decision(&prior, &intent, &held_key, live_uncertain(update_uncertain, update_done.pending()));
                                                let reuse = decision == HoldDecision::Reuse;
                                                match decision {
                                                    HoldDecision::Blocked => {
                                                        update_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                        return;
                                                    }
                                                    HoldDecision::Fresh => match mint() {
                                                        Some(fresh) => update_key.set(fresh),
                                                        None => {
                                                            update_problem.set(Some(NONCE_TEXT.to_owned()));
                                                            return;
                                                        }
                                                    },
                                                    HoldDecision::Reuse => {}
                                                }
                                                update_intent.set(Some(intent));
                                                if reuse {
                                                    let mut r = update_done;
                                                    r.restart();
                                                }
                                            }
                                        },
                                        "Update resource"
                                    }
                                }
                            }
                            h3 { class: "mfg-h2", "Set a calendar override" }
                            p { class: "mfg-muted",
                                "Available minutes for a work date at resource version {resource.version}. A date with no override starts at calendar version 0."
                            }
                            label { class: "mfg-label", for: "mfg-res-k-date",
                                "Work date"
                                input {
                                    id: "mfg-res-k-date",
                                    class: "mfg-input",
                                    disabled: cal_busy || cal_uncertain,
                                    value: "{k_date_now}",
                                    oninput: move |event| k_date.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-res-k-minutes",
                                "Available minutes"
                                input {
                                    id: "mfg-res-k-minutes",
                                    class: "mfg-input",
                                    disabled: cal_busy || cal_uncertain,
                                    value: "{k_minutes_now}",
                                    oninput: move |event| k_minutes.set(event.value()),
                                }
                            }
                            label { class: "mfg-label", for: "mfg-res-k-reason",
                                "Override reason"
                                input {
                                    id: "mfg-res-k-reason",
                                    class: "mfg-input",
                                    disabled: cal_busy || cal_uncertain,
                                    value: "{k_reason_now}",
                                    oninput: move |event| k_reason.set(event.value()),
                                }
                            }
                            if let Some(message) = &cal_problem_now {
                                p { class: "mfg-error", role: "alert", "{message}" }
                            }
                            if let Some(error) = &cal_error {
                                {fail_block(error, retry_cal)}
                            }
                                if can_discard(cal_error.as_ref(), cal_busy) {
                                    {discard_block(Callback::new(move |_: ()| {
                                        clear_hold(cal_intent, cal_key, cal_problem);
                                        let mut r = cal_done;
                                        r.restart();
                                    }))}
                                }
                            if let Some(done) = &cal_receipt {
                                div { class: "mfg-done", role: "status",
                                    p { class: "mfg-empty-title", "Calendar override saved" }
                                    p { class: "mfg-muted",
                                        "{done.work_date} is now at calendar version {done.version}."
                                    }
                                    button {
                                        class: "mfg-btn mfg-btn-ghost",
                                        type: "button",
                                        onclick: move |_| {
                                            cal_intent.set(None);
                                            cal_key.set(String::new());
                                            cal_problem.set(None);
                                            let mut r = cal_done;
                                            r.restart();
                                            let mut l = list;
                                            l.restart();
                                        },
                                        "Reload calendar"
                                    }
                                }
                            } else {
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: cal_busy,
                                        onclick: {
                                            let rid = resource.id.clone();
                                            let rversion = resource.version;
                                            let page = page_now.clone();
                                            move |_| {
                                                let expected = match &page {
                                                    Some(page) => calendar_expected(page, &rid, &k_date.read()),
                                                    None => 0,
                                                };
                                                let draft = match draft_calendar(
                                                    &k_date.read(),
                                                    &k_minutes.read(),
                                                    &k_reason.read(),
                                                    rversion,
                                                    expected,
                                                ) {
                                                    Ok(draft) => draft,
                                                    Err(message) => {
                                                        cal_problem.set(Some(message));
                                                        return;
                                                    }
                                                };
                                                cal_problem.set(None);
                                                let intent = CalIntent {
                                                    id: rid.clone(),
                                                    input: draft,
                                                };
                                                let prior = cal_intent.read().clone();
                                                let held_key = cal_key.read().clone();
                                                let decision =
                                                    hold_decision(&prior, &intent, &held_key, live_uncertain(cal_uncertain, cal_done.pending()));
                                                let reuse = decision == HoldDecision::Reuse;
                                                match decision {
                                                    HoldDecision::Blocked => {
                                                        cal_problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                                        return;
                                                    }
                                                    HoldDecision::Fresh => match mint() {
                                                        Some(fresh) => cal_key.set(fresh),
                                                        None => {
                                                            cal_problem.set(Some(NONCE_TEXT.to_owned()));
                                                            return;
                                                        }
                                                    },
                                                    HoldDecision::Reuse => {}
                                                }
                                                cal_intent.set(Some(intent));
                                                if reuse {
                                                    let mut r = cal_done;
                                                    r.restart();
                                                }
                                            }
                                        },
                                        "Save calendar override"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if current.is_none() {
                if let Some(id) = &want {
                    section { class: "mfg-card", aria_label: "Production resource record",
                        h2 { class: "mfg-h2", "Resource {id}" }
                        if list_error.is_none() && !waiting {
                            {not_found("Production resource")}
                        }
                    }
                }
            }
    }
}

#[allow(non_snake_case)]
pub fn ResourceList(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Production resources", &holding_slug)}
            {resource_panel(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn PostingPreparation(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let prep_res = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.prep_view().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let prof_res = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.profiles_view().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let post_res = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.posting_view().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let mut f_kind = use_signal(|| "charts".to_owned());
    let mut f_name = use_signal(|| String::new());
    let mut f_basis = use_signal(|| String::new());
    let mut f_chart = use_signal(|| String::new());
    let mut f_code = use_signal(|| String::new());
    let mut f_category = use_signal(|| "asset".to_owned());
    let mut f_currency = use_signal(|| "THB".to_owned());
    let mut f_control = use_signal(|| "none".to_owned());
    let mut f_start = use_signal(|| String::new());
    let mut f_end = use_signal(|| String::new());
    let mut f_date = use_signal(|| String::new());
    let mut f_amount = use_signal(|| String::new());
    let mut f_note = use_signal(|| String::new());
    let mut f_reason = use_signal(|| String::new());
    let mut f_action = use_signal(|| "approve".to_owned());
    let mut f_profile = use_signal(|| String::new());
    let mut f_pchart = use_signal(|| String::new());
    let mut f_inv = use_signal(|| String::new());
    let mut f_wip = use_signal(|| String::new());
    let mut f_labor = use_signal(|| String::new());
    let mut f_overhead = use_signal(|| String::new());
    let mut f_scrap = use_signal(|| String::new());
    let mut intent = use_signal(|| None::<PrepIntent>);
    let mut intent_key = use_signal(|| String::new());
    let mut problem = use_signal(|| None::<String>);
    let done_res = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let cur = intent.read().clone();
            match cur {
                Some(claimed) => {
                    let key = intent_key.read().clone();
                    Some(match &claimed {
                        PrepIntent::Chart(draft) => {
                            p.create_prep_chart(draft, &key).await.map(PrepDone::Chart)
                        }
                        PrepIntent::Account(draft) => {
                            p.create_prep_account(draft, &key).await.map(PrepDone::Account)
                        }
                        PrepIntent::Period(draft) => {
                            p.create_prep_period(draft, &key).await.map(PrepDone::Period)
                        }
                        PrepIntent::Rate(draft) => {
                            p.confirm_prep_rate(draft, &key).await.map(PrepDone::Rate)
                        }
                        PrepIntent::Profile(draft) => {
                            p.create_prep_profile(draft, &key).await.map(PrepDone::Profile)
                        }
                        PrepIntent::Decision(id, draft) => p
                            .decide_prep_profile(id, draft, &key)
                            .await
                            .map(PrepDone::Decision),
                    })
                }
                None => None,
            }
        }
    });
    let scope_pending = port_stale(&live_port, &port);
    let held_uncertain = scope_pending && {
        let now = intent.read().clone();
        let held_key = intent_key.read().clone();
        held_scope_uncertain(
            now.is_some(),
            !held_key.is_empty(),
            done_res.pending(),
            held_settled(&*done_res.read(), |done| {
                now.as_ref()
                    .is_some_and(|claimed| prep_receipt_ok(claimed, &held_key, done))
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live_port.set(port.clone());
        clear(prep_res);
        clear(prof_res);
        clear(post_res);
        clear(done_res);
        f_kind.set("charts".to_owned());
        f_name.set(String::new());
        f_basis.set(String::new());
        f_chart.set(String::new());
        f_code.set(String::new());
        f_category.set("asset".to_owned());
        f_currency.set("THB".to_owned());
        f_control.set("none".to_owned());
        f_start.set(String::new());
        f_end.set(String::new());
        f_date.set(String::new());
        f_amount.set(String::new());
        f_note.set(String::new());
        f_reason.set(String::new());
        f_action.set("approve".to_owned());
        f_profile.set(String::new());
        f_pchart.set(String::new());
        f_inv.set(String::new());
        f_wip.set(String::new());
        f_labor.set(String::new());
        f_overhead.set(String::new());
        f_scrap.set(String::new());
        intent.set(None);
        intent_key.set(String::new());
        problem.set(None);
    }
    let got_prep = prep_res.read();
    let (prep_now, prep_error) = match view((*got_prep).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let got_prof = prof_res.read();
    let (prof_now, prof_error) = match view((*got_prof).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let got_post = post_res.read();
    let (posting_now, posting_error) = match view((*got_post).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let waiting = (*got_prep).is_none() || (*got_prof).is_none() || (*got_post).is_none();
    let mapped_inventory = posting_now
        .as_ref()
        .and_then(|page| posting_mapped_inventory(page));
    let mapped_chart = posting_now
        .as_ref()
        .and_then(|page| page.configuration.as_ref())
        .map(|config| config.chart_id.clone())
        .or_else(|| prof_now.as_ref().and_then(|page| page.chart_id.clone()));
    let retry_prep = Callback::new(move |_: ()| {
        let mut r = prep_res;
        r.restart();
    });
    let retry_prof = Callback::new(move |_: ()| {
        let mut r = prof_res;
        r.restart();
    });
    let retry_post = Callback::new(move |_: ()| {
        let mut r = post_res;
        r.restart();
    });
    let retry_done = Callback::new(move |_: ()| {
        problem.set(None);
        let mut r = done_res;
        r.restart();
        let mut a = prep_res;
        a.restart();
        let mut b = prof_res;
        b.restart();
    });
    let got_done = done_res.read();
    let intent_now = intent.read().clone();
    let key_now = intent_key.read().clone();
    let (receipt, done_error) = match ((*got_done).as_ref(), &intent_now) {
        (Some(Some(Ok(done))), Some(claimed)) if prep_receipt_ok(claimed, &key_now, done) => {
            (Some(done.clone()), None)
        }
        (Some(Some(Ok(_))), Some(_)) => (
            None,
            Some(ManufacturingError::Unavailable(
                "manufacturing posting preparation receipt does not match the submitted change"
                    .to_owned(),
            )),
        ),
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let busy = intent_now.is_some() && (*got_done).is_none();
    let uncertain = busy || done_error.as_ref().is_some_and(ambiguous);
    let kind_now = f_kind.read().clone();
    let problem_now = problem.read().clone();
    let can_chart = prep_now.as_ref().is_some_and(|page| page.can_create_chart);
    let can_account = prep_now
        .as_ref()
        .is_some_and(|page| page.can_create_account && !page.charts.is_empty());
    let can_period = prep_now.as_ref().is_some_and(|page| page.can_create_period);
    let can_rate = prep_now.as_ref().is_some_and(|page| page.can_confirm_rate);
    let can_profile = prof_now.as_ref().is_some_and(|page| page.can_prepare)
        && mapped_inventory.is_some();
    let review_target = prof_now.as_ref().and_then(|page| {
        page.profiles
            .iter()
            .find(|profile| profile.id == f_profile.read().clone())
            .cloned()
    });
    let can_decide = review_target
        .as_ref()
        .is_some_and(|profile| !profile_decision_actions(profile).is_empty());
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Manufacturing posting preparation", &holding_slug)}
            section { class: "mfg-card", aria_label: "Manufacturing posting preparation",
                h2 { class: "mfg-h2", "Prepare and review production posting references" }
                p { class: "mfg-muted", "Create the actual missing THB chart, accounts, period and rate, then prepare a production profile for a different reviewer. Nothing is created automatically." }
                if let Some(error) = &prep_error {
                    {fail_block(error, retry_prep)}
                }
                if let Some(error) = &prof_error {
                    {fail_block(error, retry_prof)}
                }
                if let Some(error) = &posting_error {
                    {fail_block(error, retry_post)}
                }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(page) = &posting_now {
                    if let Some(note) = posting_note(page) {
                        p { class: "mfg-muted", "{note}" }
                    }
                }
                if let Some(page) = &prep_now {
                    if let Some(note) = prep_note(page) {
                        p { class: "mfg-muted", "{note}" }
                    }
                    dl { class: "mfg-fields",
                        div { class: "mfg-field", dt { "THB charts" } dd { "{page.charts.len()}" } }
                        div { class: "mfg-field", dt { "Actual accounts" } dd { "{page.accounts.len()}" } }
                    }
                    for period in page.periods.iter() {
                        p { class: "mfg-muted", "{period.name} · {period.start_date} — {period.end_date} · {period.state}" }
                    }
                    for rate in page.rates.iter() {
                        p { class: "mfg-muted", "1 USD = {rate.currency_per_usd} {rate.currency} · {rate.effective_date}" }
                    }
                }
                if let Some(page) = &prof_now {
                    if let Some(note) = profiles_note(page) {
                        p { class: "mfg-muted", "{note}" }
                    }
                    for profile in page.profiles.iter() {
                        p { class: "mfg-muted",
                            "Production profile · {profile.status} · v{profile.version} · {profile.currency}"
                        }
                        if !profile_decision_actions(profile).is_empty() {
                            p { class: "mfg-muted", "Awaiting an independent review decision." }
                        }
                    }
                }
                if prep_now.is_some() || prof_now.is_some() {
                    div { class: "mfg-actions",
                        if can_chart {
                            button {
                                class: "mfg-btn",
                                type: "button",
                                onclick: move |_| f_kind.set("charts".to_owned()),
                                "Create THB chart"
                            }
                        }
                        if can_account {
                            button {
                                class: "mfg-btn",
                                type: "button",
                                onclick: move |_| f_kind.set("accounts".to_owned()),
                                "Add actual account"
                            }
                        }
                        if can_period {
                            button {
                                class: "mfg-btn",
                                type: "button",
                                onclick: move |_| f_kind.set("periods".to_owned()),
                                "Create open period"
                            }
                        }
                        if can_rate {
                            button {
                                class: "mfg-btn",
                                type: "button",
                                onclick: move |_| f_kind.set("rates".to_owned()),
                                "Confirm manual rate"
                            }
                        }
                        if can_profile {
                            button {
                                class: "mfg-btn",
                                type: "button",
                                onclick: move |_| f_kind.set("profiles".to_owned()),
                                "Prepare production profile"
                            }
                        }
                        if can_decide {
                            button {
                                class: "mfg-btn",
                                type: "button",
                                onclick: move |_| f_kind.set("decision".to_owned()),
                                "Review production profile"
                            }
                        }
                    }
                }
                if let Some(message) = &problem_now {
                    p { class: "mfg-error", role: "alert", "{message}" }
                }
                if let Some(error) = &done_error {
                    {fail_block(error, retry_done)}
                }
                    if can_discard(done_error.as_ref(), busy) {
                        {discard_block(Callback::new(move |_: ()| {
                            clear_hold(intent, intent_key, problem);
                            let mut r = done_res;
                            r.restart();
                        }))}
                    }
                if let Some(done) = &receipt {
                    div { class: "mfg-done", role: "status",
                        p { class: "mfg-empty-title", "Posting preparation saved" }
                        p { class: "mfg-muted", "The saved reference is recorded. Reload the preparation status to review it." }
                        button {
                            class: "mfg-btn mfg-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                intent_key.set(String::new());
                                problem.set(None);
                                let mut r = done_res;
                                r.restart();
                                let mut a = prep_res;
                                a.restart();
                                let mut b = prof_res;
                                b.restart();
                            },
                            "Reload preparation"
                        }
                        if matches!(done, PrepDone::Profile(_) | PrepDone::Decision(_)) {
                            p { class: "mfg-muted", "Production profile command saved." }
                        }
                    }
                } else if (kind_now == "charts" && can_chart)
                    || (kind_now == "accounts" && can_account)
                    || (kind_now == "periods" && can_period)
                    || (kind_now == "rates" && can_rate)
                    || (kind_now == "profiles" && can_profile)
                    || (kind_now == "decision" && can_decide)
                {
                    div { class: "mfg-review",
                        if kind_now == "charts" {
                            label { class: "mfg-label", for: "mfg-prep-chart-name",
                                "Chart name"
                                input { id: "mfg-prep-chart-name", class: "mfg-input", disabled: busy || uncertain, value: "{f_name.read()}", oninput: move |event| f_name.set(event.value()) }
                            }
                            label { class: "mfg-label", for: "mfg-prep-chart-basis",
                                "Accounting basis"
                                input { id: "mfg-prep-chart-basis", class: "mfg-input", disabled: busy || uncertain, value: "{f_basis.read()}", oninput: move |event| f_basis.set(event.value()) }
                            }
                            p { class: "mfg-muted", "Functional currency · THB" }
                        }
                        if kind_now == "accounts" {
                            if let Some(page) = &prep_now {
                                label { class: "mfg-label", for: "mfg-prep-acct-chart",
                                    "Actual THB chart"
                                    select {
                                        id: "mfg-prep-acct-chart",
                                        class: "mfg-input",
                                        disabled: busy || uncertain,
                                        value: "{f_chart.read()}",
                                        onchange: move |event| f_chart.set(event.value()),
                                        option { value: "", "Choose an actual chart" }
                                        for chart in page.charts.iter().filter(|item| item.base_currency == "THB") {
                                            option { key: "{chart.id}", value: "{chart.id}", "{chart.name} · THB" }
                                        }
                                    }
                                }
                            }
                            label { class: "mfg-label", for: "mfg-prep-acct-code",
                                "Account code"
                                input { id: "mfg-prep-acct-code", class: "mfg-input", disabled: busy || uncertain, value: "{f_code.read()}", oninput: move |event| f_code.set(event.value()) }
                            }
                            label { class: "mfg-label", for: "mfg-prep-acct-name",
                                "Account name"
                                input { id: "mfg-prep-acct-name", class: "mfg-input", disabled: busy || uncertain, value: "{f_name.read()}", oninput: move |event| f_name.set(event.value()) }
                            }
                            label { class: "mfg-label", for: "mfg-prep-acct-category",
                                "Account category"
                                select {
                                    id: "mfg-prep-acct-category",
                                    class: "mfg-input",
                                    disabled: busy || uncertain,
                                    value: "{f_category.read()}",
                                    onchange: move |event| f_category.set(event.value()),
                                    for category in PREP_CATEGORIES {
                                        option { key: "{category}", value: "{category}", "{category}" }
                                    }
                                }
                            }
                            label { class: "mfg-label", for: "mfg-prep-acct-currency",
                                "Account currency"
                                input { id: "mfg-prep-acct-currency", class: "mfg-input", disabled: busy || uncertain, value: "{f_currency.read()}", oninput: move |event| f_currency.set(event.value().to_uppercase()) }
                            }
                            label { class: "mfg-label", for: "mfg-prep-acct-control",
                                "Control role"
                                select {
                                    id: "mfg-prep-acct-control",
                                    class: "mfg-input",
                                    disabled: busy || uncertain,
                                    value: "{f_control.read()}",
                                    onchange: move |event| f_control.set(event.value()),
                                    for control in PREP_CONTROLS {
                                        option { key: "{control}", value: "{control}", "{control}" }
                                    }
                                }
                            }
                        }
                        if kind_now == "periods" {
                            label { class: "mfg-label", for: "mfg-prep-period-name",
                                "Period name"
                                input { id: "mfg-prep-period-name", class: "mfg-input", disabled: busy || uncertain, value: "{f_name.read()}", oninput: move |event| f_name.set(event.value()) }
                            }
                            label { class: "mfg-label", for: "mfg-prep-period-start",
                                "Period start date"
                                input { id: "mfg-prep-period-start", class: "mfg-input", disabled: busy || uncertain, value: "{f_start.read()}", oninput: move |event| f_start.set(event.value()) }
                            }
                            label { class: "mfg-label", for: "mfg-prep-period-end",
                                "Period end date"
                                input { id: "mfg-prep-period-end", class: "mfg-input", disabled: busy || uncertain, value: "{f_end.read()}", oninput: move |event| f_end.set(event.value()) }
                            }
                        }
                        if kind_now == "rates" {
                            label { class: "mfg-label", for: "mfg-prep-rate-currency",
                                "Currency other than USD"
                                input { id: "mfg-prep-rate-currency", class: "mfg-input", disabled: busy || uncertain, value: "{f_currency.read()}", oninput: move |event| f_currency.set(event.value().to_uppercase()) }
                            }
                            label { class: "mfg-label", for: "mfg-prep-rate-date",
                                "Effective date"
                                input { id: "mfg-prep-rate-date", class: "mfg-input", disabled: busy || uncertain, value: "{f_date.read()}", oninput: move |event| f_date.set(event.value()) }
                            }
                            label { class: "mfg-label", for: "mfg-prep-rate-amount",
                                "Reviewed amount per USD"
                                input { id: "mfg-prep-rate-amount", class: "mfg-input", disabled: busy || uncertain, value: "{f_amount.read()}", oninput: move |event| f_amount.set(event.value()) }
                            }
                            label { class: "mfg-label", for: "mfg-prep-rate-note",
                                "Note"
                                input { id: "mfg-prep-rate-note", class: "mfg-input", disabled: busy || uncertain, value: "{f_note.read()}", oninput: move |event| f_note.set(event.value()) }
                            }
                        }
                        if kind_now == "profiles" {
                            if let Some(page) = &prof_now {
                                label { class: "mfg-label", for: "mfg-prep-prof-chart",
                                    "Mapped THB chart"
                                    select {
                                        id: "mfg-prep-prof-chart",
                                        class: "mfg-input",
                                        disabled: busy || uncertain,
                                        value: "{f_pchart.read()}",
                                        onchange: move |event| {
                                            f_pchart.set(event.value());
                                            f_inv.set(String::new());
                                            f_wip.set(String::new());
                                            f_labor.set(String::new());
                                            f_overhead.set(String::new());
                                            f_scrap.set(String::new());
                                        },
                                        option { value: "", "Choose the mapped chart" }
                                        for chart in page.charts.iter().filter(|item| Some(item.id.as_str()) == page.chart_id.as_deref()) {
                                            option { key: "{chart.id}", value: "{chart.id}", "{chart.name} · {chart.base_currency}" }
                                        }
                                    }
                                }
                                label { class: "mfg-label", for: "mfg-prep-prof-inv",
                                    "Inventory account"
                                    select {
                                        id: "mfg-prep-prof-inv",
                                        class: "mfg-input",
                                        disabled: busy || uncertain,
                                        value: "{f_inv.read()}",
                                        onchange: move |event| f_inv.set(event.value()),
                                        option { value: "", "Choose an actual account" }
                                        for account in profile_options(page, &f_pchart.read(), "inventoryAccountId", mapped_inventory.as_deref()) {
                                            option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name} · {account.currency}" }
                                        }
                                    }
                                }
                                label { class: "mfg-label", for: "mfg-prep-prof-wip",
                                    "WIP account"
                                    select {
                                        id: "mfg-prep-prof-wip",
                                        class: "mfg-input",
                                        disabled: busy || uncertain,
                                        value: "{f_wip.read()}",
                                        onchange: move |event| f_wip.set(event.value()),
                                        option { value: "", "Choose an actual account" }
                                        for account in profile_options(page, &f_pchart.read(), "wipAccountId", mapped_inventory.as_deref()) {
                                            option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name} · {account.currency}" }
                                        }
                                    }
                                }
                                label { class: "mfg-label", for: "mfg-prep-prof-labor",
                                    "Labor account"
                                    select {
                                        id: "mfg-prep-prof-labor",
                                        class: "mfg-input",
                                        disabled: busy || uncertain,
                                        value: "{f_labor.read()}",
                                        onchange: move |event| f_labor.set(event.value()),
                                        option { value: "", "Choose an actual account" }
                                        for account in profile_options(page, &f_pchart.read(), "laborAccountId", mapped_inventory.as_deref()) {
                                            option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name} · {account.currency}" }
                                        }
                                    }
                                }
                                label { class: "mfg-label", for: "mfg-prep-prof-overhead",
                                    "Overhead account"
                                    select {
                                        id: "mfg-prep-prof-overhead",
                                        class: "mfg-input",
                                        disabled: busy || uncertain,
                                        value: "{f_overhead.read()}",
                                        onchange: move |event| f_overhead.set(event.value()),
                                        option { value: "", "Choose an actual account" }
                                        for account in profile_options(page, &f_pchart.read(), "overheadAccountId", mapped_inventory.as_deref()) {
                                            option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name} · {account.currency}" }
                                        }
                                    }
                                }
                                label { class: "mfg-label", for: "mfg-prep-prof-scrap",
                                    "Scrap account"
                                    select {
                                        id: "mfg-prep-prof-scrap",
                                        class: "mfg-input",
                                        disabled: busy || uncertain,
                                        value: "{f_scrap.read()}",
                                        onchange: move |event| f_scrap.set(event.value()),
                                        option { value: "", "Choose an actual account" }
                                        for account in profile_options(page, &f_pchart.read(), "scrapAccountId", mapped_inventory.as_deref()) {
                                            option { key: "{account.id}", value: "{account.id}", "{account.code} · {account.name} · {account.currency}" }
                                        }
                                    }
                                }
                            }
                            p { class: "mfg-muted", "Inventory must match the saved mapping. WIP must be separate from the other profile accounts." }
                        }
                        if kind_now == "decision" {
                            if let Some(page) = &prof_now {
                                label { class: "mfg-label", for: "mfg-prep-dec-profile",
                                    "Production profile"
                                    select {
                                        id: "mfg-prep-dec-profile",
                                        class: "mfg-input",
                                        disabled: busy || uncertain,
                                        value: "{f_profile.read()}",
                                        onchange: move |event| f_profile.set(event.value()),
                                        option { value: "", "Choose a profile" }
                                        for profile in page.profiles.iter().filter(|item| !profile_decision_actions(item).is_empty()) {
                                            option { key: "{profile.id}", value: "{profile.id}", "{profile.id} · {profile.status} · v{profile.version}" }
                                        }
                                    }
                                }
                            }
                            if let Some(profile) = &review_target {
                                label { class: "mfg-label", for: "mfg-prep-dec-action",
                                    "Independent decision"
                                    select {
                                        id: "mfg-prep-dec-action",
                                        class: "mfg-input",
                                        disabled: busy || uncertain,
                                        value: "{f_action.read()}",
                                        onchange: move |event| f_action.set(event.value()),
                                        for action in profile_decision_actions(profile) {
                                            option { key: "{action}", value: "{action}", "{action}" }
                                        }
                                    }
                                }
                            }
                            label { class: "mfg-label", for: "mfg-prep-dec-reason",
                                "Review reason"
                                input { id: "mfg-prep-dec-reason", class: "mfg-input", disabled: busy || uncertain, value: "{f_reason.read()}", oninput: move |event| f_reason.set(event.value()) }
                            }
                        }
                        div { class: "mfg-actions",
                            button {
                                class: "mfg-btn",
                                type: "button",
                                disabled: busy,
                                onclick: move |_| {
                                    let missing = || "Reload the posting preparation before submitting.".to_owned();
                                    let claimed: Result<PrepIntent, String> = match kind_now.as_str() {
                                        "charts" => match prep_now.as_ref() {
                                            Some(page) => draft_prep_chart(page, &f_name.read(), &f_basis.read()).map(PrepIntent::Chart),
                                            None => Err(missing()),
                                        },
                                        "accounts" => match prep_now.as_ref() {
                                            Some(page) => draft_prep_account(page, &f_chart.read(), &f_code.read(), &f_name.read(), &f_category.read(), &f_currency.read(), &f_control.read()).map(PrepIntent::Account),
                                            None => Err(missing()),
                                        },
                                        "periods" => match prep_now.as_ref() {
                                            Some(page) => draft_prep_period(page, &f_name.read(), &f_start.read(), &f_end.read()).map(PrepIntent::Period),
                                            None => Err(missing()),
                                        },
                                        "rates" => match prep_now.as_ref() {
                                            Some(page) => draft_prep_rate(page, &f_currency.read(), &f_date.read(), &f_amount.read(), &f_note.read()).map(PrepIntent::Rate),
                                            None => Err(missing()),
                                        },
                                        "profiles" => match prof_now.as_ref() {
                                            Some(page) => {
                                                let chart = if f_pchart.read().trim().is_empty() { mapped_chart.clone().unwrap_or_default() } else { f_pchart.read().clone() };
                                                match mapped_inventory.clone() {
                                                    Some(mapped) => draft_prep_profile(page, Some(&mapped), &chart, &f_inv.read(), &f_wip.read(), &f_labor.read(), &f_overhead.read(), &f_scrap.read()).map(PrepIntent::Profile),
                                                    None => Err("Reload the posting setup. The saved Company mapping could not be verified, so a production profile cannot be prepared yet.".to_owned()),
                                                }
                                            }
                                            None => Err(missing()),
                                        },
                                        "decision" => match prof_now.as_ref() {
                                            Some(page) => draft_prep_decision(page, &f_profile.read(), &f_action.read(), &f_reason.read()).map(|(id, draft)| PrepIntent::Decision(id, draft)),
                                            None => Err(missing()),
                                        },
                                        _ => Err(missing()),
                                    };
                                    let claimed = match claimed {
                                        Ok(claimed) => claimed,
                                        Err(message) => {
                                            problem.set(Some(message));
                                            return;
                                        }
                                    };
                                    problem.set(None);
                                    let held_intent = intent.read().clone();
                                    let held_key = intent_key.read().clone();
                                    let decision =
                                        hold_decision(&held_intent, &claimed, &held_key, live_uncertain(uncertain, done_res.pending()));
                                    let reuse = decision == HoldDecision::Reuse;
                                    match decision {
                                        HoldDecision::Blocked => {
                                            problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                            return;
                                        }
                                        HoldDecision::Fresh => match mint() {
                                            Some(fresh) => intent_key.set(fresh),
                                            None => {
                                                problem.set(Some(NONCE_TEXT.to_owned()));
                                                return;
                                            }
                                        },
                                        HoldDecision::Reuse => {}
                                    }
                                    intent.set(Some(claimed));
                                    if reuse {
                                        let mut r = done_res;
                                        r.restart();
                                    }
                                },
                                if kind_now == "decision" { "Record independent decision" } else { "Save reviewed preparation" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ExistingPostingSetup(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let load = use_resource(move || {
        async move {
            loop {
                let p = live_port.read().clone();
                let out = p.existing_view().await;
                if !port_stale(&live_port, &p) {
                    break out;
                }
            }
        }
    });
    let mut f_reason = use_signal(|| String::new());
    let mut intent = use_signal(|| None::<ExistingConfirmInput>);
    let mut intent_key = use_signal(|| String::new());
    let mut problem = use_signal(|| None::<String>);
    let done_res = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let cur = intent.read().clone();
            match cur {
                Some(draft) => {
                    let key = intent_key.read().clone();
                    Some(p.confirm_existing(&draft, &key).await)
                }
                None => None,
            }
        }
    });
    let scope_pending = port_stale(&live_port, &port);
    let held_uncertain = scope_pending && {
        let now = intent.read().clone();
        held_scope_uncertain(
            now.is_some(),
            !intent_key.read().is_empty(),
            done_res.pending(),
            held_settled(&*done_res.read(), |done| {
                now.as_ref()
                    .is_some_and(|draft| existing_receipt_ok(draft, done))
            }),
        )
    };
    let scope_changed = scope_pending && !held_uncertain;
    if scope_changed {
        live_port.set(port.clone());
        clear(load);
        clear(done_res);
        f_reason.set(String::new());
        intent.set(None);
        intent_key.set(String::new());
        problem.set(None);
    }
    let got = load.read();
    let (page_now, view_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let retry_done = Callback::new(move |_: ()| {
        problem.set(None);
        let mut r = done_res;
        r.restart();
        let mut l = load;
        l.restart();
    });
    let got_done = done_res.read();
    let intent_now = intent.read().clone();
    let (receipt, done_error) = match ((*got_done).as_ref(), &intent_now) {
        (Some(Some(Ok(done))), Some(draft)) if existing_receipt_ok(draft, done) => {
            (Some(done.clone()), None)
        }
        (Some(Some(Ok(_))), Some(_)) => (
            None,
            Some(ManufacturingError::Unavailable(
                "manufacturing existing posting receipt does not match the submitted confirmation"
                    .to_owned(),
            )),
        ),
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let busy = intent_now.is_some() && (*got_done).is_none();
    let uncertain = busy || done_error.as_ref().is_some_and(ambiguous);
    let problem_now = problem.read().clone();
    let reason_now = f_reason.read().clone();
    let can_confirm = page_now.as_ref().is_some_and(|page| {
        page.available
            && page.schema_available
            && page.can_confirm
            && page.configured == Some(true)
            && page.confirmed == Some(false)
    });
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Existing manufacturing posting", &holding_slug)}
            section { class: "mfg-card", aria_label: "Existing manufacturing posting",
                h2 { class: "mfg-h2", "Review existing accounts for Manufacturing" }
                p { class: "mfg-muted", "Review the posting accounts this Company already uses, then confirm them for Manufacturing with a reason." }
                if waiting {
                    p { class: "mfg-muted", "Loading…" }
                }
                if let Some(error) = &view_error {
                    {fail_block(error, retry_load)}
                }
                if let Some(page) = &page_now {
                    if let Some(note) = existing_note(page) {
                        p { class: "mfg-muted", "{note}" }
                    }
                    if let Some(config) = &page.configuration {
                        dl { class: "mfg-fields",
                            div { class: "mfg-field",
                                dt { "Chart" }
                                dd {
                                    if let Some(chart) = &page.preview_chart {
                                        "{chart.name} · {chart.id}"
                                    } else {
                                        "{config.chart_id}"
                                    }
                                }
                            }
                            div { class: "mfg-field", dt { "Document currency" } dd { "{config.currency}" } }
                            for (field, label, _, _) in POSTING_ROLES {
                                div { class: "mfg-field",
                                    dt { "{label}" }
                                    dd { "{existing_account_name(page, posting_config_value(config, field))}" }
                                }
                            }
                        }
                    }
                    if let Some(sales) = &page.effective_sales {
                        p { class: "mfg-muted",
                            "Effective Sales accounts · receivable {sales.receivable_account_id} · revenue {sales.revenue_account_id}"
                        }
                        if let Some(tax) = &sales.output_tax_account_id {
                            p { class: "mfg-muted", "Output tax account · {tax}" }
                        } else {
                            p { class: "mfg-muted", "No output tax in the approved Sales defaults." }
                        }
                    }
                    if let Some(defaults) = &page.expected_sales_defaults {
                        p { class: "mfg-muted",
                            "Sales continues to use its approved defaults · {defaults.id} · v{defaults.version}"
                        }
                    }
                    if let Some(message) = &problem_now {
                        p { class: "mfg-error", role: "alert", "{message}" }
                    }
                    if let Some(error) = &done_error {
                        {fail_block(error, retry_done)}
                    }
                        if can_discard(done_error.as_ref(), busy) {
                            {discard_block(Callback::new(move |_: ()| {
                                clear_hold(intent, intent_key, problem);
                                let mut r = done_res;
                                r.restart();
                                let mut l = load;
                                l.restart();
                            }))}
                        }
                    if let Some(done) = &receipt {
                        div { class: "mfg-done", role: "status",
                            p { class: "mfg-empty-title", "Existing accounts confirmed" }
                            p { class: "mfg-muted",
                                "Company {done.id} is now {done.status} at version {done.version}. Reload to review the saved confirmation."
                            }
                            button {
                                class: "mfg-btn mfg-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    intent.set(None);
                                    intent_key.set(String::new());
                                    problem.set(None);
                                    let mut r = done_res;
                                    r.restart();
                                    let mut l = load;
                                    l.restart();
                                },
                                "Reload existing setup"
                            }
                        }
                    } else if can_confirm {
                        label { class: "mfg-label", for: "mfg-existing-reason",
                            "Reviewed reason"
                            input {
                                id: "mfg-existing-reason",
                                class: "mfg-input",
                                disabled: busy || uncertain,
                                value: "{reason_now}",
                                oninput: move |event| f_reason.set(event.value()),
                            }
                        }
                        div { class: "mfg-actions",
                            button {
                                class: "mfg-btn",
                                type: "button",
                                disabled: busy,
                                onclick: move |_| {
                                    let Some(current) = page_now.clone() else {
                                        return;
                                    };
                                    let draft = match draft_existing_confirm(&current, &f_reason.read()) {
                                        Ok(draft) => draft,
                                        Err(message) => {
                                            problem.set(Some(message));
                                            return;
                                        }
                                    };
                                    problem.set(None);
                                    let held_intent = intent.read().clone();
                                    let held_key = intent_key.read().clone();
                                    let decision =
                                        hold_decision(&held_intent, &draft, &held_key, live_uncertain(uncertain, done_res.pending()));
                                    let reuse = decision == HoldDecision::Reuse;
                                    match decision {
                                        HoldDecision::Blocked => {
                                            problem.set(Some(HOLD_BLOCKED_TEXT.to_owned()));
                                            return;
                                        }
                                        HoldDecision::Fresh => match mint() {
                                            Some(fresh) => intent_key.set(fresh),
                                            None => {
                                                problem.set(Some(NONCE_TEXT.to_owned()));
                                                return;
                                            }
                                        },
                                        HoldDecision::Reuse => {}
                                    }
                                    intent.set(Some(draft));
                                    if reuse {
                                        let mut r = done_res;
                                        r.restart();
                                    }
                                },
                                "Confirm existing accounts"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_draft(extra_lines: &str, extra_ops: &str) -> Result<CreateSpec, String> {
        draft_spec_full(
            "Widget A",
            "bom",
            "prod-out",
            "10",
            "9500",
            "mat-1",
            "2",
            "",
            extra_lines,
            "",
            "",
            "",
            "",
            extra_ops,
        )
    }

    #[test]
    fn draft_spec_full_appends_extra_lines_and_operations() {
        let draft = full_draft(
            "mat-2, 3.5, grp-a\nmat-3,1",
            "res-1, 10, 30, Mix well\nres-2,0,5,Bake",
        )
        .expect("draft");
        assert_eq!(draft.lines.len(), 3);
        assert_eq!(draft.lines[1].product_id, "mat-2");
        assert_eq!(draft.lines[1].quantity, "3.5");
        assert_eq!(draft.lines[1].substitution_group.as_deref(), Some("grp-a"));
        assert_eq!(draft.lines[2].product_id, "mat-3");
        assert_eq!(draft.lines[2].substitution_group, None);
        assert_eq!(draft.operations.len(), 2);
        assert_eq!(draft.operations[0].resource_id, "res-1");
        assert_eq!(draft.operations[0].name, "Mix well");
        assert_eq!(draft.operations[1].setup_minutes, 0);
    }

    #[test]
    fn draft_spec_full_rejects_duplicates_output_and_bad_rows() {
        assert!(full_draft("mat-1, 1", "").is_err());
        assert!(full_draft("prod-out, 1", "").is_err());
        assert!(full_draft("mat-2", "").is_err());
        assert!(full_draft("mat-2, nope", "").is_err());
        assert!(full_draft("", "res-1, 10, 30").is_err());
        assert!(full_draft("", "res-1, -1, 30, Mix").is_err());
        assert!(full_draft("", "res-1, 10, 0, Mix").is_err());
        assert!(full_draft("", "res-1, 10, 30, X").is_err());
    }

    #[test]
    fn draft_spec_full_bounds_line_and_operation_counts() {
        let mut many_lines = String::new();
        for index in 0..100 {
            many_lines.push_str(&format!("mat-x{index}, 1\n"));
        }
        assert!(full_draft(&many_lines, "").is_err());
        let mut many_ops = String::new();
        for index in 0..51 {
            many_ops.push_str(&format!("res-{index}, 1, 1, Step {index}\n"));
        }
        assert!(full_draft("", &many_ops).is_err());
        let plain = full_draft("", "").expect("plain");
        assert_eq!(plain.lines.len(), 1);
        assert!(plain.operations.is_empty());
    }

    #[test]
    fn tracked_guards_require_allocations_and_identity() {
        assert!(require_material_allocations(&[], true).is_err());
        assert!(require_material_allocations(&[], false).is_ok());
        let plain = OutputAllocation {
            quantity: "1".to_owned(),
            lot_code: None,
            serial_number: None,
            expiry_date: None,
        };
        assert!(require_output_allocations(&[], "lot").is_err());
        assert!(require_output_allocations(&[], "").is_err());
        assert!(require_output_allocations(&[], "none").is_ok());
        assert!(require_output_allocations(&[plain.clone()], "lot").is_err());
        assert!(require_output_allocations(&[plain.clone()], "serial").is_err());
        assert!(require_output_allocations(&[plain], "none").is_ok());
        let lot = OutputAllocation {
            quantity: "1".to_owned(),
            lot_code: Some("FG-1".to_owned()),
            serial_number: None,
            expiry_date: None,
        };
        assert!(require_output_allocations(&[lot], "lot").is_ok());
        let serial = OutputAllocation {
            quantity: "1".to_owned(),
            lot_code: None,
            serial_number: Some("SN-1".to_owned()),
            expiry_date: None,
        };
        assert!(require_output_allocations(&[serial], "serial").is_ok());
        let serial_two = OutputAllocation {
            quantity: "2".to_owned(),
            lot_code: None,
            serial_number: Some("SN-2".to_owned()),
            expiry_date: None,
        };
        assert!(require_output_allocations(&[serial_two], "serial").is_err());
        let serial_half = OutputAllocation {
            quantity: "0.5".to_owned(),
            lot_code: None,
            serial_number: Some("SN-3".to_owned()),
            expiry_date: None,
        };
        assert!(require_output_allocations(&[serial_half], "serial").is_err());
        let serial_whole = OutputAllocation {
            quantity: "1.000".to_owned(),
            lot_code: None,
            serial_number: Some("SN-4".to_owned()),
            expiry_date: None,
        };
        assert!(require_output_allocations(&[serial_whole], "serial").is_ok());
        let lot_bulk = OutputAllocation {
            quantity: "12.5".to_owned(),
            lot_code: Some("FG-2".to_owned()),
            serial_number: None,
            expiry_date: None,
        };
        assert!(require_output_allocations(&[lot_bulk], "lot").is_ok());
    }

    #[test]
    fn allocation_drafts_reject_duplicates() {
        assert!(draft_material_allocations("prod1,lot1,1,1\nprod1,lot1,2,1").is_err());
        assert!(draft_material_allocations("prod1,lot1,1,1\nprod1,lot2,2,1").is_ok());
        assert!(draft_output_allocations("1,FG-1,,\n2,FG-1,,").is_err());
        assert!(draft_output_allocations("1,,SN-1,\n2,,SN-1,").is_err());
        assert!(draft_output_allocations("1,,,\n2,,,").is_err());
        assert!(draft_output_allocations("1,FG-1,,\n2,,SN-1,").is_ok());
    }

    #[test]
    fn order_quantities_bound_whole_digits() {
        assert!(!qty_text_ok("1234567890123"));
        assert!(qty_text_ok("123456789012.5"));
        assert!(draft_report("1234567890123", "0", "0", "0").is_err());
        assert!(draft_report("1", "1234567890123", "0", "0").is_err());
        assert!(draft_report("1", "0", "1234567890123", "0").is_err());
        assert!(draft_material_allocations("prod1,lot1,1234567890123,1").is_err());
        assert!(draft_output_allocations("1234567890123,FG-1,,").is_err());
    }

    #[test]
    fn complete_operation_minutes_are_bounded() {
        assert!(draft_complete("op1", "1000000", "0").is_ok());
        assert!(draft_complete("op1", "1000001", "0").is_err());
        assert!(draft_complete("op1", "0", "1000001").is_err());
        assert!(draft_complete("", "0", "0").is_err());
    }

    #[test]
    fn operation_choices_follow_routing_order_once_each() {
        let op = |id: &str, ordinal: i64, name: &str| SpecDetailOperation {
            id: id.to_owned(),
            resource_id: "res1".to_owned(),
            resource_name: "Mixer line".to_owned(),
            name: name.to_owned(),
            setup_minutes: 15,
            run_minutes_per_batch: 40,
            ordinal,
        };
        let choices = operation_choices(&[op("op2", 1, "Bake"), op("op1", 0, "Mix"), op("op1", 0, "Mix")]);
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].0, "op1");
        assert!(choices[0].1.contains("Mix"));
        assert!(choices[0].1.contains("Mixer line"));
        assert_eq!(choices[1].0, "op2");
        assert!(operation_choices(&[]).is_empty());
    }

    #[test]
    fn scenario_totals_overflow_is_none() {
        let scenario = |demand: i64, shortages: usize| Scenario {
            id: "s1".to_owned(),
            specification_id: "spec1".to_owned(),
            specification_version: 1,
            demand_quantity_milli: demand,
            due_date: "2026-09-01".to_owned(),
            capacity_minutes: 60,
            state: "calculated".to_owned(),
            version: 1,
            shortage_count: shortages,
        };
        let page = ScenarioPage {
            items: vec![scenario(1000, 1), scenario(2000, 2)],
            access: Access::none(),
        };
        assert_eq!(scenario_totals(&page), Some((3000, 3)));
        let page = ScenarioPage {
            items: vec![scenario(i64::MAX, 1), scenario(1, 1)],
            access: Access::none(),
        };
        assert_eq!(scenario_totals(&page), None);
        let page = ScenarioPage {
            items: vec![scenario(1, usize::MAX), scenario(1, 1)],
            access: Access::none(),
        };
        assert_eq!(scenario_totals(&page), None);
    }

    #[test]
    fn receipt_checks_use_checked_version() {
        let input = PrepDecisionInput {
            company_id: "co1".to_owned(),
            context_key: "k".repeat(64),
            expected_version: i64::MAX,
            action: "approve".to_owned(),
            reason: "approved after checks".to_owned(),
        };
        let done = PrepCommand {
            id: "prof1".to_owned(),
            status: "approved".to_owned(),
            version: i64::MIN,
        };
        assert!(!prep_receipt_ok(
            &PrepIntent::Decision("prof1".to_owned(), input),
            "key-1",
            &PrepDone::Decision(done),
        ));
        let decide = DecideDraft {
            action: "approve".to_owned(),
            expected_version: i64::MAX,
            reason: Some("approved after checks".to_owned()),
            attachments: Vec::new(),
        };
        let receipt = InitialReceipt {
            id: "cnt1".to_owned(),
            status: Some("approved".to_owned()),
            version: i64::MIN,
            journal_id: None,
        };
        assert!(!initial_decide_receipt_ok(&decide, "cnt1", &receipt));
        assert!(!initial_flow_receipt_ok(i64::MAX, "cnt1", &receipt));
        let first = InitialReceipt {
            id: "cnt1".to_owned(),
            status: None,
            version: 2,
            journal_id: None,
        };
        assert!(initial_flow_receipt_ok(0, "cnt1", &first));
        assert!(initial_flow_receipt_ok(1, "cnt1", &first));
        assert!(!initial_flow_receipt_ok(0, "cnt2", &first));
        assert!(!initial_flow_receipt_ok(-1, "cnt1", &first));
        let stale = InitialReceipt {
            version: 1,
            ..first.clone()
        };
        assert!(!initial_flow_receipt_ok(0, "cnt1", &stale));
        assert!(!initial_flow_receipt_ok(2, "cnt1", &first));
    }

    fn initial_view_sample(available: bool, reason: Option<&str>) -> InitialView {
        InitialView {
            company_id: "co1".to_owned(),
            available,
            currency: None,
            document_currency: None,
            context_key: None,
            unavailable_reason: reason.map(str::to_owned),
            can_prepare: false,
            can_create_warehouse: false,
            can_create_product: false,
            selection: InitialSelection::default(),
            readiness: InitialReadiness {
                schema_available: false,
                posting_configured: false,
                variance_account_available: false,
                posting_period_available: false,
            },
            warehouses: Vec::new(),
            branches: Vec::new(),
            products: Vec::new(),
            record: None,
            access: Access::none(),
        }
    }

    #[test]
    fn initial_denied_state_hides_prepare_section() {
        let denied = initial_view_sample(false, Some("stock-authority-required"));
        assert!(!initial_can_prepare_section(&denied));
        assert_eq!(
            initial_note(&denied).as_deref(),
            Some(
                "Use a current Stock assignment for the actual Company and branch scope without a department."
            )
        );
        assert!(draft_prepare(
            &denied,
            "wh1",
            "prod1",
            "2026-09-01",
            "opening physical count",
            "25",
            "10.00",
            ""
        )
        .is_err());
        let mut schema = initial_view_sample(true, Some("schema-required"));
        assert!(initial_can_prepare_section(&schema));
        assert!(initial_note(&schema)
            .expect("schema note")
            .contains("not ready"));
        schema.unavailable_reason = Some("manufacturing-posting-required".to_owned());
        assert_eq!(
            initial_note(&schema).as_deref(),
            Some("Configure the real Manufacturing posting mapping first.")
        );
        schema.selection = InitialSelection {
            warehouse_id: Some("wh1".to_owned()),
            product_id: Some("prod1".to_owned()),
            count_date: Some("2026-09-01".to_owned()),
        };
        assert!(initial_selection_reviewed(&schema, "wh1", "prod1", "2026-09-01"));
        assert!(!initial_selection_reviewed(
            &schema,
            "wh1",
            "prod1",
            "2026-09-02"
        ));
        assert_eq!(
            initial_readiness_word(true, false),
            "Review selected sources first"
        );
        assert_eq!(initial_readiness_word(true, true), "Ready");
        assert_eq!(initial_readiness_word(false, true), "Not ready");
    }

    #[test]
    fn tracking_helpers_read_existing_product_fields() {
        let products = vec![
            InitialProduct {
                id: "prod-out".to_owned(),
                sku: "OUT".to_owned(),
                name: "Output".to_owned(),
                unit: "ea".to_owned(),
                tracking_mode: "lot".to_owned(),
            },
            InitialProduct {
                id: "mat-plain".to_owned(),
                sku: "MAT".to_owned(),
                name: "Material".to_owned(),
                unit: "kg".to_owned(),
                tracking_mode: "none".to_owned(),
            },
        ];
        assert_eq!(
            output_tracking_mode(Some(&products), Some("prod-out")),
            "lot"
        );
        assert_eq!(output_tracking_mode(Some(&products), Some("missing")), "");
        assert_eq!(output_tracking_mode(None, Some("prod-out")), "");
        let plain = vec!["mat-plain".to_owned()];
        assert!(!materials_tracked(Some(&products), Some(&plain)));
        let mixed = vec!["mat-plain".to_owned(), "prod-out".to_owned()];
        assert!(materials_tracked(Some(&products), Some(&mixed)));
        assert!(materials_tracked(None, Some(&plain)));
        assert!(materials_tracked(Some(&products), None));
    }

    #[test]
    fn evidence_set_draft_trims_dedupes_and_bounds() {
        assert_eq!(draft_evidence_set("").expect("empty"), Vec::<String>::new());
        assert_eq!(
            draft_evidence_set(" set-1 , set-2,,set-1 ").expect("two sets"),
            vec!["set-1".to_owned(), "set-2".to_owned()]
        );
        assert!(draft_evidence_set("set 1").is_err());
        let eleven = (1..=11)
            .map(|index| format!("set-{index}"))
            .collect::<Vec<String>>()
            .join(",");
        assert!(draft_evidence_set(&eleven).is_err());
        let ten = (1..=10)
            .map(|index| format!("set-{index}"))
            .collect::<Vec<String>>()
            .join(",");
        assert_eq!(draft_evidence_set(&ten).expect("ten sets").len(), 10);
    }

    #[test]
    fn scenario_shortage_rows_and_total_use_loaded_lines() {
        let detail = ScenarioDetail {
            scenario_id: "scn1".to_owned(),
            shortages: vec![
                ScenarioShortage {
                    product_id: "mat1".to_owned(),
                    required_milli: 5000,
                    available_milli: 2000,
                    incoming_milli: 1000,
                    shortage_milli: 2000,
                },
                ScenarioShortage {
                    product_id: "mat2".to_owned(),
                    required_milli: 1500,
                    available_milli: 1500,
                    incoming_milli: 0,
                    shortage_milli: 0,
                },
            ],
            comparison: None,
        };
        let rows = scenario_shortage_rows(&detail);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "mat1");
        assert_eq!(
            rows[0].sub,
            "required 5.000 · available 2.000 · incoming 1.000"
        );
        assert_eq!(rows[0].amount, "2.000");
        assert_eq!(shortage_total_milli(&detail), Some(2000));
        let empty = ScenarioDetail {
            scenario_id: "scn2".to_owned(),
            shortages: Vec::new(),
            comparison: None,
        };
        assert!(scenario_shortage_rows(&empty).is_empty());
        assert_eq!(shortage_total_milli(&empty), Some(0));
        let huge = ScenarioDetail {
            scenario_id: "scn3".to_owned(),
            shortages: vec![
                ScenarioShortage {
                    product_id: "mat1".to_owned(),
                    required_milli: i64::MAX,
                    available_milli: 0,
                    incoming_milli: 0,
                    shortage_milli: i64::MAX,
                },
                ScenarioShortage {
                    product_id: "mat2".to_owned(),
                    required_milli: 1,
                    available_milli: 0,
                    incoming_milli: 0,
                    shortage_milli: 1,
                },
            ],
            comparison: None,
        };
        assert_eq!(shortage_total_milli(&huge), None);
    }

    #[test]
    fn hold_decision_reuses_same_intent_with_key() {
        let prior = Some("draft-a".to_owned());
        assert_eq!(
            hold_decision(&prior, &"draft-a".to_owned(), "key-1", true),
            HoldDecision::Reuse
        );
        assert_eq!(
            hold_decision(&prior, &"draft-a".to_owned(), "key-1", false),
            HoldDecision::Fresh
        );
    }

    #[test]
    fn hold_decision_blocks_changed_intent_when_uncertain() {
        let prior = Some("draft-a".to_owned());
        assert_eq!(
            hold_decision(&prior, &"draft-b".to_owned(), "key-1", true),
            HoldDecision::Blocked
        );
        assert_eq!(
            hold_decision(&prior, &"draft-a".to_owned(), "", true),
            HoldDecision::Blocked
        );
    }

    #[test]
    fn hold_decision_fresh_when_outcome_is_deterministic() {
        let prior = Some("draft-a".to_owned());
        assert_eq!(
            hold_decision(&prior, &"draft-b".to_owned(), "key-1", false),
            HoldDecision::Fresh
        );
        assert_eq!(
            hold_decision(&None::<String>, &"draft-a".to_owned(), "", false),
            HoldDecision::Fresh
        );
        assert!(!retryable(&ManufacturingError::Conflict("version".to_owned())));
        assert!(!retryable(&ManufacturingError::Invalid("bad".to_owned())));
        assert!(retryable(&ManufacturingError::Unavailable("lost".to_owned())));
        assert!(retryable(&ManufacturingError::Unauthorized));
        assert!(retryable(&ManufacturingError::Forbidden));
    }

    #[test]
    fn hold_decision_blocks_edited_prep_profile_after_ambiguous_failure() {
        let profile = |scrap: &str| PrepIntent::Profile(PrepProfileInput {
            company_id: "company-1".to_owned(),
            context_key: "a".repeat(64),
            chart_id: "chart-1".to_owned(),
            inventory_account_id: "inv-1".to_owned(),
            wip_account_id: "wip-1".to_owned(),
            labor_account_id: "labor-1".to_owned(),
            overhead_account_id: "overhead-1".to_owned(),
            scrap_account_id: scrap.to_owned(),
        });
        let prior = Some(profile("scrap-1"));
        assert_eq!(
            hold_decision(&prior, &profile("scrap-1"), "key-1", true),
            HoldDecision::Reuse
        );
        assert_eq!(
            hold_decision(&prior, &profile("scrap-2"), "key-1", true),
            HoldDecision::Blocked
        );
        assert_eq!(
            hold_decision(&prior, &profile("scrap-2"), "key-1", false),
            HoldDecision::Fresh
        );
    }

    #[test]
    fn ambiguous_failure_holds_payload_until_deterministic_release() {
        let prior = Some("draft-a".to_owned());
        let lost = ManufacturingError::Unavailable("lost".to_owned());
        assert!(ambiguous(&lost));
        assert_eq!(
            hold_decision(&prior, &"draft-a".to_owned(), "key-1", ambiguous(&lost)),
            HoldDecision::Reuse
        );
        assert_eq!(
            hold_decision(&prior, &"draft-b".to_owned(), "key-1", ambiguous(&lost)),
            HoldDecision::Blocked
        );
        assert_eq!(
            hold_decision(&None::<String>, &"draft-a".to_owned(), "key-1", ambiguous(&lost)),
            HoldDecision::Fresh
        );
        for refused in [
            ManufacturingError::Unauthorized,
            ManufacturingError::Forbidden,
            ManufacturingError::NotFound,
            ManufacturingError::Invalid("bad".to_owned()),
            ManufacturingError::Conflict("version".to_owned()),
        ] {
            assert!(!ambiguous(&refused));
            assert_eq!(
                hold_decision(&prior, &"draft-a".to_owned(), "key-1", ambiguous(&refused)),
                HoldDecision::Fresh
            );
            assert_eq!(
                hold_decision(&prior, &"draft-b".to_owned(), "key-1", ambiguous(&refused)),
                HoldDecision::Fresh
            );
        }
    }

    #[test]
    fn panel_uncertain_holds_sibling_panels_during_pending_or_ambiguous() {
        let lost = ManufacturingError::Unavailable("lost".to_owned());
        let refused = ManufacturingError::Conflict("version".to_owned());
        assert!(panel_uncertain(true, false, None));
        assert!(panel_uncertain(false, true, None));
        assert!(panel_uncertain(false, false, Some(&lost)));
        assert!(!panel_uncertain(false, false, Some(&refused)));
        assert!(!panel_uncertain(false, false, None));
        let held = Some("draft-a".to_owned());
        assert_eq!(
            hold_decision(&held, &"draft-b".to_owned(), "key-1", panel_uncertain(true, false, None)),
            HoldDecision::Blocked
        );
        assert_eq!(
            hold_decision(&held, &"draft-b".to_owned(), "key-1", panel_uncertain(false, true, None)),
            HoldDecision::Blocked
        );
        assert_eq!(
            hold_decision(&held, &"draft-a".to_owned(), "key-1", panel_uncertain(false, true, None)),
            HoldDecision::Reuse
        );
        assert_eq!(
            hold_decision(&held, &"draft-b".to_owned(), "key-1", panel_uncertain(false, false, Some(&refused))),
            HoldDecision::Fresh
        );
    }

    #[test]
    fn live_uncertain_reuses_held_intent_for_fast_second_submit() {
        let held = Some("draft-a".to_owned());
        assert!(live_uncertain(false, true));
        assert!(!live_uncertain(false, false));
        assert!(live_uncertain(true, false));
        assert_eq!(
            hold_decision(&held, &"draft-a".to_owned(), "key-1", live_uncertain(false, true)),
            HoldDecision::Reuse
        );
        assert_eq!(
            hold_decision(&held, &"draft-b".to_owned(), "key-1", live_uncertain(false, true)),
            HoldDecision::Blocked
        );
        assert_eq!(
            hold_decision(&held, &"draft-b".to_owned(), "key-1", live_uncertain(false, false)),
            HoldDecision::Fresh
        );
        assert_eq!(
            hold_decision(&held, &"draft-a".to_owned(), "key-1", live_uncertain(true, false)),
            HoldDecision::Reuse
        );
    }

    #[test]
    fn discard_releases_only_after_definite_answer() {
        let lost = ManufacturingError::Unavailable("lost".to_owned());
        assert!(!can_discard(Some(&lost), false));
        assert!(!can_discard(Some(&lost), true));
        assert!(!can_discard(None, false));
        for refused in [
            ManufacturingError::Unauthorized,
            ManufacturingError::Forbidden,
            ManufacturingError::NotFound,
            ManufacturingError::Invalid("bad".to_owned()),
            ManufacturingError::Conflict("version".to_owned()),
        ] {
            assert!(can_discard(Some(&refused), false));
            assert!(!can_discard(Some(&refused), true));
        }
        assert!(!HOLD_BLOCKED_TEXT.contains("discard"));
        assert!(HOLD_BLOCKED_TEXT.contains("definite"));
    }

    #[test]
    fn scope_switch_waits_for_uncertain_held_write() {
        assert!(held_scope_uncertain(true, true, true, false));
        assert!(held_scope_uncertain(true, true, false, false));
        assert!(held_scope_uncertain(true, true, true, true));
        assert!(!held_scope_uncertain(true, true, false, true));
        assert!(!held_scope_uncertain(true, false, true, false));
        assert!(!held_scope_uncertain(false, true, true, false));
        assert!(!held_scope_uncertain(false, false, false, false));
        assert!(held_settled(
            &Some(Some(Ok("done".to_owned()))),
            |done| done == "done"
        ));
        assert!(!held_settled(
            &Some(Some(Ok("done".to_owned()))),
            |_| false
        ));
        assert!(!held_settled(
            &Some(Some(Err(ManufacturingError::Unavailable(
                "lost".to_owned()
            )))),
            |_: &String| true
        ));
        assert!(held_settled(
            &Some(Some(Err(ManufacturingError::Conflict(
                "version".to_owned()
            )))),
            |_: &String| true
        ));
        let unsettled: Option<Option<Result<String, ManufacturingError>>> = None;
        assert!(!held_settled(&unsettled, |_| true));
        let src_all = include_str!("screens.rs")
            .split("#[cfg(test)]")
            .next()
            .expect("production source");
        assert_eq!(
            src_all
                .matches("let scope_changed = scope_pending && !held_uncertain;")
                .count(),
            12
        );
        assert_eq!(
            src_all
                .matches("let held_uncertain = scope_pending &&")
                .count(),
            12
        );
        let src = include_str!("screens.rs");
        let body = src.split("pub fn SpecList").nth(1).expect("SpecList");
        let body = body.split("pub fn SpecRecord(").next().expect("SpecRecord");
        let pending = body.find("let scope_pending =").expect("scope pending");
        let held = body.find("held_scope_uncertain(").expect("held review gate");
        assert!(body[held..held + 80].contains("review_now.is_some(),"));
        let changed = body
            .find("let scope_changed = scope_pending && !held_uncertain;")
            .expect("deferred scope switch");
        let clear = body.find("review_intent.set(None)").expect("intent clear");
        assert!(pending < held);
        assert!(held < changed);
        assert!(changed < clear);
        assert!(body.contains("live_port.set(port.clone())"));
    }

    #[test]
    fn reserve_wanted_retains_held_expiry_for_same_payload() {
        let first = reserve_wanted(
            &None,
            "order-1",
            3,
            "hold stock",
            reserve_expiry(1_000_000, 60).unwrap(),
        );
        assert_eq!(first.kind, ExecKind::Reserve { expires_at: 4_600_000 });
        let retry = reserve_wanted(
            &Some(first.clone()),
            "order-1",
            3,
            "hold stock",
            reserve_expiry(9_999_999, 60).unwrap(),
        );
        assert_eq!(retry, first);
    }

    #[test]
    fn reserve_wanted_uses_fresh_expiry_for_changed_payload() {
        let first = reserve_wanted(&None, "order-1", 3, "hold stock", 4_600_000);
        let changed_reason = reserve_wanted(
            &Some(first.clone()),
            "order-1",
            3,
            "hold other stock",
            9_999_999,
        );
        assert_eq!(
            changed_reason.kind,
            ExecKind::Reserve { expires_at: 9_999_999 }
        );
        let changed_version = reserve_wanted(&Some(first), "order-1", 4, "hold stock", 9_999_999);
        assert_eq!(
            changed_version.kind,
            ExecKind::Reserve { expires_at: 9_999_999 }
        );
    }

    fn unavailable_sample(reason: Option<&str>) -> PostingView {
        PostingView {
            company_id: "co1".to_owned(),
            available: false,
            configured: None,
            version: None,
            can_configure: false,
            context_key: None,
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: None,
            requires_approved_defaults: false,
            unsupported_existing_mapping: false,
            unavailable_reason: reason.map(str::to_owned),
            access: Access::none(),
        }
    }

    #[test]
    fn posting_note_covers_unavailable_reasons() {
        let mut history = unavailable_sample(Some("history-requires-review"));
        history.available = true;
        history.configured = Some(false);
        assert!(
            posting_note(&history)
                .expect("history note")
                .contains("history requires owner review")
        );
        let ready = unavailable_sample(None);
        let ready_note = posting_note(&ready).expect("unavailable note");
        assert_eq!(ready_note, "Manufacturing posting setup is unavailable.");
        assert!(!ready_note.contains("prerequisites"));
        assert!(!ready_note.contains("reload"));
        let unknown = unavailable_sample(Some("sales-defaults-required"));
        assert_eq!(
            posting_note(&unknown).expect("unknown reason note"),
            "Manufacturing posting setup is unavailable."
        );
        let authority = unavailable_sample(Some("authority-required"));
        assert!(
            posting_note(&authority)
                .expect("authority note")
                .contains("finance.read")
        );
        let purchase = unavailable_sample(Some("purchase-required"));
        assert!(
            posting_note(&purchase)
                .expect("purchase note")
                .contains("purchase is required")
        );
        assert_eq!(
            error_line(&ManufacturingError::NotFound),
            "That record was not found."
        );
    }

    #[test]
    fn posting_values_require_available_configured_view() {
        let mut view = unavailable_sample(Some("authority-required"));
        view.configured = Some(true);
        assert!(!posting_values_visible(&view));
        view.available = true;
        view.unavailable_reason = None;
        assert!(posting_values_visible(&view));
        view.configured = Some(false);
        assert!(!posting_values_visible(&view));
        view.configured = None;
        assert!(!posting_values_visible(&view));
        let src = include_str!("screens.rs");
        let body = src.split("pub fn PostingSettings").nth(1).expect("PostingSettings");
        let body = body.split("pub fn InitialStockSettings").next().expect("InitialStockSettings");
        let gate = body.find("if posting_values_visible(page)").expect("values gate");
        let saved = body.find("Saved Manufacturing mapping").expect("saved mapping");
        assert!(gate < saved);
    }

    #[test]
    fn mapped_inventory_requires_verified_posting_read() {
        let config = PostingConfig {
            chart_id: "chart1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "acct-rec".to_owned(),
            payable_account_id: "acct-pay".to_owned(),
            revenue_account_id: "acct-rev".to_owned(),
            inventory_account_id: "acct-inv".to_owned(),
            clearing_account_id: "acct-clr".to_owned(),
            cogs_account_id: "acct-cogs".to_owned(),
            input_tax_account_id: "acct-in-tax".to_owned(),
            output_tax_account_id: "acct-out-tax".to_owned(),
            cash_account_id: "acct-cash".to_owned(),
        };
        let mut denied = unavailable_sample(Some("authority-required"));
        denied.configuration = Some(config.clone());
        assert_eq!(posting_mapped_inventory(&denied), None);
        let mut uncertain = unavailable_sample(None);
        uncertain.available = true;
        uncertain.configuration = Some(config.clone());
        assert_eq!(posting_mapped_inventory(&uncertain), None);
        uncertain.configured = Some(false);
        assert_eq!(posting_mapped_inventory(&uncertain), None);
        uncertain.configured = Some(true);
        assert_eq!(
            posting_mapped_inventory(&uncertain).as_deref(),
            Some("acct-inv")
        );
        uncertain
            .configuration
            .as_mut()
            .expect("config")
            .inventory_account_id = "  ".to_owned();
        assert_eq!(posting_mapped_inventory(&uncertain), None);
    }

    #[test]
    fn posting_seed_stale_after_reload_blocks_until_reviewed() {
        let mut view = unavailable_sample(None);
        view.available = true;
        view.configured = Some(false);
        view.can_configure = true;
        view.context_key = Some("a".repeat(64));
        view.expected_sales_defaults = Some(PostingDefaults {
            id: "defaults1".to_owned(),
            version: 2,
        });
        let seed = posting_seed(&view);
        assert!(!posting_seed_stale(&seed, &view));
        assert!(posting_seed_same_company(&seed, &view));
        assert!(!posting_dirty("", "", "", &[]));
        assert!(posting_dirty("chart1", "", "", &[]));
        assert!(posting_dirty("", "", "", &["acct1".to_owned()]));
        assert!(
            posting_refs_note(&view)
                .expect("refs note")
                .contains("nine roles")
        );
        view.context_key = Some("b".repeat(64));
        assert!(posting_seed_stale(&seed, &view));
        assert!(posting_seed_same_company(&seed, &view));
        let reviewed = posting_seed(&view);
        assert!(!posting_seed_stale(&reviewed, &view));
        view.company_id = "co2".to_owned();
        assert!(posting_seed_stale(&reviewed, &view));
        assert!(!posting_seed_same_company(&reviewed, &view));
        view.company_id = "co1".to_owned();
        view.expected_sales_defaults = Some(PostingDefaults {
            id: "defaults1".to_owned(),
            version: 3,
        });
        assert!(posting_seed_stale(&reviewed, &view));
        view.charts = vec![PostingChart {
            id: "chart1".to_owned(),
            name: "Main THB chart".to_owned(),
            base_currency: "THB".to_owned(),
        }];
        view.accounts = (0..9)
            .map(|index| PostingAccount {
                id: format!("acct{index}"),
                chart_id: "chart1".to_owned(),
                code: format!("{index}"),
                name: format!("Account {index}"),
                category: "asset".to_owned(),
                currency: "THB".to_owned(),
                control_kind: "none".to_owned(),
            })
            .collect();
        assert_eq!(posting_refs_note(&view), None);
        view.configured = Some(true);
        view.accounts.clear();
        assert_eq!(posting_refs_note(&view), None);
    }

    #[test]
    fn order_page_identity_denies_previously_loaded_order() {
        let event = |order_id: &str, version: i64| OrderEvent {
            id: format!("evt-{order_id}-{version}"),
            order_id: order_id.to_owned(),
            version,
            action: "created".to_owned(),
            actor_id: "usr1".to_owned(),
            reason: "started".to_owned(),
            status: "planned".to_owned(),
            created_at: 10,
            detail: Default::default(),
        };
        let loaded = OrderEventPage {
            items: vec![event("ord-old", 1), event("ord-old", 2)],
            access: Access::none(),
        };
        assert!(order_page_matches(Some("ord-old"), &loaded));
        assert!(!order_page_matches(Some("ord-new"), &loaded));
        assert!(!order_page_matches(None, &loaded));
        let mixed = OrderEventPage {
            items: vec![event("ord-new", 1), event("ord-old", 2)],
            access: Access::none(),
        };
        assert!(!order_page_matches(Some("ord-new"), &mixed));
        let empty = OrderEventPage {
            items: Vec::new(),
            access: Access::none(),
        };
        assert!(order_page_matches(Some("ord-new"), &empty));
        assert!(order_page_matches(None, &empty));
    }

    #[test]
    fn labor_totals_sum_persisted_event_detail() {
        let mut page = order_page_for_totals();
        let (labor_min, machine_min, labor_cost, overhead, output, scrap) =
            labor_totals(&page).expect("totals");
        assert_eq!((labor_min, machine_min), (75, 30));
        assert_eq!(labor_cost, "35.25");
        assert_eq!(overhead, "5.25");
        assert_eq!(output, "12.500");
        assert_eq!(scrap, "0.500");
        let row = order_event_rows(&page)[1].clone();
        assert!(row.sub.contains("output 12.5"), "{}", row.sub);
        assert!(row.sub.contains("labor cost 30.00"), "{}", row.sub);
        for item in &mut page.items {
            item.detail = Default::default();
        }
        assert_eq!(labor_totals(&page), None);
    }

    fn order_page_for_totals() -> OrderEventPage {
        OrderEventPage {
            items: vec![
                OrderEvent {
                    id: "e1".to_owned(),
                    order_id: "o1".to_owned(),
                    version: 1,
                    action: "complete-operation".to_owned(),
                    actor_id: "u1".to_owned(),
                    reason: "operation done".to_owned(),
                    status: "in_progress".to_owned(),
                    created_at: 10,
                    detail: crate::port::EventDetail {
                        labor_minutes: Some(45),
                        machine_minutes: Some(30),
                        ..Default::default()
                    },
                },
                OrderEvent {
                    id: "e2".to_owned(),
                    order_id: "o1".to_owned(),
                    version: 2,
                    action: "report".to_owned(),
                    actor_id: "u1".to_owned(),
                    reason: "output done".to_owned(),
                    status: "awaiting_qc".to_owned(),
                    created_at: 20,
                    detail: crate::port::EventDetail {
                        labor_minutes: Some(30),
                        output_quantity: Some("12.5".to_owned()),
                        scrap_quantity: Some("0.5".to_owned()),
                        labor_cost: Some("30.00".to_owned()),
                        overhead_cost: Some("5.25".to_owned()),
                        ..Default::default()
                    },
                },
                OrderEvent {
                    id: "e3".to_owned(),
                    order_id: "o1".to_owned(),
                    version: 3,
                    action: "report".to_owned(),
                    actor_id: "u1".to_owned(),
                    reason: "more output".to_owned(),
                    status: "awaiting_qc".to_owned(),
                    created_at: 30,
                    detail: crate::port::EventDetail {
                        labor_cost: Some("5.25".to_owned()),
                        ..Default::default()
                    },
                },
            ],
            access: Access::none(),
        }
    }

    #[test]
    fn order_submit_denies_stale_selection_after_route_change() {
        let event = |order_id: &str, version: i64| OrderEvent {
            id: format!("evt-{order_id}-{version}"),
            order_id: order_id.to_owned(),
            version,
            action: "created".to_owned(),
            actor_id: "usr1".to_owned(),
            reason: "started".to_owned(),
            status: "planned".to_owned(),
            created_at: 10,
            detail: Default::default(),
        };
        let loaded = OrderEventPage {
            items: vec![event("ord-old", 1), event("ord-old", 2)],
            access: Access::none(),
        };
        assert!(order_submit_ok(Some("ord-old"), Some(&loaded), "ord-old", 2));
        assert!(!order_submit_ok(Some("ord-new"), Some(&loaded), "ord-old", 2));
        assert!(!order_submit_ok(Some("ord-old"), Some(&loaded), "ord-old", 1));
        assert!(!order_submit_ok(Some("ord-old"), Some(&loaded), "ord-old", 3));
        assert!(!order_submit_ok(Some("ord-old"), None, "ord-old", 2));
        assert!(!order_submit_ok(None, Some(&loaded), "ord-old", 2));
        assert!(!order_submit_ok(Some("ord-old"), Some(&loaded), "", 2));
        let mixed = OrderEventPage {
            items: vec![event("ord-new", 1), event("ord-old", 2)],
            access: Access::none(),
        };
        assert!(!order_submit_ok(Some("ord-old"), Some(&mixed), "ord-old", 2));
        let empty = OrderEventPage {
            items: Vec::new(),
            access: Access::none(),
        };
        assert!(!order_submit_ok(Some("ord-new"), Some(&empty), "ord-new", 1));
        assert!(!order_submit_ok(None, Some(&empty), "", 0));
    }

    #[test]
    fn tracking_identity_denies_pending_prior_order() {
        assert!(tracking_matches(Some("ord-1"), Some("ord-1")));
        assert!(!tracking_matches(Some("ord-2"), Some("ord-1")));
        assert!(!tracking_matches(None, Some("ord-1")));
        assert!(!tracking_matches(Some("ord-1"), None));
        assert!(!tracking_matches(None, None));
        let prior = vec![SpecDetailOperation {
            id: "op-old".to_owned(),
            resource_id: "res-old".to_owned(),
            resource_name: "Old mixer".to_owned(),
            name: "Mix".to_owned(),
            setup_minutes: 5,
            run_minutes_per_batch: 10,
            ordinal: 0,
        }];
        let choices = if tracking_matches(Some("ord-new"), Some("ord-old")) {
            operation_choices(&prior)
        } else {
            Vec::new()
        };
        assert!(choices.is_empty());
        assert!(!choices.iter().any(|(op_id, _)| op_id == "op-old"));
    }

    #[test]
    fn track_moved_only_for_new_scoped_order() {
        let seen_none = None::<String>;
        let seen_old = Some("ord-old".to_owned());
        let want_none = None::<String>;
        let want_old = Some("ord-old".to_owned());
        let want_new = Some("ord-new".to_owned());
        assert!(track_moved(&want_new, &seen_none));
        assert!(track_moved(&want_new, &seen_old));
        assert!(!track_moved(&want_old, &seen_old));
        assert!(!track_moved(&want_none, &seen_none));
        assert!(!track_moved(&want_none, &seen_old));
    }

    #[test]
    fn recommendations_for_denies_prior_scenario_items() {
        let rec = |id: &str, scenario_id: &str| Recommendation {
            id: id.to_owned(),
            scenario_id: scenario_id.to_owned(),
            scenario_version: 1,
            recommended_quantity_milli: 1000,
            required_minutes: 30,
            feasible_date: "2026-12-31".to_owned(),
            state: "proposed".to_owned(),
            version: 1,
        };
        let page = RecommendationPage {
            items: vec![rec("rec-old", "scn-old"), rec("rec-new", "scn-new")],
            access: Access::none(),
        };
        let kept = recommendations_for(&page, "scn-new");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].id, "rec-new");
        assert!(recommendations_for(&page, "scn-absent").is_empty());
    }

    #[test]
    fn recommendation_record_identity_denies_foreign_row() {
        assert!(recommendation_matches(Some("rec-1"), "rec-1"));
        assert!(!recommendation_matches(Some("rec-2"), "rec-1"));
        assert!(!recommendation_matches(None, "rec-1"));
        assert!(!recommendation_matches(Some("rec-1"), ""));
        assert!(!recommendation_matches(None, ""));
        assert_eq!(rec_review_actions("proposed"), vec!["approve", "reject"]);
        assert!(rec_review_actions("approved").is_empty());
        assert!(rec_review_actions("rejected").is_empty());
    }

    #[test]
    fn recommendation_record_access_denied_hides_detail_and_panel() {
        let src = include_str!("screens.rs");
        let body = src
            .split("pub fn RecommendationRecord")
            .nth(1)
            .expect("RecommendationRecord");
        let body = body.split("pub fn OrderRecord").next().expect("OrderRecord");
        assert_eq!(body.matches("p.access().await").count(), 1);
        let access_decl = body.find("let access = use_resource").expect("access resource");
        let record_decl = body.find("let record = use_resource").expect("record resource");
        assert!(access_decl < record_decl);
        let guard = body
            .find("Some(Ok(found)) if found.read")
            .expect("read guard");
        let fetch = body
            .find("p.get_recommendation(&want).await")
            .expect("recommendation fetch");
        assert!(guard < fetch);
        let gate = body.find("let data_visible =").expect("data gate");
        let detail = body
            .find("View::Ready(Some(rec)) if data_visible")
            .expect("detail arm");
        let fail = body.find("fail_block(error, retry_access)").expect("access fail block");
        let panel_gate = body.find("if data_visible {").expect("panel gate");
        let panel = body
            .find("OrderPanel(port.clone(), None, rec_track.clone(), true, access_now.clone())")
            .expect("panel");
        assert!(gate < detail);
        assert!(detail < fail);
        assert!(fail < panel_gate);
        assert!(panel_gate < panel);
        assert!(body.contains("let access_pending = access.pending();"));
        assert!(body.contains("access_failure((*got_access).as_ref())"));
        assert!(body.contains("View::Ready(None) if access_pending"));
        assert!(body.contains("View::Ready(None) if access_denied"));
        assert!(body.contains("View::Ready(None) if access_read"));
        assert!(!body.contains("access_record"));
    }

    #[test]
    fn drawer_first_fields_use_autofocus() {
        let src = include_str!("screens.rs");
        let auto = ["auto", "focus: true"].concat();
        let modal = ["aria_", "modal: \"true\""].concat();
        assert_eq!(src.matches(&auto).count(), 2);
        assert_eq!(src.matches(&modal).count(), 2);
        assert_eq!(src.matches(&auto).count(), src.matches(&modal).count());
        assert!(src.contains("id: \"mfg-name\""));
        assert!(src.contains("id: \"mfg-calc-warehouse\""));
    }

    #[test]
    fn stale_pick_identity_denies_prior_selection() {
        let old = Some("ord-old".to_owned());
        let new = Some("ord-new".to_owned());
        assert!(!pick_moved(&old, &old));
        assert!(pick_moved(&old, &new));
        assert!(pick_moved(&old, &None));
        assert!(pick_moved(&None, &new));
        assert!(!pick_moved(&None, &None));
        let refreshed = Some("ord-new".to_owned());
        assert!(!pick_moved(&new, &refreshed));
    }

    #[test]
    fn order_record_identity_and_denied_scope() {
        assert!(order_record_matches(Some("ord-1"), "ord-1"));
        assert!(!order_record_matches(Some("ord-2"), "ord-1"));
        assert!(!order_record_matches(None, "ord-1"));
        assert!(!order_record_matches(Some("ord-1"), ""));
        assert!(!order_record_matches(Some(""), ""));
        assert!(order_record_denied(&ManufacturingError::Forbidden));
        assert!(!order_record_denied(&ManufacturingError::Unauthorized));
        assert!(!order_record_denied(&ManufacturingError::NotFound));
        let src = include_str!("screens.rs");
        assert!(src.contains("This record is unavailable in your current work scope."));
        assert!(src.contains("aria_label: \"Work order record\""));
    }

    #[test]
    fn order_record_forbidden_suppresses_detail_and_panel() {
        assert!(order_record_denied(&ManufacturingError::Forbidden));
        assert!(!order_record_denied(&ManufacturingError::Unauthorized));
        assert!(!order_record_denied(&ManufacturingError::NotFound));
        assert!(!order_record_denied(&ManufacturingError::Unavailable(
            "x".to_owned()
        )));
        let src = include_str!("screens.rs");
        let body = src.split("pub fn OrderRecord").nth(1).expect("OrderRecord");
        let denied = body
            .find("View::Fail(error) if order_record_denied(error)")
            .expect("denied arm");
        let generic = body
            .find("View::Fail(error) => fail_block")
            .expect("generic arm");
        assert!(denied < generic);
        let alert = body
            .find("This record is unavailable in your current work scope.")
            .expect("alert");
        assert!(alert < generic);
        assert!(body[..generic].contains("role: \"alert\""));
        assert!(body.contains("Some(Ok(Some(detail)))"));
        assert!(body.contains("order_record_matches(Some(detail.order.id.as_str()), &id)"));
        assert!(body.contains("View::Ready(Some(detail)) if data_visible"));
        let absent = body
            .find("View::Fail(error) if *error == ManufacturingError::NotFound && access_read")
            .expect("absent arm");
        assert!(denied < absent);
        assert!(absent < generic);
        let gate = body.find("if matched && !access_pending {").expect("panel gate");
        let panel = body
            .find("OrderPanel(port.clone(), Some(id.clone())")
            .expect("panel");
        assert!(gate < panel);
    }

    #[test]
    fn order_access_failure_surfaces_instead_of_role_fallback() {
        assert_eq!(
            order_access_failure(Some(&Err(ManufacturingError::Forbidden))),
            Some(ManufacturingError::Forbidden)
        );
        assert_eq!(
            order_access_failure(Some(&Err(ManufacturingError::Unauthorized))),
            Some(ManufacturingError::Unauthorized)
        );
        assert_eq!(
            order_access_failure(Some(&Err(ManufacturingError::Unavailable(
                "x".to_owned()
            )))),
            Some(ManufacturingError::Unavailable("x".to_owned()))
        );
        assert_eq!(order_access_failure(Some(&Ok(Access::none()))), None);
        assert_eq!(order_access_failure(None), None);
        let src = include_str!("screens.rs");
        let body = src.split("pub fn OrderRecord").nth(1).expect("OrderRecord");
        let fail = body
            .find("fail_block(error, retry_access)")
            .expect("access fail block");
        let panel = body
            .find("OrderPanel(port.clone(), Some(id.clone())")
            .expect("panel");
        assert!(fail < panel);
        assert!(body.contains("order_access_failure((*got_access).as_ref())"));
        assert!(body.contains("let access_pending = access.pending();"));
    }

    #[test]
    fn order_record_pending_access_shows_loading_not_panel() {
        let src = include_str!("screens.rs");
        let body = src.split("pub fn OrderRecord").nth(1).expect("OrderRecord");
        let body = body.split("pub fn OrderList").next().expect("OrderList");
        let pending = body
            .find("let access_pending = access.pending();")
            .expect("pending snapshot");
        let gate = body.find("if matched && access_pending").expect("loading gate");
        let panel_gate = body
            .find("if matched && !access_pending {")
            .expect("panel gate");
        let panel = body
            .find("OrderPanel(port.clone(), Some(id.clone())")
            .expect("panel");
        assert!(pending < gate);
        assert!(gate < panel_gate);
        assert!(panel_gate < panel);
        let after_gate = &body[gate..];
        let loading = after_gate.find("Loading…").expect("loading after gate");
        assert!(loading < panel_gate - gate);
        let panel_block = &body[panel_gate..panel];
        assert!(!panel_block.contains("Loading…"));
    }

    #[test]
    fn order_record_access_failure_hides_loaded_order() {
        let ok = Ok(Access {
            read: true,
            write: false,
            review: false,
            role: Some("viewer".to_owned()),
        });
        let none = Ok(Access::none());
        let write_only = Ok(Access {
            read: false,
            write: true,
            review: true,
            role: Some("planner".to_owned()),
        });
        let denied = Err(ManufacturingError::Forbidden);
        let signed_out = Err(ManufacturingError::Unauthorized);
        assert!(order_record_data_visible(true, Some(&ok), false));
        assert!(!order_record_data_visible(true, Some(&none), false));
        assert!(!order_record_data_visible(true, Some(&write_only), false));
        assert!(!order_record_data_visible(true, Some(&denied), false));
        assert!(!order_record_data_visible(true, Some(&signed_out), false));
        assert!(!order_record_data_visible(true, Some(&ok), true));
        assert!(!order_record_data_visible(false, Some(&ok), false));
        assert!(!order_record_data_visible(true, None, false));
        let src = include_str!("screens.rs");
        let body = src.split("pub fn OrderRecord").nth(1).expect("OrderRecord");
        let body = body.split("pub fn OrderList").next().expect("OrderList");
        let gate = body.find("let data_visible =").expect("data gate");
        let detail = body
            .find("View::Ready(Some(detail)) if data_visible")
            .expect("detail arm");
        let panel = body
            .find("OrderPanel(port.clone(), Some(id.clone())")
            .expect("panel");
        assert!(gate < detail);
        assert!(detail < panel);
        assert_eq!(body.matches("p.access().await").count(), 1);
        let access_decl = body
            .find("let access = use_resource")
            .expect("access resource");
        let record_decl = body
            .find("let record = use_resource")
            .expect("record resource");
        assert!(access_decl < record_decl);
        let read_guard = body
            .find("Some(Ok(found)) if found.read")
            .expect("read guard");
        let fetch = body.find("p.order_detail(&want).await").expect("order fetch");
        assert!(read_guard < fetch);
        let stale_guard = body
            .find("if pair_stale(&live, &p, &want) {")
            .expect("stale guard");
        assert!(read_guard < stale_guard);
        assert!(stale_guard < fetch);
        let pending_arm = body
            .find("View::Ready(None) if access_pending")
            .expect("pending arm");
        let denied_arm = body
            .find("View::Ready(None) if access_denied")
            .expect("denied arm");
        let genuine = body
            .find("View::Ready(None) if access_read")
            .expect("genuine arm");
        assert!(pending_arm < denied_arm);
        assert!(denied_arm < genuine);
        assert!(body.contains("View::Ready(None) if access_error.is_some()"));
    }

    #[test]
    fn scenario_list_embeds_resource_configuration() {
        let src = include_str!("screens.rs");
        let body = src.split("pub fn ScenarioList").nth(1).expect("ScenarioList");
        let body = body
            .split("pub fn ScenarioRecord")
            .next()
            .expect("ScenarioRecord");
        let embed = body
            .find("resource_panel(port.clone())")
            .expect("resources embed");
        let list = body
            .find("aria_label: \"Planning scenarios\"")
            .expect("scenario list");
        assert!(embed < list);
        assert!(!body.contains("ResourceList(port.clone()"));
        let resources = src
            .split("fn resource_panel")
            .nth(1)
            .expect("resource_panel");
        let resources = resources
            .split("pub fn ResourceList")
            .next()
            .expect("ResourceList");
        assert!(resources.contains("resource_note(&list_access)"));
        assert!(resources.contains("if access_ok"));
        assert!(resources.contains("\"New production resource\""));
        assert!(resources.contains("\"Save calendar override\""));
        assert!(!resources.contains("mfg-root"));
        assert!(!resources.contains("{CSS}"));
        assert!(!resources.contains("head("));
        let standalone = src
            .split("pub fn ResourceList")
            .nth(1)
            .expect("ResourceList");
        let standalone = standalone
            .split("pub fn PostingPreparation")
            .next()
            .expect("PostingPreparation");
        assert!(standalone.contains("mfg-root"));
        assert!(standalone.contains("{CSS}"));
        assert!(standalone.contains("head(\"Production resources\""));
        assert!(standalone.contains("resource_panel(port)"));
    }

    #[test]
    fn order_record_section_defaults_to_overview_and_rejects_unknown() {
        assert_eq!(order_record_section(None), Some("overview"));
        assert_eq!(order_record_section(Some("")), Some("overview"));
        assert_eq!(order_record_section(Some("overview")), Some("overview"));
        assert_eq!(order_record_section(Some("history")), None);
        assert_eq!(order_record_section(Some("Overview")), None);
        assert_eq!(order_record_section(Some("details")), None);
        assert_eq!(order_record_section(Some(" overview")), None);
        assert_eq!(order_record_section(Some("overview ")), None);
    }

    #[test]
    fn order_record_section_denies_before_delegating_to_shared_renderer() {
        let src = include_str!("screens.rs");
        let body = src
            .split("pub fn OrderRecordSection")
            .nth(1)
            .expect("OrderRecordSection");
        let body = body.split("pub fn OrderList").next().expect("OrderList");
        let gate = body
            .find("order_record_section(section.as_deref()).is_none()")
            .expect("section gate");
        let denied = body.find("Work order not found").expect("denied shell");
        let shared = body
            .find("OrderRecord(port, holding_slug, id)")
            .expect("shared renderer");
        assert!(gate < denied);
        assert!(denied < shared);
        assert!(!body[..shared].contains("get_order"));
        assert!(body.contains("aria_label: \"Work order record\""));
    }

    #[test]
    fn scenario_record_section_defaults_to_overview_and_rejects_unknown() {
        assert_eq!(scenario_record_section(None), Some("overview"));
        assert_eq!(scenario_record_section(Some("")), Some("overview"));
        assert_eq!(scenario_record_section(Some("overview")), Some("overview"));
        assert_eq!(scenario_record_section(Some("history")), None);
        assert_eq!(scenario_record_section(Some("Overview")), None);
        assert_eq!(scenario_record_section(Some("shortages")), None);
        assert_eq!(scenario_record_section(Some(" overview")), None);
        assert_eq!(scenario_record_section(Some("overview ")), None);
    }

    #[test]
    fn scenario_record_section_denies_before_delegating_to_shared_renderer() {
        let src = include_str!("screens.rs");
        let body = src
            .split("pub fn ScenarioRecordSection")
            .nth(1)
            .expect("ScenarioRecordSection");
        let body = body
            .split("pub fn RecommendationRecord")
            .next()
            .expect("RecommendationRecord");
        let gate = body
            .find("scenario_record_section(section.as_deref()).is_none()")
            .expect("section gate");
        let denied = body.find("Planning scenario not found").expect("denied shell");
        let shared = body
            .find("ScenarioRecord(port, holding_slug, id)")
            .expect("shared renderer");
        assert!(gate < denied);
        assert!(denied < shared);
        assert!(!body[..shared].contains("get_scenario"));
        assert!(body.contains("aria_label: \"Planning scenario record\""));
    }

    #[test]
    fn spec_record_section_defaults_to_overview_and_rejects_unknown() {
        assert_eq!(spec_record_section(None), Some("overview"));
        assert_eq!(spec_record_section(Some("")), Some("overview"));
        assert_eq!(spec_record_section(Some("overview")), Some("overview"));
        assert_eq!(spec_record_section(Some("history")), None);
        assert_eq!(spec_record_section(Some("Overview")), None);
        assert_eq!(spec_record_section(Some("composition")), None);
        assert_eq!(spec_record_section(Some(" overview")), None);
        assert_eq!(spec_record_section(Some("overview ")), None);
    }

    #[test]
    fn spec_record_section_denies_before_delegating_to_shared_renderer() {
        let src = include_str!("screens.rs");
        let body = src
            .split("pub fn SpecRecordSection")
            .nth(1)
            .expect("SpecRecordSection");
        let body = body.split("pub fn OrderPanel").next().expect("OrderPanel");
        let gate = body
            .find("spec_record_section(section.as_deref()).is_none()")
            .expect("section gate");
        let denied = body.find("Specification not found").expect("denied shell");
        let shared = body
            .find("SpecRecord(port, holding_slug, id)")
            .expect("shared renderer");
        assert!(gate < denied);
        assert!(denied < shared);
        assert!(!body[..shared].contains("get_spec"));
        assert!(body.contains("aria_label: \"Specification record\""));
    }

    #[test]
    fn scenario_record_forbidden_suppresses_detail_and_panel() {
        assert!(scenario_record_denied(&ManufacturingError::Forbidden));
        assert!(!scenario_record_denied(&ManufacturingError::Unauthorized));
        assert!(!scenario_record_denied(&ManufacturingError::NotFound));
        assert!(!scenario_record_denied(&ManufacturingError::Unavailable(
            "x".to_owned()
        )));
        assert!(scenario_record_matches(Some("scn1"), "scn1"));
        assert!(!scenario_record_matches(Some("scn2"), "scn1"));
        assert!(!scenario_record_matches(None, "scn1"));
        assert!(!scenario_record_matches(Some("scn1"), ""));
        assert!(!scenario_record_matches(None, ""));
        let src = include_str!("screens.rs");
        let body = src.split("pub fn ScenarioRecord").nth(1).expect("ScenarioRecord");
        let body = body
            .split("pub fn ScenarioRecordSection")
            .next()
            .expect("ScenarioRecordSection");
        let denied = body
            .find("View::Fail(error) if scenario_record_denied(error)")
            .expect("denied arm");
        let generic = body
            .find("View::Fail(error) => fail_block")
            .expect("generic arm");
        assert!(denied < generic);
        let alert = body
            .find("This record is unavailable in your current work scope.")
            .expect("alert");
        assert!(alert < generic);
        assert!(body[..generic].contains("role: \"alert\""));
        assert!(body.contains("View::Ready(Some(scenario)) if data_visible"));
        assert!(body.contains("if scope_changed { None }"));
        assert!(body.contains("scenario_record_matches(Some(scenario.id.as_str()), &id)"));
        assert!(
            body.contains("record_data_visible(matched, (*got_access).as_ref(), access_pending)")
        );
        let gate = body.find("let data_visible =").expect("data gate");
        let detail = body
            .find("View::Ready(Some(scenario)) if data_visible")
            .expect("detail arm");
        let panel_gate = body.find("if data_visible {").expect("panel gate");
        let panel = body
            .find("OrderPanel(port.clone(), None, rec_track.clone(), true, access_now.clone())")
            .expect("panel");
        assert!(gate < detail);
        assert!(detail < panel_gate);
        assert!(panel_gate < panel);
        assert_eq!(body.matches("p.access().await").count(), 1);
        let access_decl = body
            .find("let access = use_resource")
            .expect("access resource");
        let record_decl = body
            .find("let record = use_resource")
            .expect("record resource");
        assert!(access_decl < record_decl);
        let read_guard = body
            .find("Some(Ok(found)) if found.read")
            .expect("read guard");
        let fetch = body
            .find("p.get_scenario(&want).await")
            .expect("scenario fetch");
        assert!(read_guard < fetch);
        let pending_arm = body
            .find("View::Ready(None) if access_pending")
            .expect("pending arm");
        let denied_arm = body
            .find("View::Ready(None) if access_denied")
            .expect("denied arm");
        let genuine = body
            .find("View::Ready(None) if access_read")
            .expect("genuine arm");
        assert!(pending_arm < denied_arm);
        assert!(denied_arm < genuine);
        assert!(body.contains("&& access_read"));
    }

    #[test]
    fn scenario_detail_denied_surfaces_instead_of_unavailable_note() {
        assert!(scenario_detail_denied(&ManufacturingError::Forbidden));
        assert!(scenario_detail_denied(&ManufacturingError::Unauthorized));
        assert!(!scenario_detail_denied(&ManufacturingError::NotFound));
        assert!(!scenario_detail_denied(&ManufacturingError::Invalid(
            "planning scenario detail is unavailable here".to_owned()
        )));
        assert!(!scenario_detail_denied(&ManufacturingError::Unavailable(
            "x".to_owned()
        )));
        assert!(!scenario_detail_denied(&ManufacturingError::Conflict(
            "x".to_owned()
        )));
        let src = include_str!("screens.rs");
        assert!(src.matches("scenario_detail_denied(error)").count() >= 2);
        let body = src.split("pub fn ScenarioRecord").nth(1).expect("ScenarioRecord");
        let body = body
            .split("pub fn ScenarioRecordSection")
            .next()
            .expect("ScenarioRecordSection");
        let denied = body
            .find("View::Fail(error) if scenario_detail_denied(error)")
            .expect("detail denied arm");
        body[denied..]
            .find("fail_block(error, retry_detail)")
            .expect("detail fail block");
        let note = body
            .find("View::Ready(_) | View::Fail(_) => scenario_shortages_note()")
            .expect("shortages note arm");
        assert!(denied < note);
    }

    #[test]
    fn spec_and_scenario_record_access_failure_hides_loaded_record() {
        assert!(spec_detail_denied(&ManufacturingError::Forbidden));
        assert!(spec_detail_denied(&ManufacturingError::Unauthorized));
        assert!(!spec_detail_denied(&ManufacturingError::NotFound));
        assert!(!spec_detail_denied(&ManufacturingError::Invalid(
            "specification detail is unavailable here".to_owned()
        )));
        let ok = Ok(Access::none());
        let denied = Err(ManufacturingError::Forbidden);
        let signed_out = Err(ManufacturingError::Unauthorized);
        assert!(record_data_visible(true, Some(&ok), false));
        assert!(!record_data_visible(true, Some(&denied), false));
        assert!(!record_data_visible(true, Some(&signed_out), false));
        assert!(!record_data_visible(true, Some(&ok), true));
        assert!(!record_data_visible(false, Some(&ok), false));
        assert!(!record_data_visible(true, None, false));
        assert_eq!(
            access_failure(Some(&denied)),
            Some(ManufacturingError::Forbidden)
        );
        assert_eq!(access_failure(Some(&ok)), None);
        assert_eq!(access_failure(None), None);
        let src = include_str!("screens.rs");
        let spec = src.split("pub fn SpecRecord(").nth(1).expect("SpecRecord");
        let spec = spec.split("pub fn SpecRecordSection").next().expect("SpecRecordSection");
        let gate = spec.find("let data_visible =").expect("spec data gate");
        let detail = spec
            .find("View::Ready(Some(spec)) if data_visible")
            .expect("spec detail arm");
        let denied_arm = spec
            .find("View::Fail(error) if spec_detail_denied(error)")
            .expect("spec detail denied arm");
        let note = spec
            .find("View::Ready(_) | View::Fail(_) => spec_composition_note()")
            .expect("spec composition note arm");
        assert!(gate < detail);
        assert!(detail < denied_arm);
        assert!(denied_arm < note);
        assert_eq!(spec.matches("p.access().await").count(), 1);
        let access_decl = spec
            .find("let access = use_resource")
            .expect("access resource");
        let record_decl = spec
            .find("let record = use_resource")
            .expect("record resource");
        let detail_decl = spec
            .find("let detail = use_resource")
            .expect("detail resource");
        assert!(access_decl < record_decl);
        assert!(record_decl < detail_decl);
        let read_guard = spec
            .find("Some(Ok(found)) if found.read")
            .expect("read guard");
        let fetch = spec.find("p.get_spec(&want).await").expect("spec fetch");
        let detail_fetch = spec
            .find("p.spec_detail(&want).await")
            .expect("detail fetch");
        assert!(read_guard < fetch);
        assert!(read_guard < detail_fetch);
        assert_eq!(spec.matches("Some(Ok(found)) if found.read").count(), 4);
        assert_eq!(
            spec.matches("if pair_stale(&live, &p, &want) {").count(),
            2
        );
        let stale_guard = spec
            .find("if pair_stale(&live, &p, &want) {")
            .expect("stale guard");
        assert!(read_guard < stale_guard);
        assert!(stale_guard < fetch);
        let pending_arm = spec
            .find("View::Ready(None) if access_pending")
            .expect("pending arm");
        let denied_none_arm = spec
            .find("View::Ready(None) if access_denied")
            .expect("denied arm");
        let genuine_arm = spec
            .find("View::Ready(None) if access_read")
            .expect("genuine arm");
        assert!(pending_arm < denied_none_arm);
        assert!(denied_none_arm < genuine_arm);
        assert!(spec.contains("View::Ready(None) if access_error.is_some()"));
        assert!(spec.contains("This record is unavailable in your current work scope."));
        assert!(!spec.contains("record_data_visible(spec_matched"));
        assert!(!spec.contains("access_record"));
        let scenario = src
            .split("pub fn ScenarioRecord(")
            .nth(1)
            .expect("ScenarioRecord");
        let scenario = scenario
            .split("pub fn ScenarioRecordSection")
            .next()
            .expect("ScenarioRecordSection");
        let gate = scenario.find("let data_visible =").expect("scenario data gate");
        let detail = scenario
            .find("View::Ready(Some(scenario)) if data_visible")
            .expect("scenario detail arm");
        let panel = scenario
            .find("if data_visible {")
            .expect("scenario panel gate");
        assert!(gate < detail);
        assert!(detail < panel);
    }

    #[test]
    fn scenario_list_denied_and_failure_show_no_rows_or_create_note() {
        assert!(!scenario_list_ready(
            Some(&ManufacturingError::Forbidden),
            false
        ));
        assert!(!scenario_list_ready(
            Some(&ManufacturingError::Unauthorized),
            false
        ));
        assert!(!scenario_list_ready(
            Some(&ManufacturingError::Unavailable("x".to_owned())),
            false
        ));
        assert!(!scenario_list_ready(None, true));
        assert!(scenario_list_ready(None, false));
        assert!(error_line(&ManufacturingError::Forbidden).contains("permission"));
        assert!(error_line(&ManufacturingError::Unauthorized).contains("Sign-in required"));
        let src = include_str!("screens.rs");
        let body = src.split("pub fn ScenarioList").nth(1).expect("ScenarioList");
        let body = body
            .split("pub fn ScenarioRecord")
            .next()
            .expect("ScenarioRecord");
        let fail = body
            .find("View::Fail(error) => (Vec::new(), Some(error.clone()), Access::none())")
            .expect("list fail arm");
        let block = body.find("fail_block(error, retry_list)").expect("fail block");
        let empty = body
            .find("if !waiting && list_error.is_none() && rows.is_empty()")
            .expect("empty gate");
        let gate = body
            .find("scenario_list_ready(list_error.as_ref(), waiting)")
            .expect("note gate");
        let create = body.find("\"New planning scenario\"").expect("create action");
        assert!(fail < block);
        assert!(block < empty);
        assert!(gate < create);
        assert!(body.contains("p.list_scenarios().await"));
    }

    #[test]
    fn production_links_only_authorized_children_planning_first() {
        assert_eq!(
            production_href("acme", "planning").as_deref(),
            Some("/holdings/acme/production/planning")
        );
        assert_eq!(
            production_href("acme", "manufacturing").as_deref(),
            Some("/holdings/acme/production/manufacturing")
        );
        assert_eq!(production_href("acme", "settings"), None);
        assert_eq!(production_href("acme", ""), None);
        assert_eq!(production_href("", "planning"), None);
        for bad in ["..", ".", "Acme", "a/b", "a b", &"a".repeat(129)] {
            assert_eq!(production_href(bad, "planning"), None, "{bad}");
        }
        assert!(production_href(&"a".repeat(128), "planning").is_some());
        let labels = |found: Vec<(String, String)>| {
            found
                .into_iter()
                .map(|(label, _)| label)
                .collect::<Vec<_>>()
        };
        let all = production_links("acme", true, true);
        assert_eq!(
            labels(all.clone()),
            vec!["Production planning".to_owned(), "Production work".to_owned()]
        );
        assert!(all[0].1.ends_with("/production/planning"), "{all:?}");
        assert!(all[1].1.ends_with("/production/manufacturing"), "{all:?}");
        assert_eq!(
            labels(production_links("acme", true, false)),
            vec!["Production planning".to_owned()]
        );
        assert_eq!(
            labels(production_links("acme", false, true)),
            vec!["Production work".to_owned()]
        );
        assert!(production_links("acme", false, false).is_empty());
        assert!(production_links("bad/slug", true, true).is_empty());
    }

    #[test]
    fn initial_record_retry_refreshes_capability_source() {
        let src = include_str!("screens.rs");
        let body = src
            .split("pub fn InitialStockRecord(")
            .nth(1)
            .expect("InitialStockRecord");
        let body = body.split("fn page_currency").next().expect("page_currency");
        let retry_dec = body
            .split("let retry_dec = Callback::new")
            .nth(1)
            .expect("retry_dec");
        let retry_dec = retry_dec.split("let retry_assign").next().expect("retry_assign");
        assert!(retry_dec.contains("let mut s = source;"), "{retry_dec}");
        let retry_assign = body
            .split("let retry_assign = Callback::new")
            .nth(1)
            .expect("retry_assign");
        let retry_assign = retry_assign
            .split("let record_now")
            .next()
            .expect("record_now");
        assert!(
            retry_assign.contains("let mut s = flow_source;"),
            "{retry_assign}"
        );
        let receipt = body
            .split("if let Some(done) = &assign_receipt")
            .nth(1)
            .expect("assign receipt");
        assert!(receipt.contains("\"Reload flow\""), "{receipt}");
    }
}
