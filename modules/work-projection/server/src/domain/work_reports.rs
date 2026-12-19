//! Pure Work Projection report assembly.
//!
//! Mirrors `domain/work-reports.ts` (`reportQuery`) and
//! `application/work-reports.ts` (`readWorkReports`, `workReportCsv`):
//! query validation, Bangkok period bounds, candidate filtering, row
//! shaping, audit merging and CSV rendering. The caller supplies
//! already-authorized candidate, flow, people, node and audit facts plus
//! the native projection totals/page through the HTTP backend; this
//! module opens no transaction and grants nothing.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Retained `reportQuery` defaults and bounds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReportQuery {
    pub from: Option<String>,
    pub to: Option<String>,
    pub kind: String,
    pub status: String,
    pub branch: String,
    pub department: String,
    pub requester: String,
    pub owner: String,
    pub page: i64,
    pub mode: String,
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Strict `YYYY-MM-DD` calendar date (Zod `z.iso.date()` shape).
pub fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| value[range].chars().all(|c| c.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(-1);
    let month: i64 = value[5..7].parse().unwrap_or(0);
    let day: i64 = value[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

fn type_enum_invalid() -> BusinessError {
    invalid("Invalid enum value. Expected 'all' | 'expense' | 'leave' | 'purchase' | 'service'.")
}

fn mode_enum_invalid() -> BusinessError {
    invalid("Invalid enum value. Expected 'period' | 'open' | 'drafts'.")
}

/// Parses the retained `reportQuery` from decoded query pairs. Later
/// duplicates win, mirroring `Object.fromEntries(query)`; unknown keys
/// are stripped. Missing keys take the Zod defaults.
pub fn parse_report_query(pairs: &[(String, String)]) -> Result<ReportQuery, BusinessError> {
    let mut raw: BTreeMap<&str, &str> = Default::default();
    for (key, value) in pairs {
        raw.insert(key.as_str(), value.as_str());
    }
    let get = |key: &str| raw.get(key).copied();
    let bounded = |key: &str, max: usize| -> Result<String, BusinessError> {
        let value = get(key).unwrap_or("");
        if js_len(value) > max {
            return Err(invalid("String is too long."));
        }
        Ok(value.to_owned())
    };
    let date = |key: &str| -> Result<Option<String>, BusinessError> {
        match get(key) {
            None => Ok(None),
            Some(value) if valid_iso_date(value) => Ok(Some(value.to_owned())),
            Some(_) => Err(invalid("Invalid date string.")),
        }
    };
    let kind = get("type").unwrap_or("all");
    if !["all", "expense", "leave", "purchase", "service"].contains(&kind) {
        return Err(type_enum_invalid());
    }
    let mode = get("mode").unwrap_or("period");
    if !["period", "open", "drafts"].contains(&mode) {
        return Err(mode_enum_invalid());
    }
    let page = match get("page") {
        None => 1,
        Some(raw_page) => {
            let parsed = js_number(raw_page);
            match parsed {
                Some(number) if number.fract() == 0.0 && number >= 1.0 => number as i64,
                _ => {
                    return Err(invalid(
                        "Number must be greater than or equal to 1",
                    ));
                }
            }
        }
    };
    Ok(ReportQuery {
        from: date("from")?,
        to: date("to")?,
        kind: kind.to_owned(),
        status: bounded("status", 80)?,
        branch: bounded("branch", 180)?,
        department: bounded("department", 180)?,
        requester: bounded("requester", 180)?,
        owner: bounded("owner", 180)?,
        page,
        mode: mode.to_owned(),
    })
}

/// JS `Number(string)` for the scalar page parameter.
fn js_number(value: &str) -> Option<f64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Some(0.0);
    }
    trimmed.parse::<f64>().ok()
}

