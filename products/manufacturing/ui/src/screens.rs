use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, CalculateScenario, CompleteOperation, CreateSpec, ManufacturingError, ManufacturingPort,
    MaterialAllocation, OrderEvent, OrderEventPage, OutputAllocation, Recommendation,
    RecommendationCommand, RecommendationPage, ReportOrder, Scenario, ScenarioPage, Spec,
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

pub fn scenario_totals(page: &ScenarioPage) -> (i64, usize) {
    let mut demand: i64 = 0;
    let mut shortages: usize = 0;
    for scenario in &page.items {
        demand = demand.saturating_add(scenario.demand_quantity_milli);
        shortages = shortages.saturating_add(scenario.shortage_count);
    }
    (demand, shortages)
}

pub fn qty_text_ok(text: &str) -> bool {
    let trimmed = text.trim();
    let dotted = trimmed.contains('.');
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    !whole.is_empty()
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
    Ok(CalculateScenario {
        warehouse_id,
        specification_id,
        specification_version: spec_version,
        demand_quantity: demand.trim().to_owned(),
        due_date: due.to_owned(),
        start_date: start,
        capacity_minutes,
    })
}

pub fn approved_specs<'a>(page: &'a SpecPage) -> Vec<&'a Spec> {
    page.items
        .iter()
        .filter(|spec| spec.state == "approved")
        .collect()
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

pub fn can_cancel_order(status: &str) -> bool {
    matches!(status, "planned" | "reserved")
}

pub fn can_scrap_order(status: &str) -> bool {
    status == "qc_failed"
}

pub fn order_actions(status: &str) -> Vec<&'static str> {
    match status {
        "planned" => vec!["reserve", "cancel"],
        "reserved" => vec!["issue", "cancel"],
        "in_progress" => vec!["complete-operation", "report"],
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
        "pass-qc" | "scrap" => access.can_review(),
        _ => access.can_write(),
    }
}

pub fn allowed_order_actions(access: &Access, status: &str) -> Vec<&'static str> {
    order_actions(status)
        .into_iter()
        .filter(|action| order_access_ok(access, action))
        .collect()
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

pub fn spec_review_note(access: &Access, state: &str) -> Option<String> {
    if review_actions(state).is_empty() || access.can_write() {
        None
    } else {
        Some(
            "Your role can view this specification but cannot review it. Reviewing needs the records.write permission."
                .to_owned(),
        )
    }
}

pub fn rec_review_note(access: &Access, state: &str) -> Option<String> {
    if rec_review_actions(state).is_empty() || access.can_write() {
        None
    } else {
        Some(
            "Your role can view this recommendation but cannot review it. Reviewing needs the records.write permission."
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
        let permission = if matches!(action, "pass-qc" | "scrap") {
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

pub fn now_ms() -> Option<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|span| i64::try_from(span.as_millis()).ok())
}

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
    !whole.is_empty()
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
        .ok_or_else(|| "Give the routing operation id from the run.".to_owned())?;
    let labor: i64 = labor_minutes
        .trim()
        .parse()
        .map_err(|_| "Labor minutes must be a whole number, zero or more.".to_owned())?;
    if labor < 0 {
        return Err("Labor minutes must be zero or more.".to_owned());
    }
    let machine: i64 = machine_minutes
        .trim()
        .parse()
        .map_err(|_| "Machine minutes must be a whole number, zero or more.".to_owned())?;
    if machine < 0 {
        return Err("Machine minutes must be zero or more.".to_owned());
    }
    Ok(CompleteOperation {
        operation_id,
        labor_minutes: labor,
        machine_minutes: machine,
    })
}

pub fn draft_material_allocations(text: &str) -> Result<Vec<MaterialAllocation>, String> {
    let mut out = Vec::new();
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
        out.push(OutputAllocation {
            quantity: fields[0].to_owned(),
            lot_code: identity(fields[1])?,
            serial_number: identity(fields[2])?,
            expiry_date,
        });
        if out.len() > 500 {
            return Err("Select at most five hundred output lots.".to_owned());
        }
    }
    Ok(out)
}