/// Days since the Unix epoch for a civil date (Hinnant's algorithm).
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Civil date for days since the Unix epoch.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn format_date(year: i64, month: i64, day: i64) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// Retained Bangkok `today` for an epoch-millis instant (+07:00).
pub fn bangkok_today(now: i64) -> String {
    let local = now + 7 * 3_600_000;
    let (year, month, day) = civil_from_days(local.div_euclid(86_400_000));
    format_date(year, month, day)
}

fn date_days(date: &str) -> i64 {
    let year: i64 = date[0..4].parse().unwrap_or(1970);
    let month: i64 = date[5..7].parse().unwrap_or(1);
    let day: i64 = date[8..10].parse().unwrap_or(1);
    days_from_civil(year, month, day)
}

/// `Date.parse(date + "T00:00:00+07:00")` epoch millis.
pub fn day_start_millis(date: &str) -> i64 {
    date_days(date) * 86_400_000 - 7 * 3_600_000
}

/// `Date.parse(date + "T23:59:59.999+07:00")` epoch millis.
pub fn day_end_millis(date: &str) -> i64 {
    day_start_millis(date) + 86_399_999
}

/// Resolved report period: defaults from Bangkok today, the
/// `REPORT_DATES` fence, and start/end epoch bounds.
pub fn resolve_period(query: &ReportQuery, now: i64) -> Result<(String, String, i64, i64), BusinessError> {
    let today = bangkok_today(now);
    let from = query
        .from
        .clone()
        .unwrap_or_else(|| format!("{}-01", &today[0..7]));
    let to = query.to.clone().unwrap_or(today);
    if from > to {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "REPORT_DATES",
            "End date must be after start date.",
        ));
    }
    Ok((from.clone(), to.clone(), day_start_millis(&from), day_end_millis(&to)))
}

/// `decimalToMinor(value)` at scale 2; `None` mirrors the retained throw.
pub fn decimal_to_minor(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    let (sign, rest) = match trimmed.strip_prefix('-') {
        Some(rest) => (-1i64, rest),
        None => (1i64, trimmed),
    };
    let (whole, fraction) = match rest.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (rest, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    if fraction.chars().count() > 2 && fraction[2..].bytes().any(|b| b != b'0') {
        return None;
    }
    let padded = format!("{fraction:0<2}");
    let minor: i64 = whole.parse::<i64>().ok()?.checked_mul(100)?;
    let cents: i64 = padded[..2].parse::<i64>().ok()?;
    minor.checked_add(cents).map(|value| sign * value)
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn js_number_or_null(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Number(number)) => {
            if let Some(int) = number.as_i64() {
                json!(int)
            } else if let Some(uint) = number.as_u64() {
                json!(uint)
            } else {
                number.as_f64().map_or(Value::Null, |value| json!(value))
            }
        }
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map(|int| json!(int))
            .unwrap_or_else(|_| Value::Null),
        _ => Value::Null,
    }
}

/// Candidate filter before the access/flow reads, exactly as retained:
/// type, status, branch, department and requester equality (empty query
/// fields match everything).
pub fn candidate_passes(query: &ReportQuery, candidate: &Value) -> bool {
    !(query.kind != "all" && text(candidate, "type") != Some(&query.kind))
        && !(!query.status.is_empty() && text(candidate, "status") != Some(&query.status))
        && !(!query.branch.is_empty() && text(candidate, "branch") != Some(&query.branch))
        && !(!query.department.is_empty()
            && text(candidate, "department") != Some(&query.department))
        && !(!query.requester.is_empty()
            && text(candidate, "requester") != Some(&query.requester))
}

fn name_map(rows: &[Value], id_key: &str, name_key: &str) -> BTreeMap<String, String> {
    rows.iter()
        .filter_map(|row| {
            Some((
                text(row, id_key)?.to_owned(),
                text(row, name_key)?.to_owned(),
            ))
        })
        .collect()
}

/// Builds one report row from an authorized candidate and its flow view.
/// `approval_json`/`items_json` never leave the server.
pub fn build_row(
    candidate: &Value,
    flow: &Value,
    names: &BTreeMap<String, String>,
    node_names: &BTreeMap<String, String>,
    now: i64,
) -> Result<Value, BusinessError> {
    let draft = text(candidate, "status") == Some("draft");
    let current = flow.get("current").filter(|value| !value.is_null());
    let owner_primary = current.and_then(|value| value.get("primary"));
    let open = current.is_some() && !draft;
    let submitted_at = candidate.get("submitted_at");
    let submitted: Option<i64> = match submitted_at {
        Some(Value::Number(number)) => number.as_i64().or_else(|| number.as_f64().map(|v| v as i64)),
        _ => None,
    };
    let approval_raw = text(candidate, "approval_json").unwrap_or("{}");
    let approval: Value = if approval_raw.is_empty() {
        json!({})
    } else {
        serde_json::from_str(approval_raw).map_err(|_| invalid("Invalid approval snapshot."))?
    };
    let estimate: Value = if text(candidate, "type") == Some("purchase") {
        let items_raw = text(candidate, "items_json").unwrap_or("[]");
        let items: Value = serde_json::from_str(items_raw)
            .map_err(|_| invalid("Invalid request items."))?;
        let mut total: i64 = 0;
        if let Some(entries) = items.as_array() {
            for entry in entries {
                if let Some(cost) = text(entry, "estimatedCost") {
                    total += decimal_to_minor(cost)
                        .ok_or_else(|| invalid("Money must be a decimal string."))?;
                }
            }
        }
        json!(total)
    } else {
        Value::Null
    };
    let saved_route: Vec<Value> = approval
        .get("route")
        .and_then(|route| route.get("steps"))
        .and_then(Value::as_array)
        .map(|steps| {
            steps
                .iter()
                .map(|step| {
                    let person = step
                        .get("userId")
                        .and_then(Value::as_str)
                        .and_then(|id| names.get(id))
                        .cloned()
                        .unwrap_or_else(|| "Recorded reviewer".to_owned());
                    json!({
                        "person": person,
                        "step": step.get("stage").filter(|v| !v.is_null()).cloned().unwrap_or_else(|| json!("Approval")),
                        "policy": step.get("snapshot").filter(|v| !v.is_null()).cloned().unwrap_or(Value::Null),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let audit: Vec<Value> = flow
        .get("history")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    json!({
                        "source": "flow",
                        "action": entry.get("action").cloned().unwrap_or(Value::Null),
                        "actor": entry.get("actorName").cloned().unwrap_or(Value::Null),
                        "at": entry.get("at").cloned().unwrap_or(Value::Null),
                        "reason": entry.get("reason").cloned().unwrap_or(Value::Null),
                        "step": entry.get("step").cloned().unwrap_or(Value::Null),
                        "cycle": Value::Null,
                        "policy": Value::Null,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let kind = text(candidate, "kind").unwrap_or_default();
    let id = text(candidate, "id").unwrap_or_default();
    let href = if kind == "expense" {
        format!("expenses/{id}")
    } else if kind == "leave" {
        format!("tasks/people_payroll/{id}?from=leave")
    } else {
        format!("requests/{id}")
    };
    let mut row = candidate.as_object().cloned().unwrap_or_default();
    row.remove("approval_json");
    row.remove("items_json");
    row.insert("estimate".to_owned(), estimate);
    row.insert("savedRequestRoute".to_owned(), Value::Array(saved_route));
    row.insert("stageEnteredAt".to_owned(), Value::Null);
    row.insert("stageWaitDays".to_owned(), Value::Null);
    row.insert("completionDays".to_owned(), Value::Null);
    row.insert(
        "amount".to_owned(),
        js_number_or_null(candidate.get("amount")),
    );
    row.insert(
        "units".to_owned(),
        js_number_or_null(candidate.get("units")),
    );
    row.insert(
        "requesterName".to_owned(),
        json!(names
            .get(text(candidate, "requester").unwrap_or_default())
            .cloned()
            .unwrap_or_else(|| "Company member".to_owned())),
    );
    row.insert(
        "branchName".to_owned(),
        json!(node_names
            .get(text(candidate, "branch").unwrap_or_default())
            .cloned()
            .unwrap_or_else(|| "Company".to_owned())),
    );
    row.insert(
        "departmentName".to_owned(),
        json!(node_names
            .get(text(candidate, "department").unwrap_or_default())
            .cloned()
            .unwrap_or_else(|| "—".to_owned())),
    );
    row.insert(
        "ownerId".to_owned(),
        owner_primary
            .and_then(|primary| primary.get("userId"))
            .filter(|value| !value.is_null())
            .cloned()
            .unwrap_or(Value::Null),
    );
    row.insert(
        "owner".to_owned(),
        json!(owner_primary
            .and_then(|primary| primary.get("name"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| {
                current
                    .and_then(|value| value.get("teamName"))
                    .and_then(Value::as_str)
                    .unwrap_or("—")
                    .to_owned()
            })),
    );
    row.insert(
        "stage".to_owned(),
        json!(current
            .and_then(|value| value.get("action"))
            .and_then(Value::as_str)
            .unwrap_or("Complete")),
    );
    row.insert(
        "blocker".to_owned(),
        flow.get("blocker").filter(|v| !v.is_null()).cloned().unwrap_or(Value::Null),
    );
    row.insert("audit".to_owned(), Value::Array(audit));
    row.insert(
        "submittedAt".to_owned(),
        submitted.map_or(Value::Null, |value| json!(value)),
    );
    let age_days = match submitted {
        Some(value) if value != 0 && open => {
            json!((now - value).div_euclid(86_400_000))
        }
        _ => Value::Null,
    };
    row.insert("ageDays".to_owned(), age_days);
    row.insert("open".to_owned(), Value::Bool(open));
    row.insert("draft".to_owned(), Value::Bool(draft));
    row.insert("href".to_owned(), json!(href));
    Ok(Value::Object(row))
}

/// People/node lookup maps for row shaping.
pub fn lookup_maps(
    people: &[Value],
    nodes: &[Value],
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    (
        name_map(people, "user_id", "legal_name"),
        name_map(nodes, "id", "display_name"),
    )
}

const TRANSITION_ACTIONS: [&str; 19] = [
    "submit", "approve", "reject", "return", "start", "resolve", "reopen", "confirm", "close",
    "request-info", "reply", "fulfill", "post", "reimburse", "prepare", "accounting-prepare",
    "accounts-approve", "gl-post", "assign",
];
const COMPLETION_ACTIONS: [&str; 5] = ["confirm", "close", "reimburse", "settle", "complete"];

/// Merges domain decisions/events into each row audit trail (sorted by
/// `at`), then derives stage entry/wait and completion ages.
pub fn merge_audit(rows: &mut [Value], decisions: &[Value], events: &[Value], names: &BTreeMap<String, String>, now: i64) {
    for row in rows.iter_mut() {
        let id = text(row, "id").unwrap_or_default().to_owned();
        let mut audit: Vec<Value> = row
            .get("audit")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for decision in decisions.iter().filter(|entry| text(entry, "record_id") == Some(&id)) {
            audit.push(json!({
                "source": "domain",
                "action": decision.get("action").cloned().unwrap_or(Value::Null),
                "actor": names.get(text(decision, "actor").unwrap_or_default()).cloned().unwrap_or_else(|| "Recorded actor".to_owned()),
                "at": decision.get("at").cloned().unwrap_or(Value::Null),
                "reason": decision.get("reason").cloned().unwrap_or(Value::Null),
                "step": decision.get("step").cloned().unwrap_or(Value::Null),
                "cycle": decision.get("cycle").cloned().unwrap_or(Value::Null),
                "policy": decision.get("policy").filter(|v| !v.is_null()).cloned().unwrap_or(Value::Null),
            }));
        }
        for event in events.iter().filter(|entry| text(entry, "record_id") == Some(&id)) {
            audit.push(json!({
                "source": "domain",
                "action": event.get("action").cloned().unwrap_or(Value::Null),
                "actor": names.get(text(event, "actor").unwrap_or_default()).cloned().unwrap_or_else(|| "Recorded actor".to_owned()),
                "at": event.get("at").cloned().unwrap_or(Value::Null),
                "reason": event.get("reason").cloned().unwrap_or(Value::Null),
                "step": "",
                "cycle": Value::Null,
                "policy": Value::Null,
            }));
        }
        audit.sort_by_key(|entry| entry.get("at").and_then(Value::as_i64).unwrap_or_default());
        let transition = audit.iter().rev().find(|entry| {
            let action = entry.get("action").and_then(Value::as_str).unwrap_or_default();
            if action == "assign" {
                entry.get("source").and_then(Value::as_str) == Some("domain")
            } else {
                TRANSITION_ACTIONS.contains(&action)
            }
        });
        let open = row.get("open") == Some(&Value::Bool(true));
        let draft = row.get("draft") == Some(&Value::Bool(true));
        let submitted = row.get("submittedAt").and_then(Value::as_i64);
        let mut object = row.as_object().cloned().unwrap_or_default();
        object.insert("audit".to_owned(), Value::Array(audit.clone()));
        object.insert(
            "stageEnteredAt".to_owned(),
            transition
                .and_then(|entry| entry.get("at"))
                .cloned()
                .unwrap_or(Value::Null),
        );
        let stage_wait = match (open, transition) {
            (true, Some(entry)) => entry
                .get("at")
                .and_then(Value::as_i64)
                .map(|at| json!((now - at).div_euclid(86_400_000)))
                .unwrap_or(Value::Null),
            _ => Value::Null,
        };
        object.insert("stageWaitDays".to_owned(), stage_wait);
        let completion = audit.iter().rev().find(|entry| {
            COMPLETION_ACTIONS
                .contains(&entry.get("action").and_then(Value::as_str).unwrap_or_default())
        });
        let completion_days = match (open, draft, submitted, completion) {
            (false, false, Some(value), Some(entry)) if value != 0 => entry
                .get("at")
                .and_then(Value::as_i64)
                .map(|at| {
                    let days = ((at - value) as f64) / 86_400_000.0;
                    let days = if days > 0.0 { days } else { 0.0 };
                    if days.fract() == 0.0 {
                        json!(days as i64)
                    } else {
                        json!(days)
                    }
                })
                .unwrap_or(Value::Null),
            _ => Value::Null,
        };
        object.insert("completionDays".to_owned(), completion_days);
        *row = Value::Object(object);
    }
}

/// Deduped filter options in first-seen order.
pub fn report_options(rows: &[Value]) -> Value {
    let dedup = |key: &str, name_key: &str| -> Vec<Value> {
        let mut seen: Vec<String> = Vec::new();
        let mut out = Vec::new();
        for row in rows {
            let Some(id) = text(row, key).filter(|value| !value.is_empty()) else {
                continue;
            };
            if seen.iter().any(|value| value == id) {
                continue;
            }
            seen.push(id.to_owned());
            out.push(json!({
                "id": id,
                "name": text(row, name_key).unwrap_or_default(),
            }));
        }
        out
    };
    let mut statuses: Vec<Value> = Vec::new();
    for row in rows {
        if let Some(status) = text(row, "status") {
            let value = json!(status);
            if !statuses.iter().any(|seen| seen == &value) {
                statuses.push(value);
            }
        }
    }
    json!({
        "branches": dedup("branch", "branchName"),
        "departments": dedup("department", "departmentName"),
        "requesters": dedup("requester", "requesterName"),
        "owners": dedup("ownerId", "owner"),
        "statuses": statuses,
    })
}

/// Filtered saved routes for the current page rows.
pub fn page_routes(page_ids: &[String], saved_routes: &[Value]) -> Vec<Value> {
    saved_routes
        .iter()
        .filter(|route| {
            text(route, "record_id").is_some_and(|id| page_ids.iter().any(|page| page == id))
        })
        .cloned()
        .collect()
}

/// UTC ISO string for epoch millis (`Date.toISOString()` shape).
pub fn iso_string(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
    let rest = millis.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        (rest / 60_000) % 60,
        (rest / 1_000) % 60,
        rest % 1_000
    )
}

fn audit_json(audit: &Value) -> String {
    let Some(entries) = audit.as_array() else {
        return "[]".to_owned();
    };
    let scalar = |value: &Value| -> String {
        match value {
            Value::Null => "null".to_owned(),
            other => serde_json::to_string(other).unwrap_or_else(|_| "null".into()),
        }
    };
    let parts: Vec<String> = entries
        .iter()
        .map(|entry| {
            format!(
                "{{\"source\":{},\"action\":{},\"actor\":{},\"at\":{},\"reason\":{},\"step\":{},\"cycle\":{},\"policy\":{}}}",
                scalar(&entry.get("source").cloned().unwrap_or(Value::Null)),
                scalar(&entry.get("action").cloned().unwrap_or(Value::Null)),
                scalar(&entry.get("actor").cloned().unwrap_or(Value::Null)),
                scalar(&entry.get("at").cloned().unwrap_or(Value::Null)),
                scalar(&entry.get("reason").cloned().unwrap_or(Value::Null)),
                scalar(&entry.get("step").cloned().unwrap_or(Value::Null)),
                scalar(&entry.get("cycle").cloned().unwrap_or(Value::Null)),
                scalar(&entry.get("policy").cloned().unwrap_or(Value::Null)),
            )
        })
        .collect();
    format!("[{}]", parts.join(","))
}

fn csv_cell(value: &str) -> String {
    let mut text = value.to_owned();
    if text
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '@' | '-' | '\t' | '\r'))
    {
        text = format!("'{text}");
    }
    format!("\"{}\"", text.replace('"', "\"\""))
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => {
            if let Value::Bool(flag) = value {
                flag.to_string()
            } else if let Value::Number(number) = value {
                number.to_string()
            } else {
                String::new()
            }
        }
        Value::String(text) => text.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// `workReportCsv`: BOM, header row, CRLF joins, quoted cells with the
/// retained formula-prefix guard. Audit trails serialize in retained
/// key order.
pub fn work_report_csv(rows: &[Value]) -> String {
    let header = [
        "Type", "ID", "Title", "Status", "Current step", "Requester", "Branch", "Department",
        "Owner", "Submitted at", "Age days", "Currency", "Amount minor", "Leave units", "Blocker",
        "Recorded audit",
    ];
    let mut lines: Vec<String> = vec![header.iter().map(|cell| csv_cell(cell)).collect::<Vec<_>>().join(",")];
    for row in rows {
        let submitted = match row.get("submittedAt").and_then(Value::as_i64) {
            Some(value) if value != 0 => iso_string(value),
            _ => String::new(),
        };
        let cells = [
            js_string(&row.get("type").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("id").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("title").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("status").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("stage").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("requesterName").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("branchName").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("departmentName").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("owner").cloned().unwrap_or(Value::Null)),
            submitted,
            js_string(&row.get("ageDays").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("currency").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("amount").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("units").cloned().unwrap_or(Value::Null)),
            js_string(&row.get("blocker").cloned().unwrap_or(Value::Null)),
            audit_json(&row.get("audit").cloned().unwrap_or(Value::Null)),
        ];
        lines.push(cells.iter().map(|cell| csv_cell(cell)).collect::<Vec<_>>().join(","));
    }
    format!("\u{feff}{}", lines.join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(values: &[(&str, &str)]) -> Vec<(String, String)> {
        values
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn query_defaults_and_validation() {
        let query = parse_report_query(&pairs(&[])).unwrap();
        assert_eq!(query.kind, "all");
        assert_eq!(query.page, 1);
        assert_eq!(query.mode, "period");
        assert_eq!(query.status, "");
        assert!(parse_report_query(&pairs(&[("type", "bogus")])).is_err());
        assert!(parse_report_query(&pairs(&[("mode", "bogus")])).is_err());
        assert!(parse_report_query(&pairs(&[("page", "0")])).is_err());
        assert!(parse_report_query(&pairs(&[("page", "1.5")])).is_err());
        assert!(parse_report_query(&pairs(&[("from", "2026-02-30")])).is_err());
        assert!(parse_report_query(&pairs(&[("from", "2026-2-01")])).is_err());
        let owned = "x".repeat(81);
        assert!(parse_report_query(&pairs(&[("status", &owned)])).is_err());
        let query = parse_report_query(&pairs(&[("page", "3"), ("unknown", "kept-out")])).unwrap();
        assert_eq!(query.page, 3);
    }

    #[test]
    fn bangkok_period_bounds() {
        // 2026-01-15T17:30Z is already 2026-01-16 in Bangkok (+07).
        assert_eq!(bangkok_today(1_768_497_000_000), "2026-01-16");
        assert_eq!(day_start_millis("1970-01-01"), -25_200_000);
        assert_eq!(day_end_millis("1970-01-01"), 61_199_999);
        let query = parse_report_query(&pairs(&[])).unwrap();
        let (from, to, start, end) = resolve_period(&query, 0).unwrap();
        assert_eq!(from, "1970-01-01");
        assert_eq!(to, "1970-01-01");
        assert_eq!(end - start, 86_399_999);
        let reversed = parse_report_query(&pairs(&[("from", "2026-02-01"), ("to", "2026-01-01")])).unwrap();
        assert_eq!(resolve_period(&reversed, 0).unwrap_err().code, "REPORT_DATES");
    }

    #[test]
    fn decimal_minor_matches_the_retained_scale() {
        assert_eq!(decimal_to_minor("12.3"), Some(1230));
        assert_eq!(decimal_to_minor("-0.05"), Some(-5));
        assert_eq!(decimal_to_minor("10"), Some(1000));
        assert_eq!(decimal_to_minor("1.005"), None);
        assert_eq!(decimal_to_minor("abc"), None);
        assert_eq!(decimal_to_minor(" 7.50 "), Some(750));
    }

    fn candidate() -> Value {
        json!({
            "id": "r1", "kind": "request", "type": "purchase", "title": "Chairs",
            "status": "pending", "requester": "u1", "branch": "b1", "department": null,
            "currency": "THB", "amount": null, "units": null,
            "submitted_at": 86_400_000, "created_at": 0, "updated_at": 0,
            "approval_json": "{\"route\":{\"steps\":[{\"userId\":\"u2\",\"stage\":\"mgr\"}]}}",
            "items_json": "[{\"estimatedCost\":\"10.50\"},{\"estimatedCost\":\"2.50\"},{}]",
        })
    }

    fn flow() -> Value {
        json!({
            "current": {"primary": {"userId": "u2", "name": "Boss"}, "teamName": "Team", "action": "Review"},
            "blocker": null,
            "history": [{"action": "submit", "actorName": "Req", "at": 90_000_000, "reason": "", "step": "Submit"}],
        })
    }

    #[test]
    fn row_shaping_estimates_routes_and_hrefs() {
        let people = vec![json!({"user_id": "u1", "legal_name": "Requester One"}), json!({"user_id": "u2", "legal_name": "Boss Two"})];
        let nodes = vec![json!({"id": "b1", "display_name": "HQ"})];
        let (names, node_names) = lookup_maps(&people, &nodes);
        let row = build_row(&candidate(), &flow(), &names, &node_names, 172_800_000).unwrap();
        assert_eq!(row["estimate"], 1300);
        assert_eq!(row["savedRequestRoute"][0]["person"], "Boss Two");
        assert_eq!(row["requesterName"], "Requester One");
        assert_eq!(row["branchName"], "HQ");
        assert_eq!(row["owner"], "Boss");
        assert_eq!(row["stage"], "Review");
        assert_eq!(row["href"], "requests/r1");
        assert_eq!(row["ageDays"], 1);
        assert_eq!(row["submittedAt"], 86_400_000);
        assert!(row.get("approval_json").is_none());
        let mut expense = candidate();
        expense["kind"] = json!("expense");
        expense["type"] = json!("expense");
        let row = build_row(&expense, &flow(), &names, &node_names, 0).unwrap();
        assert_eq!(row["href"], "expenses/r1");
        assert_eq!(row["estimate"], Value::Null);
    }

    #[test]
    fn audit_merge_derives_stage_and_completion_ages() {
        let (names, node_names) = lookup_maps(&[], &[]);
        let mut row = build_row(&candidate(), &flow(), &names, &node_names, 172_800_000).unwrap();
        let decisions = vec![json!({
            "record_id": "r1", "id": "d1", "action": "confirm", "actor": "u9",
            "at": 172_800_000, "reason": "done", "step": "Close", "cycle": 1, "policy": null,
        })];
        merge_audit(std::slice::from_mut(&mut row), &decisions, &[], &names, 172_800_000);
        assert_eq!(row["audit"].as_array().unwrap().len(), 2);
        assert_eq!(row["stageEnteredAt"], 172_800_000);
        assert_eq!(row["stageWaitDays"], 0);
        let mut closed = build_row(&candidate(), &json!({"current": null, "blocker": null, "history": []}), &names, &node_names, 172_800_000).unwrap();
        merge_audit(std::slice::from_mut(&mut closed), &decisions, &[], &names, 172_800_000);
        assert_eq!(closed["completionDays"], 1);
    }

    #[test]
    fn options_dedup_in_first_seen_order() {
        let options = report_options(&[
            json!({"branch": "b1", "branchName": "HQ", "department": null, "requester": "u1", "requesterName": "One", "ownerId": "o1", "owner": "Boss", "status": "pending"}),
            json!({"branch": "b1", "branchName": "HQ", "department": "d1", "departmentName": "Ops", "requester": "u1", "requesterName": "One", "ownerId": null, "owner": "—", "status": "done"}),
        ]);
        assert_eq!(options["branches"].as_array().unwrap().len(), 1);
        assert_eq!(options["departments"][0]["id"], "d1");
        assert_eq!(options["statuses"], json!(["pending", "done"]));
    }

    #[test]
    fn csv_quotes_guards_and_orders_audit_keys() {
        let rows = vec![json!({
            "type": "expense", "id": "e1", "title": "=SUM(A1)", "status": "open",
            "stage": "Review", "requesterName": "One", "branchName": "HQ",
            "departmentName": "Ops", "owner": "Boss", "submittedAt": 0,
            "ageDays": null, "currency": "THB", "amount": 100, "units": null,
            "blocker": null,
            "audit": [{"source": "flow", "action": "submit", "actor": "One", "at": 0, "reason": "", "step": "Submit", "cycle": null, "policy": null}],
        })];
        let csv = work_report_csv(&rows);
        assert!(csv.starts_with('\u{feff}'));
        let lines: Vec<&str> = csv.split("\r\n").collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[1].contains("\"'=SUM(A1)\""), "{csv}");
        assert!(lines[1].contains(
            "\"[{\"\"source\"\":\"\"flow\"\",\"\"action\"\":\"\"submit\"\""
        ), "{csv}");
        assert_eq!(iso_string(0), "1970-01-01T00:00:00.000Z");
    }
}