pub fn order_event_row(event: &OrderEvent) -> Row {
    Row {
        id: event.id.clone(),
        title: format!("v{} \u{b7} {}", event.version, event.action),
        sub: join_bits(&[&event.status, &event.reason]),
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

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "mfg-empty",
            p { class: "mfg-empty-title", "{title}" }
            p { class: "mfg-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn ManufacturingHome(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let specs = use_resource(move || {
        let p = first.clone();
        async move { p.list_specs().await }
    });
    let second = port.clone();
    let scenarios = use_resource(move || {
        let p = second.clone();
        async move { p.list_scenarios().await }
    });
    let third = port.clone();
    let recs = use_resource(move || {
        let p = third.clone();
        async move { p.list_recommendations().await }
    });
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
            View::Ready(page) => {
                let (demand, shortages) = scenario_totals(page);
                (
                    qty(demand),
                    "Loaded".to_owned(),
                    shortages.to_string(),
                    "Loaded".to_owned(),
                )
            }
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
    Issue { allocations: Vec<MaterialAllocation> },
    Report { report: ReportOrder },
    PassQc { allocations: Vec<OutputAllocation> },
    FailQc,
    Rework,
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
        ExecKind::FailQc => "fail-qc",
        ExecKind::Rework => "rework",
        ExecKind::Complete { .. } => "complete-operation",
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
    let busy = busy && mine;
    let reason_now = reason_signal.read().clone();
    let problem_now = problem_signal.read().clone();
    let input_id = format!("mfg-rec-{}", rec.id);
    let approve_id = rec.id.clone();
    let approve_version = rec.version;
    let reject_id = rec.id.clone();
    let reject_version = rec.version;
    rsx! {
        {recommendation_detail(&rec)}
        if !rec_review_actions(&rec.state).is_empty() && access.can_write() {
            div { class: "mfg-review",
                label { class: "mfg-label", for: "{input_id}",
                    "Review reason"
                    input {
                        id: "{input_id}",
                        class: "mfg-input",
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
                            disabled: busy,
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
                                let held = prior.as_ref() == Some(&wanted)
                                    && !key_signal.read().is_empty();
                                if !held {
                                    match mint() {
                                        Some(fresh) => key_signal.set(fresh),
                                        None => {
                                            problem_signal.set(Some(NONCE_TEXT.to_owned()));
                                            return;
                                        }
                                    }
                                }
                                intent_signal.set(Some(wanted));
                                if held {
                                    restart.call(());
                                }
                            },
                            "{rec_action_label(\"approve\")}"
                        }
                        button {
                            class: "mfg-btn mfg-btn-ghost",
                            type: "button",
                            disabled: busy,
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
                                let held = prior.as_ref() == Some(&wanted)
                                    && !key_signal.read().is_empty();
                                if !held {
                                    match mint() {
                                        Some(fresh) => key_signal.set(fresh),
                                        None => {
                                            problem_signal.set(Some(NONCE_TEXT.to_owned()));
                                            return;
                                        }
                                    }
                                }
                                intent_signal.set(Some(wanted));
                                if held {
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
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_specs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_spec(&id).await,
                None => Ok(None),
            }
        }
    });
    let mut review_reason = use_signal(|| String::new());
    let mut review_intent = use_signal(|| None::<ReviewIntent>);
    let mut review_key = use_signal(|| String::new());
    let mut review_problem = use_signal(|| None::<String>);
    let review_port = port.clone();
    let review_done = use_resource(move || {
        let p = review_port.clone();
        async move {
            match review_intent.read().clone() {
                Some(intent) => {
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
    let mut create_intent = use_signal(|| None::<CreateSpec>);
    let mut create_key = use_signal(|| String::new());
    let mut create_problem = use_signal(|| None::<String>);
    let create_port = port.clone();
    let create_done = use_resource(move || {
        let p = create_port.clone();
        async move {
            match create_intent.read().clone() {
                Some(draft) => {
                    let key = create_key.read().clone();
                    Some(p.create_spec(&draft, &key).await)
                }
                None => None,
            }
        }
    });
    let got = list.read();
    let (rows, list_error, list_access) = match view((*got).as_ref()) {
        View::Ready(page) => (spec_rows(page), None, page.access.clone()),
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
    let mut current = use_signal(|| None::<Spec>);
    use_effect(move || {
        let next = match (*record.read()).as_ref() {
            Some(Ok(Some(spec))) => Some(spec.clone()),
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
    let got_create = create_done.read();
    let (create_receipt, create_error) =
        match ((*got_create).as_ref(), create_intent.read().clone()) {
            (Some(Some(Ok(done))), Some(_)) => (Some(done.clone()), None),
            (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let create_busy = create_intent.read().is_some() && (*got_create).is_none();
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
                            form_open.set(true);
                        },
                        "New specification"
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
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(spec)) => rsx! {
                            {spec_detail(spec)}
                            if let Some(note) = spec_review_note(&list_access, &spec.state) {
                                p { class: "mfg-muted", "{note}" }
                            }
                            if !review_actions(&spec.state).is_empty() && list_access.can_write() {
                                div { class: "mfg-review",
                                    label { class: "mfg-label", for: "mfg-review-reason",
                                        "Review reason"
                                        input {
                                            id: "mfg-review-reason",
                                            class: "mfg-input",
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
                                                        let held = prior.as_ref() == Some(&wanted) && !review_key.read().is_empty();
                                                        if !held {
                                                            match mint() {
                                                                Some(fresh) => review_key.set(fresh),
                                                                None => {
                                                                    review_problem.set(Some(NONCE_TEXT.to_owned()));
                                                                    return;
                                                                }
                                                            }
                                                        }
                                                        review_intent.set(Some(wanted.clone()));
                                                        if held {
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
                        create_intent.set(None);
                        create_problem.set(None);
                    },
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            form_open.set(false);
                            create_intent.set(None);
                            create_problem.set(None);
                        }
                    },
                }
                section { class: "mfg-drawer", role: "dialog", aria_modal: "true", aria_label: "New specification",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            form_open.set(false);
                            create_intent.set(None);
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
                                create_intent.set(None);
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
                            value: "{name_now}",
                            oninput: move |event| f_name.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-mode",
                        "Mode"
                        select {
                            id: "mfg-mode",
                            class: "mfg-input",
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
                            value: "{output_now}",
                            oninput: move |event| f_output.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-batch",
                        "Batch quantity"
                        input {
                            id: "mfg-batch",
                            class: "mfg-input",
                            value: "{batch_now}",
                            oninput: move |event| f_batch.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-yield",
                        "Expected yield (basis points)"
                        input {
                            id: "mfg-yield",
                            class: "mfg-input",
                            value: "{yield_now}",
                            oninput: move |event| f_yield.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-line-product",
                        "Material product id"
                        input {
                            id: "mfg-line-product",
                            class: "mfg-input",
                            value: "{line_product_now}",
                            oninput: move |event| f_line_product.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-line-qty",
                        "Material quantity per batch"
                        input {
                            id: "mfg-line-qty",
                            class: "mfg-input",
                            value: "{line_qty_now}",
                            oninput: move |event| f_line_qty.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-line-group",
                        "Substitution group (optional)"
                        input {
                            id: "mfg-line-group",
                            class: "mfg-input",
                            value: "{line_group_now}",
                            oninput: move |event| f_line_group.set(event.value()),
                        }
                    }
                    p { class: "mfg-muted", "Optional routing operation — fill every field or leave them all empty." }
                    label { class: "mfg-label", for: "mfg-op-resource",
                        "Operation resource id"
                        input {
                            id: "mfg-op-resource",
                            class: "mfg-input",
                            value: "{op_resource_now}",
                            oninput: move |event| f_op_resource.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-op-name",
                        "Operation name"
                        input {
                            id: "mfg-op-name",
                            class: "mfg-input",
                            value: "{op_name_now}",
                            oninput: move |event| f_op_name.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-op-setup",
                        "Setup minutes"
                        input {
                            id: "mfg-op-setup",
                            class: "mfg-input",
                            value: "{op_setup_now}",
                            oninput: move |event| f_op_setup.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-op-run",
                        "Run minutes per batch"
                        input {
                            id: "mfg-op-run",
                            class: "mfg-input",
                            value: "{op_run_now}",
                            oninput: move |event| f_op_run.set(event.value()),
                        }
                    }
                    if let Some(message) = &create_problem_now {
                        p { class: "mfg-error", role: "alert", "{message}" }
                    }
                    if let Some(error) = &create_error {
                        {fail_block(error, retry_create)}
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
                                match draft_spec(
                                    &v_name,
                                    &v_mode,
                                    &v_output,
                                    &v_batch,
                                    &v_yield,
                                    &v_line_product,
                                    &v_line_qty,
                                    &v_line_group,
                                    &v_op_resource,
                                    &v_op_name,
                                    &v_op_setup,
                                    &v_op_run,
                                ) {
                                    Ok(draft) => {
                                        let prior = create_intent.read().clone();
                                        let held = prior.as_ref() == Some(&draft)
                                            && !create_key.read().is_empty();
                                        if !held {
                                            match mint() {
                                                Some(fresh) => create_key.set(fresh),
                                                None => {
                                                    create_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            }
                                        }
                                        create_problem.set(None);
                                        create_intent.set(Some(draft));
                                        if held {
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_spec(&want).await
            }
        }
    });
    let access_record = record;
    let access_port = port.clone();
    let access = use_resource(move || {
        let p = access_port.clone();
        async move {
            let _seen = (*access_record.read()).clone();
            p.access().await
        }
    });
    let mut review_reason = use_signal(|| String::new());
    let mut review_intent = use_signal(|| None::<ReviewIntent>);
    let mut review_key = use_signal(|| String::new());
    let mut review_problem = use_signal(|| None::<String>);
    let review_port = port.clone();
    let review_done = use_resource(move || {
        let p = review_port.clone();
        async move {
            match review_intent.read().clone() {
                Some(intent) => {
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
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let mut current = use_signal(|| None::<Spec>);
    use_effect(move || {
        let next = match (*record.read()).as_ref() {
            Some(Ok(Some(spec))) => Some(spec.clone()),
            _ => None,
        };
        current.set(next);
    });
    let got_review = review_done.read();
    let (review_receipt, review_error) = match ((*got_review).as_ref(), review_intent.read().clone())
    {
        (Some(Some(Ok(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let review_busy = review_intent.read().is_some() && (*got_review).is_none();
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
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Specification", &holding_slug)}
            section { class: "mfg-card", aria_label: "Specification record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "mfg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(spec)) => rsx! {
                        {spec_detail(spec)}
                        if let Some(note) = spec_review_note(&access_now, &spec.state) {
                            p { class: "mfg-muted", "{note}" }
                        }
                        if !review_actions(&spec.state).is_empty() && access_now.can_write() {
                            div { class: "mfg-review",
                                label { class: "mfg-label", for: "mfg-record-reason",
                                    "Review reason"
                                    input {
                                        id: "mfg-record-reason",
                                        class: "mfg-input",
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
                                                    let held = prior.as_ref() == Some(&wanted) && !review_key.read().is_empty();
                                                    if !held {
                                                        match mint() {
                                                            Some(fresh) => review_key.set(fresh),
                                                            None => {
                                                                review_problem.set(Some(NONCE_TEXT.to_owned()));
                                                                return;
                                                            }
                                                        }
                                                    }
                                                    review_intent.set(Some(wanted.clone()));
                                                    if held {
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
                    View::Ready(None) => not_found("Specification not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ScenarioList(port: Arc<dyn ManufacturingPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_scenarios().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_scenario(&id).await,
                None => Ok(None),
            }
        }
    });
    let spec_port = port.clone();
    let specs = use_resource(move || {
        let p = spec_port.clone();
        async move { p.list_specs().await }
    });
    let rec_port = port.clone();
    let recs = use_resource(move || {
        let p = rec_port.clone();
        async move {
            match picked.read().clone() {
                Some(id) => p.list_scenario_recommendations(&id).await,
                None => Ok(RecommendationPage {
                    items: Vec::new(),
                    access: Access::none(),
                }),
            }
        }
    });
    let mut rec_reason = use_signal(|| String::new());
    let mut rec_intent = use_signal(|| None::<RecIntent>);
    let mut rec_key = use_signal(|| String::new());
    let mut rec_problem = use_signal(|| None::<String>);
    let rec_review_port = port.clone();
    let rec_done = use_resource(move || {
        let p = rec_review_port.clone();
        async move {
            match rec_intent.read().clone() {
                Some(intent) => {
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
    let cancel_port = port.clone();
    let cancel_done = use_resource(move || {
        let p = cancel_port.clone();
        async move {
            match cancel_intent.read().clone() {
                Some(intent) => {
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
    let mut o_lookup = use_signal(|| String::new());
    let mut o_order = use_signal(|| None::<String>);
    let o_events_port = port.clone();
    let o_events = use_resource(move || {
        let p = o_events_port.clone();
        async move {
            match o_order.read().clone() {
                Some(id) => Some(p.list_order_events(&id).await),
                None => None,
            }
        }
    });
    let mut o_reason = use_signal(|| String::new());
    let mut o_intent = use_signal(|| None::<OrderCancelIntent>);
    let mut o_key = use_signal(|| String::new());
    let mut o_problem = use_signal(|| None::<String>);
    let mut o_c_problem = use_signal(|| None::<String>);
    let o_cancel_port = port.clone();
    let o_cancel_done = use_resource(move || {
        let p = o_cancel_port.clone();
        async move {
            match o_intent.read().clone() {
                Some(intent) => {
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
    let o_scrap_port = port.clone();
    let o_scrap_done = use_resource(move || {
        let p = o_scrap_port.clone();
        async move {
            match o_s_intent.read().clone() {
                Some(intent) => {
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
    let mut x_op_labor = use_signal(|| "0".to_owned());
    let mut x_op_machine = use_signal(|| "0".to_owned());
    let mut x_issue_allocs = use_signal(|| String::new());
    let mut x_pass_allocs = use_signal(|| String::new());
    let x_port = port.clone();
    let x_done = use_resource(move || {
        let p = x_port.clone();
        async move {
            match x_intent.read().clone() {
                Some(intent) => {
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
                        ExecKind::Issue { allocations } => {
                            p.issue_order(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                allocations,
                                &key,
                            )
                            .await
                        }
                        ExecKind::Report { report } => {
                            p.report_order(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                report,
                                &key,
                            )
                            .await
                        }
                        ExecKind::PassQc { allocations } => {
                            p.pass_qc_order(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                allocations,
                                &key,
                            )
                            .await
                        }
                        ExecKind::FailQc => {
                            p.fail_qc_order(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
                                &key,
                            )
                            .await
                        }
                        ExecKind::Rework => {
                            p.rework_order(
                                &intent.id,
                                intent.version,
                                &intent.reason,
                                None,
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
    let mut form_open = use_signal(|| false);
    let mut c_warehouse = use_signal(|| String::new());
    let mut c_spec = use_signal(|| None::<String>);
    let mut c_demand = use_signal(|| String::new());
    let mut c_due = use_signal(|| String::new());
    let mut c_start = use_signal(|| String::new());
    let mut c_capacity = use_signal(|| String::new());
    let mut calc_intent = use_signal(|| None::<CalculateScenario>);
    let mut calc_key = use_signal(|| String::new());
    let mut calc_problem = use_signal(|| None::<String>);
    let calc_port = port.clone();
    let calc_done = use_resource(move || {
        let p = calc_port.clone();
        async move {
            match calc_intent.read().clone() {
                Some(draft) => {
                    let key = calc_key.read().clone();
                    Some(p.calculate_scenario(&draft, &key).await)
                }
                None => None,
            }
        }
    });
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
    });
    let mut current = use_signal(|| None::<Scenario>);
    use_effect(move || {
        let next = match (*record.read()).as_ref() {
            Some(Ok(Some(scenario))) => Some(scenario.clone()),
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
    let got_calc = calc_done.read();
    let (calc_receipt, calc_error) = match ((*got_calc).as_ref(), calc_intent.read().clone()) {
        (Some(Some(Ok(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let calc_busy = calc_intent.read().is_some() && (*got_calc).is_none();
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
    let spec_now = c_spec.read().clone();
    let spec_value_now = spec_now.clone().unwrap_or_default();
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
    let got_o_events = o_events.read();
    let (o_page, o_events_error) = match (*got_o_events).as_ref() {
        Some(Some(Ok(page))) => (Some(page.clone()), None),
        Some(Some(Err(error))) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let o_current = o_page.as_ref().and_then(order_current);
    let o_access = o_page
        .as_ref()
        .map(|page| page.access.clone())
        .unwrap_or_else(|| list_access.clone());
    let reserve_note = order_note(&o_access, "reserve").unwrap_or_default();
    let issue_note = order_note(&o_access, "issue").unwrap_or_default();
    let exec_note = order_note(&o_access, "complete-operation").unwrap_or_default();
    let pass_note = order_note(&o_access, "pass-qc").unwrap_or_default();
    let fail_note = order_note(&o_access, "fail-qc").unwrap_or_default();
    let rework_note = order_note(&o_access, "rework").unwrap_or_default();
    let order_cancel_note = order_note(&o_access, "cancel").unwrap_or_default();
    let scrap_note = order_note(&o_access, "scrap").unwrap_or_default();
    let o_loaded_id = o_order.read().clone();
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
                        && done.journal_id.is_none()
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
    let o_uncertain = o_error.as_ref().is_some_and(retryable);
    let o_s_uncertain = o_s_error.as_ref().is_some_and(retryable);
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
    let x_uncertain = x_error.as_ref().is_some_and(retryable);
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
    let x_receipt_title = x_intent_now
        .as_ref()
        .map(|intent| order_action_label(exec_action(&intent.kind)))
        .unwrap_or("Work order updated");
    let o_track_click = rec_receipt.as_ref().and_then(|done| done.order_id.clone());
    let o_version_now = o_current.as_ref().map(|event| event.version).unwrap_or(0);
    let o_submit_id = o_loaded_id.clone().unwrap_or_default();
    let o_submit_id_cancel = o_submit_id.clone();
    let o_events_waiting = o_loaded_id.is_some() && (*got_o_events).is_none();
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
        let mut e = o_events;
        e.restart();
    });
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Planning scenarios", &holding_slug)}
            section { class: "mfg-card", aria_label: "Planning scenarios",
                h2 { class: "mfg-h2", "Planning scenarios" }
                if let Some(note) = create_note(&list_access, "planning scenarios") {
                    p { class: "mfg-muted", "{note}" }
                }
                if list_access.can_write() {
                div { class: "mfg-actions",
                    button {
                        class: "mfg-btn",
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
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(scenario)) => rsx! {
                            {scenario_detail(scenario)}
                            match view((*got_recs).as_ref()) {
                                View::Wait => rsx! { p { class: "mfg-muted", "Loading recommendations…" } },
                                View::Fail(error) => fail_block(error, retry_recs),
                                View::Ready(page) => rsx! {
                                    for rec in page.items.clone() {
                                        {recommendation_panel(rec, list_access.clone(), rec_reason, rec_intent, rec_key, rec_problem, rec_receipt.clone(), rec_error.clone(), rec_busy, reload_rec, retry_rec_review, rec_restart)}
                                    }
                                    if page.items.is_empty() {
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
                                                    let held = prior.as_ref() == Some(&wanted) && !cancel_key.read().is_empty();
                                                    if !held {
                                                        match mint() {
                                                            Some(fresh) => cancel_key.set(fresh),
                                                            None => {
                                                                cancel_problem.set(Some(NONCE_TEXT.to_owned()));
                                                                return;
                                                            }
                                                        }
                                                    }
                                                    cancel_intent.set(Some(wanted.clone()));
                                                    if held {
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
                        View::Ready(None) => not_found("Planning scenario not found"),
                    }
                }
            }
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
                if o_loaded_id.is_none() {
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
                                            if x_submit_id_reserve.is_empty() || o_version_now < 1 {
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
                                            let wanted = ExecIntent {
                                                id: x_submit_id_reserve.clone(),
                                                version: o_version_now,
                                                reason: x_r_reserve.read().trim().to_owned(),
                                                kind: ExecKind::Reserve { expires_at },
                                            };
                                            if prior.as_ref().is_some_and(|held_intent| held_intent != &wanted) && x_uncertain {
                                                x_problem.set(Some(
                                                    "Retry the submitted change first, or reload progress to start again.".to_owned(),
                                                ));
                                                return;
                                            }
                                            let held = prior.as_ref() == Some(&wanted) && !x_key.read().is_empty();
                                            if !held {
                                                match mint() {
                                                    Some(fresh) => x_key.set(fresh),
                                                    None => {
                                                        x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                }
                                            }
                                            x_intent.set(Some(wanted));
                                            if held {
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
                                        disabled: x_busy,
                                        onclick: move |_| {
                                            if x_submit_id_issue.is_empty() || o_version_now < 1 {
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
                                            x_problem.set(None);
                                            let prior = x_intent.read().clone();
                                            let wanted = ExecIntent {
                                                id: x_submit_id_issue.clone(),
                                                version: o_version_now,
                                                reason: x_r_issue.read().trim().to_owned(),
                                                kind: ExecKind::Issue { allocations },
                                            };
                                            if prior.as_ref().is_some_and(|held_intent| held_intent != &wanted) && x_uncertain {
                                                x_problem.set(Some(
                                                    "Retry the submitted change first, or reload progress to start again.".to_owned(),
                                                ));
                                                return;
                                            }
                                            let held = prior.as_ref() == Some(&wanted) && !x_key.read().is_empty();
                                            if !held {
                                                match mint() {
                                                    Some(fresh) => x_key.set(fresh),
                                                    None => {
                                                        x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                }
                                            }
                                            x_intent.set(Some(wanted));
                                            if held {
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
                                    "Routing operation id"
                                    input {
                                        id: "mfg-order-op-id",
                                        class: "mfg-input",
                                        disabled: x_busy || x_uncertain,
                                        value: "{x_op_id_now}",
                                        oninput: move |event| x_op_id.set(event.value()),
                                    }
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
                                    "Recording operation time at version {current_event.version} keeps the run in progress. Give the routing operation id and the actual minutes. A write role is required."
                                }
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn mfg-btn-ghost",
                                        type: "button",
                                        disabled: x_busy,
                                        onclick: move |_| {
                                            if x_submit_id_complete.is_empty() || o_version_now < 1 {
                                                return;
                                            }
                                            if !reason_ok(&x_r_complete.read()) {
                                                x_problem.set(Some(
                                                    "Give completion evidence of at least 3 characters.".to_owned(),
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
                                            if prior.as_ref().is_some_and(|held_intent| held_intent != &wanted) && x_uncertain {
                                                x_problem.set(Some(
                                                    "Retry the submitted change first, or reload progress to start again.".to_owned(),
                                                ));
                                                return;
                                            }
                                            let held = prior.as_ref() == Some(&wanted) && !x_key.read().is_empty();
                                            if !held {
                                                match mint() {
                                                    Some(fresh) => x_key.set(fresh),
                                                    None => {
                                                        x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                }
                                            }
                                            x_intent.set(Some(wanted));
                                            if held {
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
                                p { class: "mfg-muted",
                                    "Reporting output at version {current_event.version} sends the run to QC. Scrap and costs may be zero; output must be positive. A write role is required."
                                }
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: x_busy,
                                        onclick: move |_| {
                                            if x_submit_id_report.is_empty() || o_version_now < 1 {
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
                                            x_problem.set(None);
                                            let prior = x_intent.read().clone();
                                            let wanted = ExecIntent {
                                                id: x_submit_id_report.clone(),
                                                version: o_version_now,
                                                reason: x_r_report.read().trim().to_owned(),
                                                kind: ExecKind::Report { report },
                                            };
                                            if prior.as_ref().is_some_and(|held_intent| held_intent != &wanted) && x_uncertain {
                                                x_problem.set(Some(
                                                    "Retry the submitted change first, or reload progress to start again.".to_owned(),
                                                ));
                                                return;
                                            }
                                            let held = prior.as_ref() == Some(&wanted) && !x_key.read().is_empty();
                                            if !held {
                                                match mint() {
                                                    Some(fresh) => x_key.set(fresh),
                                                    None => {
                                                        x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                }
                                            }
                                            x_intent.set(Some(wanted));
                                            if held {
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
                                p { class: "mfg-muted",
                                    "Passing QC at version {current_event.version} completes the order and capitalizes the output. Independent review is required: the person who reported output cannot pass it. Lot-tracked output needs its lots listed. Without review access the server refuses and access help is shown here."
                                }
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: x_busy,
                                        onclick: move |_| {
                                            if x_submit_id_pass.is_empty() || o_version_now < 1 {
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
                                            x_problem.set(None);
                                            let prior = x_intent.read().clone();
                                            let wanted = ExecIntent {
                                                id: x_submit_id_pass.clone(),
                                                version: o_version_now,
                                                reason: x_r_pass.read().trim().to_owned(),
                                                kind: ExecKind::PassQc { allocations },
                                            };
                                            if prior.as_ref().is_some_and(|held_intent| held_intent != &wanted) && x_uncertain {
                                                x_problem.set(Some(
                                                    "Retry the submitted change first, or reload progress to start again.".to_owned(),
                                                ));
                                                return;
                                            }
                                            let held = prior.as_ref() == Some(&wanted) && !x_key.read().is_empty();
                                            if !held {
                                                match mint() {
                                                    Some(fresh) => x_key.set(fresh),
                                                    None => {
                                                        x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                }
                                            }
                                            x_intent.set(Some(wanted));
                                            if held {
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
                            if o_access.can_write() {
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
                                p { class: "mfg-muted",
                                    "Failing QC at version {current_event.version} sends the output to rework or scrap. Independent review is required: the person who reported output cannot fail it."
                                }
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn mfg-btn-ghost",
                                        type: "button",
                                        disabled: x_busy,
                                        onclick: move |_| {
                                            if x_submit_id_fail.is_empty() || o_version_now < 1 {
                                                return;
                                            }
                                            if !reason_ok(&x_r_fail.read()) {
                                                x_problem.set(Some(
                                                    "Give a QC fail reason of at least 3 characters.".to_owned(),
                                                ));
                                                return;
                                            }
                                            x_problem.set(None);
                                            let prior = x_intent.read().clone();
                                            let wanted = ExecIntent {
                                                id: x_submit_id_fail.clone(),
                                                version: o_version_now,
                                                reason: x_r_fail.read().trim().to_owned(),
                                                kind: ExecKind::FailQc,
                                            };
                                            if prior.as_ref().is_some_and(|held_intent| held_intent != &wanted) && x_uncertain {
                                                x_problem.set(Some(
                                                    "Retry the submitted change first, or reload progress to start again.".to_owned(),
                                                ));
                                                return;
                                            }
                                            let held = prior.as_ref() == Some(&wanted) && !x_key.read().is_empty();
                                            if !held {
                                                match mint() {
                                                    Some(fresh) => x_key.set(fresh),
                                                    None => {
                                                        x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                }
                                            }
                                            x_intent.set(Some(wanted));
                                            if held {
                                                let mut r = x_done;
                                                r.restart();
                                            }
                                        },
                                        "Fail QC"
                                    }
                                }
                            }
                            }
                            if !o_access.can_write() {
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
                                p { class: "mfg-muted",
                                    "Rework at version {current_event.version} returns QC-failed output to production. A write role is required."
                                }
                                div { class: "mfg-actions",
                                    button {
                                        class: "mfg-btn",
                                        type: "button",
                                        disabled: x_busy,
                                        onclick: move |_| {
                                            if x_submit_id_rework.is_empty() || o_version_now < 1 {
                                                return;
                                            }
                                            if !reason_ok(&x_r_rework.read()) {
                                                x_problem.set(Some(
                                                    "Give a rework reason of at least 3 characters.".to_owned(),
                                                ));
                                                return;
                                            }
                                            x_problem.set(None);
                                            let prior = x_intent.read().clone();
                                            let wanted = ExecIntent {
                                                id: x_submit_id_rework.clone(),
                                                version: o_version_now,
                                                reason: x_r_rework.read().trim().to_owned(),
                                                kind: ExecKind::Rework,
                                            };
                                            if prior.as_ref().is_some_and(|held_intent| held_intent != &wanted) && x_uncertain {
                                                x_problem.set(Some(
                                                    "Retry the submitted change first, or reload progress to start again.".to_owned(),
                                                ));
                                                return;
                                            }
                                            let held = prior.as_ref() == Some(&wanted) && !x_key.read().is_empty();
                                            if !held {
                                                match mint() {
                                                    Some(fresh) => x_key.set(fresh),
                                                    None => {
                                                        x_problem.set(Some(NONCE_TEXT.to_owned()));
                                                        return;
                                                    }
                                                }
                                            }
                                            x_intent.set(Some(wanted));
                                            if held {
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
                                    "Cancelling version {current_event.version}. Only an unissued order (planned or reserved) can be cancelled here."
                                }
                                if let Some(message) = &o_c_problem_now {
                                    p { class: "mfg-error", role: "alert", "{message}" }
                                }
                                if let Some(error) = &o_error {
                                    {fail_block(error, retry_o_cancel)}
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
                                                if o_submit_id_cancel.is_empty() || o_version_now < 1 {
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
                                                if prior
                                                    .as_ref()
                                                    .is_some_and(|held_intent| held_intent != &wanted)
                                                    && o_uncertain
                                                {
                                                    o_c_problem.set(Some(
                                                        "Retry the submitted cancellation first, or reload progress to start again.".to_owned(),
                                                    ));
                                                    return;
                                                }
                                                let held = prior.as_ref() == Some(&wanted) && !o_key.read().is_empty();
                                                if !held {
                                                    match mint() {
                                                        Some(fresh) => o_key.set(fresh),
                                                        None => {
                                                            o_c_problem.set(Some(NONCE_TEXT.to_owned()));
                                                            return;
                                                        }
                                                    }
                                                }
                                                o_intent.set(Some(wanted));
                                                if held {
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
                                                if o_submit_id.is_empty() || o_version_now < 1 {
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
                                                if prior
                                                    .as_ref()
                                                    .is_some_and(|held_intent| held_intent != &wanted)
                                                    && o_s_uncertain
                                                {
                                                    o_s_problem.set(Some(
                                                        "Retry the submitted scrap change first, or reload progress to start again.".to_owned(),
                                                    ));
                                                    return;
                                                }
                                                let held = prior.as_ref() == Some(&wanted) && !o_s_key.read().is_empty();
                                                if !held {
                                                    match mint() {
                                                        Some(fresh) => o_s_key.set(fresh),
                                                        None => {
                                                            o_s_problem.set(Some(NONCE_TEXT.to_owned()));
                                                            return;
                                                        }
                                                    }
                                                }
                                                o_s_intent.set(Some(wanted));
                                                if held {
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
            if form_now {
                button {
                    class: "mfg-scrim",
                    type: "button",
                    aria_label: "Close new planning scenario",
                    onclick: move |_| {
                        form_open.set(false);
                        calc_intent.set(None);
                        calc_problem.set(None);
                    },
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            form_open.set(false);
                            calc_intent.set(None);
                            calc_problem.set(None);
                        }
                    },
                }
                section { class: "mfg-drawer", role: "dialog", aria_modal: "true", aria_label: "New planning scenario",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            form_open.set(false);
                            calc_intent.set(None);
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
                                calc_intent.set(None);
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
                                    value: "{spec_value_now}",
                                    onchange: move |event| {
                                        let chosen = event.value();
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
                            value: "{demand_now}",
                            oninput: move |event| c_demand.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-calc-due",
                        "Due date"
                        input {
                            id: "mfg-calc-due",
                            class: "mfg-input",
                            value: "{due_now}",
                            oninput: move |event| c_due.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-calc-start",
                        "Start date (optional)"
                        input {
                            id: "mfg-calc-start",
                            class: "mfg-input",
                            value: "{start_now}",
                            oninput: move |event| c_start.set(event.value()),
                        }
                    }
                    label { class: "mfg-label", for: "mfg-calc-capacity",
                        "Capacity minutes (optional)"
                        input {
                            id: "mfg-calc-capacity",
                            class: "mfg-input",
                            value: "{capacity_now}",
                            oninput: move |event| c_capacity.set(event.value()),
                        }
                    }
                    if let Some(message) = &calc_problem_now {
                        p { class: "mfg-error", role: "alert", "{message}" }
                    }
                    if let Some(error) = &calc_error {
                        {fail_block(error, retry_calc)}
                    }
                    if let Some(done) = &calc_receipt {
                        div { class: "mfg-done", role: "status",
                            p { class: "mfg-empty-title", "Scenario calculated" }
                            p { class: "mfg-muted",
                                "Scenario {done.id} is {done.status} at version {done.version}. Recommendation {done.recommendation_id} is feasible on {done.feasible_date} with {done.required_minutes} required minutes and {done.shortage_count} shortages."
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
                                match draft_calculate(
                                    &v_warehouse,
                                    &v_spec_id,
                                    v_spec_version,
                                    &v_demand,
                                    &v_due,
                                    &v_start,
                                    &v_capacity,
                                ) {
                                    Ok(draft) => {
                                        let prior = calc_intent.read().clone();
                                        let held = prior.as_ref() == Some(&draft)
                                            && !calc_key.read().is_empty();
                                        if !held {
                                            match mint() {
                                                Some(fresh) => calc_key.set(fresh),
                                                None => {
                                                    calc_problem.set(Some(NONCE_TEXT.to_owned()));
                                                    return;
                                                }
                                            }
                                        }
                                        calc_problem.set(None);
                                        calc_intent.set(Some(draft));
                                        if held {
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_scenario(&want).await
            }
        }
    });
    let access_record = record;
    let access_port = port.clone();
    let access = use_resource(move || {
        let p = access_port.clone();
        async move {
            let _seen = (*access_record.read()).clone();
            p.access().await
        }
    });
    let rec_port = port.clone();
    let rec_want = id.clone();
    let recs = use_resource(move || {
        let p = rec_port.clone();
        let rec_want = rec_want.clone();
        async move {
            if rec_want.is_empty() {
                Ok(RecommendationPage {
                    items: Vec::new(),
                    access: Access::none(),
                })
            } else {
                p.list_scenario_recommendations(&rec_want).await
            }
        }
    });
    let mut rec_reason = use_signal(|| String::new());
    let mut rec_intent = use_signal(|| None::<RecIntent>);
    let mut rec_key = use_signal(|| String::new());
    let mut rec_problem = use_signal(|| None::<String>);
    let rec_review_port = port.clone();
    let rec_done = use_resource(move || {
        let p = rec_review_port.clone();
        async move {
            match rec_intent.read().clone() {
                Some(intent) => {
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
    let cancel_port = port.clone();
    let cancel_done = use_resource(move || {
        let p = cancel_port.clone();
        async move {
            match cancel_intent.read().clone() {
                Some(intent) => {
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
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let mut current = use_signal(|| None::<Scenario>);
    use_effect(move || {
        let next = match (*record.read()).as_ref() {
            Some(Ok(Some(scenario))) => Some(scenario.clone()),
            _ => None,
        };
        current.set(next);
    });
    let got_cancel = cancel_done.read();
    let (cancel_receipt, cancel_error) =
        match ((*got_cancel).as_ref(), cancel_intent.read().clone()) {
            (Some(Some(Ok(done))), Some(_)) => (Some(done.clone()), None),
            (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let cancel_busy = cancel_intent.read().is_some() && (*got_cancel).is_none();
    let cancel_reason_now = cancel_reason.read().clone();
    let cancel_problem_now = cancel_problem.read().clone();
    let retry_cancel = Callback::new(move |_: ()| {
        cancel_problem.set(None);
        let mut r = cancel_done;
        r.restart();
        let mut d = record;
        d.restart();
    });
    let got_recs = recs.read();
    let got_rec_done = rec_done.read();
    let (rec_receipt, rec_error) = match ((*got_rec_done).as_ref(), rec_intent.read().clone()) {
        (Some(Some(Ok(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Some(Err(error))), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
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
    rsx! {
        div { class: "mfg-root",
            style { "{CSS}" }
            {head("Planning scenario", &holding_slug)}
            section { class: "mfg-card", aria_label: "Planning scenario record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "mfg-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(scenario)) => rsx! {
                        {scenario_detail(scenario)}
                        match view((*got_recs).as_ref()) {
                            View::Wait => rsx! { p { class: "mfg-muted", "Loading recommendations…" } },
                            View::Fail(error) => fail_block(error, retry_recs),
                            View::Ready(page) => rsx! {
                                for rec in page.items.clone() {
                                    {recommendation_panel(rec, access_now.clone(), rec_reason, rec_intent, rec_key, rec_problem, rec_receipt.clone(), rec_error.clone(), rec_busy, reload_rec, retry_rec_review, rec_restart)}
                                }
                                if page.items.is_empty() {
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
                                                let held = prior.as_ref() == Some(&wanted) && !cancel_key.read().is_empty();
                                                if !held {
                                                    match mint() {
                                                        Some(fresh) => cancel_key.set(fresh),
                                                        None => {
                                                            cancel_problem.set(Some(NONCE_TEXT.to_owned()));
                                                            return;
                                                        }
                                                    }
                                                }
                                                cancel_intent.set(Some(wanted.clone()));
                                                if held {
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
                    View::Ready(None) => not_found("Planning scenario not found"),
                }
            }
        }
    }
}
