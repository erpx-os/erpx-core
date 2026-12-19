//! sqlx execution for the native Planning lane-36 scoped workspace reads.
//!
//! Every statement below is owner-authored and fixed by the closed read kind;
//! every value is bound. Only Planning-owned relations are read and the
//! Company predicate is mandatory, so a caller can never widen scope or inject
//! SQL. The TypeScript tails these statements replace are deleted.

use super::application::{LanePlanRequest, LaneRead, LaneReadFuture, MAX_PLAN_ROWS};
use super::domain::{
    CalendarListItem, ComparisonRow, ExecutiveMetricRow, ExecutiveRow, LaneData, LaneScope,
    RecommendationListItem, ResourceListItem, ScenarioListItem, ScenarioRow,
    ScopedRecommendationRow, is_row_kind,
};
use crate::public::read_source::exec_metric_sql;
use crate::public::read_source::executive as registered_executive;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, to_value};
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::{Arguments, Column, Row, TypeInfo, ValueRef};
use std::sync::LazyLock;

/// Scoped recommendations: parent scenario owns the Company/branch identity.
pub const RECOMMENDATIONS_SQL: &str = "SELECT r.id,r.scenario_id,r.scenario_version,r.recommended_quantity_milli,r.required_minutes,r.feasible_date,r.status,r.created_by,r.reviewed_by,r.version,r.created_at,r.updated_at,s.company_id,s.branch_id FROM planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id WHERE s.company_id=$1 AND ($2::text IS NULL OR s.branch_id=$3) ORDER BY r.updated_at DESC";

/// Scenario scoped list. The registered `command-sources.scenarios` statement
/// keeps its exact projection/FROM text; only the bind markers change to the
/// native driver's positional form. The Manufacturing specification join stays
/// inlined until that owner exposes a native subquery.
pub const SCENARIOS_SQL: &str = "SELECT p.*,s.name specification_name FROM planning_scenarios p JOIN manufacturing_specifications s ON s.id=p.specification_id WHERE p.company_id=$1 AND ($2::text IS NULL OR p.branch_id=$3) ORDER BY p.updated_at DESC";

/// Resource scoped list. The registered `command-sources.resources`
/// statement keeps its exact projection/FROM text; only the bind markers
/// change to the native driver's positional form.
pub const RESOURCES_SQL: &str = "SELECT * FROM production_resources WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$3) ORDER BY name";

/// Calendar scoped list. The registered `command-sources.calendar`
/// statement keeps its exact projection/FROM text in positional form.
pub const CALENDAR_SQL: &str = "SELECT c.* FROM production_resource_calendar c JOIN production_resources r ON r.id=c.resource_id WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) ORDER BY c.work_date DESC LIMIT 500";

/// Single scenario row bounded by id, Company and optional branch scope.
pub const SCENARIO_SQL: &str = "SELECT id,company_id,branch_id,warehouse_id,specification_id,specification_version,demand_quantity_milli,due_date,capacity_minutes,shortages_json,status,created_by,version,created_at,updated_at,context_json FROM planning_scenarios WHERE id=$1 AND company_id=$2 AND ($3::text IS NULL OR branch_id=$4) LIMIT 1";

/// Single scoped recommendation row. Parent scenario owns the Company/branch.
pub const SCOPED_RECOMMENDATION_SQL: &str = "SELECT r.id,r.scenario_id,r.scenario_version,r.recommended_quantity_milli,r.required_minutes,r.feasible_date,r.status,r.created_by,r.reviewed_by,r.version,r.created_at,r.updated_at,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.context_json,s.created_by AS scenario_created_by FROM planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id WHERE r.id=$1 AND s.company_id=$2 AND ($3::text IS NULL OR s.branch_id=$4) LIMIT 1";

/// Single comparison row: same output, branch and specification.
pub const COMPARISON_SQL: &str = "SELECT s.id,s.version,s.shortages_json,r.required_minutes,r.feasible_date FROM planning_scenarios s JOIN planning_recommendations r ON r.scenario_id=s.id WHERE s.id=$1 AND s.company_id=$2 AND s.branch_id=$3 AND s.specification_id=$4 LIMIT 1";

/// Rebind the registry's `?` markers to the native driver's positional form.
/// The `?` inside the retained jsonpath literal is quoted and must stay intact.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut quote: Option<char> = None;
    let mut index = 0usize;
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(open) = quote {
            out.push(ch);
            if ch == open {
                if chars.peek() == Some(&open) {
                    out.push(chars.next().unwrap());
                } else {
                    quote = None;
                }
            }
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
            out.push(ch);
        } else if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PlanEffect {
    Rows,
    Guard,
    Affected,
}

fn plan_effect(sql: &str) -> PlanEffect {
    let head = sql.trim_start().to_ascii_uppercase();
    if head.starts_with("SELECT") || head.starts_with("WITH") {
        PlanEffect::Rows
    } else if head.starts_with("UPDATE") || head.starts_with("INSERT") || head.starts_with("DELETE")
    {
        PlanEffect::Affected
    } else {
        PlanEffect::Guard
    }
}

fn plan_executable_sql(sql: &str) -> String {
    let converted = positional(sql);
    match plan_effect(sql) {
        PlanEffect::Guard => format!("SELECT {converted} AS value"),
        PlanEffect::Rows | PlanEffect::Affected => converted,
    }
}

fn plan_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_LANE36_PLAN_INVALID",
        "Use one registered Planning owner read plan with scalar values.",
    )
}

fn bind_plan_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments
                .add(Option::<String>::None)
                .map_err(|_| plan_invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| plan_invalid())?,
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    arguments.add(int).map_err(|_| plan_invalid())?;
                } else if let Some(int) =
                    number.as_u64().and_then(|value| i64::try_from(value).ok())
                {
                    arguments.add(int).map_err(|_| plan_invalid())?;
                } else {
                    return Err(plan_invalid());
                }
            }
            Value::String(text) => arguments.add(text.clone()).map_err(|_| plan_invalid())?,
            Value::Array(_) | Value::Object(_) => return Err(plan_invalid()),
        }
    }
    Ok(arguments)
}

fn plan_row_to_json(row: &PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        let name = column.name();
        let value = plan_cell(row, index, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

fn plan_numeric_cell(row: &PgRow, index: usize) -> Result<Value, BusinessError> {
    let raw = row.try_get_raw(index).map_err(|_| unavailable())?;
    if raw.is_null() {
        return Ok(Value::Null);
    }
    let bytes = raw.as_bytes().map_err(|_| unavailable())?;
    let text = numeric_text(bytes).ok_or_else(unavailable)?;
    if let Ok(int) = text.parse::<i64>() {
        return Ok(Value::from(int));
    }
    match text.parse::<f64>() {
        Ok(number) => serde_json::Number::from_f64(number)
            .map(Value::Number)
            .ok_or_else(unavailable),
        Err(_) => Ok(Value::String(text)),
    }
}

fn numeric_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 8 {
        return None;
    }
    let ndigits_raw = i16::from_be_bytes([bytes[0], bytes[1]]);
    if ndigits_raw < 0 {
        return None;
    }
    let ndigits = ndigits_raw as usize;
    if bytes.len() < 8usize.checked_add(ndigits.checked_mul(2)?)? {
        return None;
    }
    let weight = i16::from_be_bytes([bytes[2], bytes[3]]);
    let sign = u16::from_be_bytes([bytes[4], bytes[5]]);
    let scale = i16::from_be_bytes([bytes[6], bytes[7]]) as i32;
    if sign == 0xC000 {
        return Some("NaN".to_owned());
    }
    if sign == 0xD000 {
        return Some("Infinity".to_owned());
    }
    if sign == 0xF000 {
        return Some("-Infinity".to_owned());
    }
    if sign != 0 && sign != 0x4000 {
        return None;
    }
    let mut digits = Vec::with_capacity(ndigits);
    for i in 0..ndigits {
        let off = 8 + i * 2;
        let digit = i16::from_be_bytes([bytes[off], bytes[off + 1]]) as i32;
        if !(0..=9999).contains(&digit) {
            return None;
        }
        digits.push(digit);
    }
    let int_groups = (weight as i32 + 1).max(0) as usize;
    let mut out = String::new();
    if int_groups == 0 {
        out.push('0');
    } else {
        for (i, digit) in digits.iter().take(int_groups).enumerate() {
            out.push_str(&if i == 0 {
                digit.to_string()
            } else {
                format!("{digit:04}")
            });
        }
        for _ in digits.len()..int_groups {
            out.push_str("0000");
        }
        let trimmed = out.trim_start_matches('0');
        out = if trimmed.is_empty() {
            "0".to_owned()
        } else {
            trimmed.to_owned()
        };
    }
    if scale > 0 {
        let scale = scale as usize;
        let mut frac = String::new();
        if weight < -1 {
            let lead = ((-1 - weight as i32) as usize)
                .saturating_mul(4)
                .min(scale);
            frac.push_str(&"0".repeat(lead));
        }
        for digit in digits.iter().skip(int_groups) {
            frac.push_str(&format!("{digit:04}"));
        }
        frac.truncate(scale);
        while frac.len() < scale {
            frac.push('0');
        }
        out.push('.');
        out.push_str(&frac);
    }
    if sign == 0x4000 && !digits.iter().all(|digit| *digit == 0) {
        out.insert(0, '-');
    }
    Some(out)
}

fn plan_cell(
    row: &PgRow,
    index: usize,
    column: &sqlx::postgres::PgColumn,
) -> Result<Value, BusinessError> {
    let name = column.name();
    match column.type_info().name() {
        "BOOL" => Ok(row
            .try_get::<Option<bool>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "INT2" => Ok(row
            .try_get::<Option<i16>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT4" => Ok(row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT8" => Ok(row
            .try_get::<Option<i64>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "FLOAT4" | "FLOAT8" => {
            let raw = row
                .try_get::<Option<f64>, _>(name)
                .map_err(|_| unavailable())?;
            match raw {
                None => Ok(Value::Null),
                Some(value) => serde_json::Number::from_f64(value)
                    .map(Value::Number)
                    .ok_or_else(unavailable),
            }
        }
        "JSON" | "JSONB" => Ok(row
            .try_get::<Option<Value>, _>(name)
            .map_err(|_| unavailable())?
            .unwrap_or(Value::Null)),
        "NUMERIC" => plan_numeric_cell(row, index),
        _ => {
            if let Ok(Some(text)) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::String(text));
            }
            if let Ok(None::<String>) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(int)) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::from(int));
            }
            if let Ok(None::<i64>) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(float)) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::from(float));
            }
            if let Ok(None::<f64>) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(value) = row.try_get::<Option<Value>, _>(name) {
                return Ok(value.unwrap_or(Value::Null));
            }
            Err(unavailable())
        }
    }
}

/// The three retained executive statements are owned by the read-source
/// registry; the native statements are their byte-exact positional form.
static EXEC_SHORTAGE_SQL: LazyLock<String> =
    LazyLock::new(|| positional(registered_executive::SHORTAGE_EXEC_SQL));
static EXEC_PROPOSED_SQL: LazyLock<String> =
    LazyLock::new(|| positional(registered_executive::PROPOSED_EXEC_SQL));
static EXEC_CAPACITY_SQL: LazyLock<String> =
    LazyLock::new(|| positional(registered_executive::CAPACITY_EXEC_SQL));

/// Zero-based column of the bare duplicate `r.scenario_version` projection
/// in the registered executive head (the second `scenario_version` output).
/// Name lookup can only resolve the first duplicate (`s.version`), so the
/// recommendation's pinned scenario version is read by position; the comma
/// count before the expression is pinned by test against all three kinds.
const SCENARIO_VERSION_REF_COLUMN: usize = 24;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLANNING_LANE36_READ_UNAVAILABLE",
        "The native Planning scoped read is unavailable.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_LANE36_ROW_INVALID",
        "The Planning owner returned an invalid scoped row.",
    )
}

/// The single statement for a closed kind. No other discriminator resolves.
pub fn sql_for(kind: &str) -> Option<&'static str> {
    match kind {
        "recommendations" => Some(RECOMMENDATIONS_SQL),
        "scenarios" => Some(SCENARIOS_SQL),
        "scenario" => Some(SCENARIO_SQL),
        "scoped-recommendation" => Some(SCOPED_RECOMMENDATION_SQL),
        "comparison" => Some(COMPARISON_SQL),
        "executive-shortage" => Some(&EXEC_SHORTAGE_SQL),
        "executive-recommendation" => Some(&EXEC_PROPOSED_SQL),
        "resources" => Some(RESOURCES_SQL),
        "calendar" => Some(CALENDAR_SQL),
        _ => None,
    }
}

/// The eighteen executive-metric statements: each registered
/// `RD_EXEC_METRIC_*` statement in positional form, resolved by the closed
/// metric id, breakdown shape and open/enforced arm of the scope.
macro_rules! metric_sql {
    ($name:ident, $metric:literal, $shape:literal, $enforced:literal) => {
        static $name: LazyLock<String> = LazyLock::new(|| {
            positional(exec_metric_sql($metric, $shape, $enforced).expect("registered metric"))
        });
    };
}
metric_sql!(METRIC_SHORTAGE_OPEN_MONTH, "planning-shortage-scenarios", "month", false);
metric_sql!(METRIC_SHORTAGE_OPEN_STATUS, "planning-shortage-scenarios", "status", false);
metric_sql!(METRIC_SHORTAGE_OPEN_BRANCH, "planning-shortage-scenarios", "branch", false);
metric_sql!(METRIC_PROPOSED_OPEN_MONTH, "proposed-planning-recommendations", "month", false);
metric_sql!(METRIC_PROPOSED_OPEN_STATUS, "proposed-planning-recommendations", "status", false);
metric_sql!(METRIC_PROPOSED_OPEN_BRANCH, "proposed-planning-recommendations", "branch", false);
metric_sql!(METRIC_CAPACITY_OPEN_MONTH, "capacity-feasible-recommendations", "month", false);
metric_sql!(METRIC_CAPACITY_OPEN_STATUS, "capacity-feasible-recommendations", "status", false);
metric_sql!(METRIC_CAPACITY_OPEN_BRANCH, "capacity-feasible-recommendations", "branch", false);
metric_sql!(METRIC_SHORTAGE_ENFORCED_MONTH, "planning-shortage-scenarios", "month", true);
metric_sql!(METRIC_SHORTAGE_ENFORCED_STATUS, "planning-shortage-scenarios", "status", true);
metric_sql!(METRIC_SHORTAGE_ENFORCED_BRANCH, "planning-shortage-scenarios", "branch", true);
metric_sql!(METRIC_PROPOSED_ENFORCED_MONTH, "proposed-planning-recommendations", "month", true);
metric_sql!(METRIC_PROPOSED_ENFORCED_STATUS, "proposed-planning-recommendations", "status", true);
metric_sql!(METRIC_PROPOSED_ENFORCED_BRANCH, "proposed-planning-recommendations", "branch", true);
metric_sql!(METRIC_CAPACITY_ENFORCED_MONTH, "capacity-feasible-recommendations", "month", true);
metric_sql!(METRIC_CAPACITY_ENFORCED_STATUS, "capacity-feasible-recommendations", "status", true);
metric_sql!(METRIC_CAPACITY_ENFORCED_BRANCH, "capacity-feasible-recommendations", "branch", true);

/// The recommendation read has two closed eligibility branches; the capacity
/// variant is selected by the bounded scope fact, never by caller SQL. The
/// executive-metric read likewise selects its registered variant from the
/// closed metric/shape/enforced scope facts.
pub fn sql_for_scope(scope: &LaneScope) -> Option<&'static str> {
    if scope.kind == "executive-recommendation"
        && scope.eligibility.as_deref() == Some("capacity")
    {
        return Some(&EXEC_CAPACITY_SQL);
    }
    if scope.kind == "executive-metric" {
        let statement = match (
            scope.metric.as_deref()?,
            scope.shape.as_deref()?,
            scope.enforced,
        ) {
            ("planning-shortage-scenarios", "month", false) => &*METRIC_SHORTAGE_OPEN_MONTH,
            ("planning-shortage-scenarios", "status", false) => &*METRIC_SHORTAGE_OPEN_STATUS,
            ("planning-shortage-scenarios", "branch", false) => &*METRIC_SHORTAGE_OPEN_BRANCH,
            ("proposed-planning-recommendations", "month", false) => &*METRIC_PROPOSED_OPEN_MONTH,
            ("proposed-planning-recommendations", "status", false) => {
                &*METRIC_PROPOSED_OPEN_STATUS
            }
            ("proposed-planning-recommendations", "branch", false) => {
                &*METRIC_PROPOSED_OPEN_BRANCH
            }
            ("capacity-feasible-recommendations", "month", false) => {
                &*METRIC_CAPACITY_OPEN_MONTH
            }
            ("capacity-feasible-recommendations", "status", false) => {
                &*METRIC_CAPACITY_OPEN_STATUS
            }
            ("capacity-feasible-recommendations", "branch", false) => {
                &*METRIC_CAPACITY_OPEN_BRANCH
            }
            ("planning-shortage-scenarios", "month", true) => &*METRIC_SHORTAGE_ENFORCED_MONTH,
            ("planning-shortage-scenarios", "status", true) => &*METRIC_SHORTAGE_ENFORCED_STATUS,
            ("planning-shortage-scenarios", "branch", true) => &*METRIC_SHORTAGE_ENFORCED_BRANCH,
            ("proposed-planning-recommendations", "month", true) => {
                &*METRIC_PROPOSED_ENFORCED_MONTH
            }
            ("proposed-planning-recommendations", "status", true) => {
                &*METRIC_PROPOSED_ENFORCED_STATUS
            }
            ("proposed-planning-recommendations", "branch", true) => {
                &*METRIC_PROPOSED_ENFORCED_BRANCH
            }
            ("capacity-feasible-recommendations", "month", true) => {
                &*METRIC_CAPACITY_ENFORCED_MONTH
            }
            ("capacity-feasible-recommendations", "status", true) => {
                &*METRIC_CAPACITY_ENFORCED_STATUS
            }
            ("capacity-feasible-recommendations", "branch", true) => {
                &*METRIC_CAPACITY_ENFORCED_BRANCH
            }
            _ => return None,
        };
        return Some(statement);
    }
    sql_for(&scope.kind)
}

fn map_recommendation(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let item = RecommendationListItem {
        id: row.try_get("id").map_err(|_| invalid())?,
        scenario_id: row.try_get("scenario_id").map_err(|_| invalid())?,
        scenario_version: row.try_get("scenario_version").map_err(|_| invalid())?,
        recommended_quantity_milli: row
            .try_get("recommended_quantity_milli")
            .map_err(|_| invalid())?,
        required_minutes: row.try_get("required_minutes").map_err(|_| invalid())?,
        feasible_date: row.try_get("feasible_date").map_err(|_| invalid())?,
        status: row.try_get("status").map_err(|_| invalid())?,
        created_by: row.try_get("created_by").map_err(|_| invalid())?,
        reviewed_by: row.try_get("reviewed_by").map_err(|_| invalid())?,
        version: row.try_get("version").map_err(|_| invalid())?,
        created_at: row.try_get("created_at").map_err(|_| invalid())?,
        updated_at: row.try_get("updated_at").map_err(|_| invalid())?,
        company_id: row.try_get("company_id").map_err(|_| invalid())?,
        branch_id: row.try_get("branch_id").map_err(|_| invalid())?,
    };
    to_value(item).map_err(|_| invalid())
}

fn map_scenario_list_item(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let item = ScenarioListItem {
        id: row.try_get("id").map_err(|_| invalid())?,
        company_id: row.try_get("company_id").map_err(|_| invalid())?,
        branch_id: row.try_get("branch_id").map_err(|_| invalid())?,
        warehouse_id: row.try_get("warehouse_id").map_err(|_| invalid())?,
        specification_id: row.try_get("specification_id").map_err(|_| invalid())?,
        specification_version: row.try_get("specification_version").map_err(|_| invalid())?,
        demand_quantity_milli: row
            .try_get("demand_quantity_milli")
            .map_err(|_| invalid())?,
        due_date: row.try_get("due_date").map_err(|_| invalid())?,
        capacity_minutes: row.try_get("capacity_minutes").map_err(|_| invalid())?,
        shortages_json: row.try_get("shortages_json").map_err(|_| invalid())?,
        status: row.try_get("status").map_err(|_| invalid())?,
        created_by: row.try_get("created_by").map_err(|_| invalid())?,
        version: row.try_get("version").map_err(|_| invalid())?,
        created_at: row.try_get("created_at").map_err(|_| invalid())?,
        updated_at: row.try_get("updated_at").map_err(|_| invalid())?,
        context_json: row.try_get("context_json").map_err(|_| invalid())?,
        specification_name: row.try_get("specification_name").map_err(|_| invalid())?,
    };
    to_value(item).map_err(|_| invalid())
}

fn map_resource(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let item = ResourceListItem {
        id: row.try_get("id").map_err(|_| invalid())?,
        company_id: row.try_get("company_id").map_err(|_| invalid())?,
        branch_id: row.try_get("branch_id").map_err(|_| invalid())?,
        code: row.try_get("code").map_err(|_| invalid())?,
        name: row.try_get("name").map_err(|_| invalid())?,
        daily_minutes: row.try_get("daily_minutes").map_err(|_| invalid())?,
        work_weekdays_json: row
            .try_get("work_weekdays_json")
            .map_err(|_| invalid())?,
        status: row.try_get("status").map_err(|_| invalid())?,
        version: row.try_get("version").map_err(|_| invalid())?,
        created_by: row.try_get("created_by").map_err(|_| invalid())?,
        created_at: row.try_get("created_at").map_err(|_| invalid())?,
        updated_at: row.try_get("updated_at").map_err(|_| invalid())?,
    };
    to_value(item).map_err(|_| invalid())
}

fn map_calendar(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let item = CalendarListItem {
        resource_id: row.try_get("resource_id").map_err(|_| invalid())?,
        work_date: row.try_get("work_date").map_err(|_| invalid())?,
        available_minutes: row
            .try_get("available_minutes")
            .map_err(|_| invalid())?,
        reason: row.try_get("reason").map_err(|_| invalid())?,
        version: row.try_get("version").map_err(|_| invalid())?,
        updated_by: row.try_get("updated_by").map_err(|_| invalid())?,
        updated_at: row.try_get("updated_at").map_err(|_| invalid())?,
    };
    to_value(item).map_err(|_| invalid())
}

fn map_scenario(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let item = ScenarioRow {
        id: row.try_get("id").map_err(|_| invalid())?,
        company_id: row.try_get("company_id").map_err(|_| invalid())?,
        branch_id: row.try_get("branch_id").map_err(|_| invalid())?,
        warehouse_id: row.try_get("warehouse_id").map_err(|_| invalid())?,
        specification_id: row.try_get("specification_id").map_err(|_| invalid())?,
        specification_version: row.try_get("specification_version").map_err(|_| invalid())?,
        demand_quantity_milli: row.try_get("demand_quantity_milli").map_err(|_| invalid())?,
        due_date: row.try_get("due_date").map_err(|_| invalid())?,
        capacity_minutes: row.try_get("capacity_minutes").map_err(|_| invalid())?,
        shortages_json: row.try_get("shortages_json").map_err(|_| invalid())?,
        status: row.try_get("status").map_err(|_| invalid())?,
        created_by: row.try_get("created_by").map_err(|_| invalid())?,
        version: row.try_get("version").map_err(|_| invalid())?,
        created_at: row.try_get("created_at").map_err(|_| invalid())?,
        updated_at: row.try_get("updated_at").map_err(|_| invalid())?,
        context_json: row.try_get("context_json").map_err(|_| invalid())?,
    };
    to_value(item).map_err(|_| invalid())
}

fn map_scoped_recommendation(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let item = ScopedRecommendationRow {
        id: row.try_get("id").map_err(|_| invalid())?,
        scenario_id: row.try_get("scenario_id").map_err(|_| invalid())?,
        scenario_version: row.try_get("scenario_version").map_err(|_| invalid())?,
        recommended_quantity_milli: row
            .try_get("recommended_quantity_milli")
            .map_err(|_| invalid())?,
        required_minutes: row.try_get("required_minutes").map_err(|_| invalid())?,
        feasible_date: row.try_get("feasible_date").map_err(|_| invalid())?,
        status: row.try_get("status").map_err(|_| invalid())?,
        created_by: row.try_get("created_by").map_err(|_| invalid())?,
        reviewed_by: row.try_get("reviewed_by").map_err(|_| invalid())?,
        version: row.try_get("version").map_err(|_| invalid())?,
        created_at: row.try_get("created_at").map_err(|_| invalid())?,
        updated_at: row.try_get("updated_at").map_err(|_| invalid())?,
        company_id: row.try_get("company_id").map_err(|_| invalid())?,
        branch_id: row.try_get("branch_id").map_err(|_| invalid())?,
        warehouse_id: row.try_get("warehouse_id").map_err(|_| invalid())?,
        specification_id: row.try_get("specification_id").map_err(|_| invalid())?,
        specification_version: row.try_get("specification_version").map_err(|_| invalid())?,
        context_json: row.try_get("context_json").map_err(|_| invalid())?,
        scenario_created_by: row.try_get("scenario_created_by").map_err(|_| invalid())?,
    };
    to_value(item).map_err(|_| invalid())
}

fn map_comparison(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let item = ComparisonRow {
        id: row.try_get("id").map_err(|_| invalid())?,
        version: row.try_get("version").map_err(|_| invalid())?,
        shortages_json: row.try_get("shortages_json").map_err(|_| invalid())?,
        required_minutes: row.try_get("required_minutes").map_err(|_| invalid())?,
        feasible_date: row.try_get("feasible_date").map_err(|_| invalid())?,
    };
    to_value(item).map_err(|_| invalid())
}

fn map_executive(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let item = ExecutiveRow {
        scenario_id: row.try_get("scenario_id").map_err(|_| invalid())?,
        company_id: row.try_get("company_id").map_err(|_| invalid())?,
        branch_id: row.try_get("branch_id").map_err(|_| invalid())?,
        branch_name: row.try_get("branch_name").map_err(|_| invalid())?,
        warehouse_id: row.try_get("warehouse_id").map_err(|_| invalid())?,
        warehouse_name: row.try_get("warehouse_name").map_err(|_| invalid())?,
        specification_id: row.try_get("specification_id").map_err(|_| invalid())?,
        specification_name: row.try_get("specification_name").map_err(|_| invalid())?,
        output_product_id: row.try_get("output_product_id").map_err(|_| invalid())?,
        output_product_name: row.try_get("output_product_name").map_err(|_| invalid())?,
        specification_version: row.try_get("specification_version").map_err(|_| invalid())?,
        demand_quantity_milli: row.try_get("demand_quantity_milli").map_err(|_| invalid())?,
        due_date: row.try_get("due_date").map_err(|_| invalid())?,
        capacity_minutes: row.try_get("capacity_minutes").map_err(|_| invalid())?,
        scenario_status: row.try_get("scenario_status").map_err(|_| invalid())?,
        scenario_version: row.try_get("scenario_version").map_err(|_| invalid())?,
        scenario_created_at: row.try_get("scenario_created_at").map_err(|_| invalid())?,
        scenario_updated_at: row.try_get("scenario_updated_at").map_err(|_| invalid())?,
        recommendation_id: row.try_get("recommendation_id").map_err(|_| invalid())?,
        recommendation_status: row.try_get("recommendation_status").map_err(|_| invalid())?,
        recommended_quantity_milli: row
            .try_get("recommended_quantity_milli")
            .map_err(|_| invalid())?,
        required_minutes: row.try_get("required_minutes").map_err(|_| invalid())?,
        feasible_date: row.try_get("feasible_date").map_err(|_| invalid())?,
        recommendation_version: row
            .try_get("recommendation_version")
            .map_err(|_| invalid())?,
        scenario_version_ref: row
            .try_get::<Option<i64>, usize>(SCENARIO_VERSION_REF_COLUMN)
            .map_err(|_| invalid())?,
        recommendation_created_at: row
            .try_get("recommendation_created_at")
            .map_err(|_| invalid())?,
        recommendation_updated_at: row
            .try_get("recommendation_updated_at")
            .map_err(|_| invalid())?,
        shortage_count: row.try_get("shortage_count").map_err(|_| invalid())?,
        shortage_items_json: row.try_get("shortage_items_json").map_err(|_| invalid())?,
    };
    to_value(item).map_err(|_| invalid())
}

fn map_metric(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let item = ExecutiveMetricRow {
        label: row.try_get("label").map_err(|_| invalid())?,
        value: row.try_get("value").map_err(|_| invalid())?,
    };
    to_value(item).map_err(|_| invalid())
}

fn map(kind: &str, row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    match kind {
        "recommendations" => map_recommendation(row),
        "scenarios" => map_scenario_list_item(row),
        "resources" => map_resource(row),
        "calendar" => map_calendar(row),
        "scenario" => map_scenario(row),
        "scoped-recommendation" => map_scoped_recommendation(row),
        "comparison" => map_comparison(row),
        "executive-shortage" | "executive-recommendation" => map_executive(row),
        "executive-metric" => map_metric(row),
        _ => Err(unavailable()),
    }
}

/// Pg-backed owner reader. Composition supplies the pool; no other owner's
/// table, permission or purchase decision is inferred from these reads.
pub struct PgLaneRead {
    pool: DatabasePool,
}

impl PgLaneRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl LaneRead for PgLaneRead {
    fn read<'a>(&'a self, scope: &'a LaneScope) -> LaneReadFuture<'a, LaneData> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let scope = scope.clone();
        Box::pin(async move {
            let statement = sql_for_scope(&scope).ok_or_else(unavailable)?;
            let kind = scope.kind.clone();
            let company = Some(scope.company_id.clone());
            let branch = scope.branch.clone();
            let id = scope.id.clone();
            let comparison = scope.comparison_scenario_id.clone();
            let specification = scope.specification_id.clone();
            let from = scope.from.clone();
            let to = scope.to.clone();
            let enforced = scope.enforced;
            let department = scope.department.clone();
            let assignment = scope.assignment.clone();
            let user_id = scope.user_id.clone();
            let role = scope.role.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let kind = kind.clone();
                let company = company.clone();
                let branch = branch.clone();
                let id = id.clone();
                let comparison = comparison.clone();
                let specification = specification.clone();
                let from = from.clone();
                let to = to.clone();
                let department = department.clone();
                let assignment = assignment.clone();
                let user_id = user_id.clone();
                let role = role.clone();
                Box::pin(async move {
                    let values: Vec<Option<String>> = match kind.as_str() {
                        "recommendations" | "scenarios" | "resources" | "calendar" => {
                            vec![company, branch.clone(), branch]
                        }
                        "scenario" | "scoped-recommendation" => {
                            vec![id, company, branch.clone(), branch]
                        }
                        // Unreachable: `sql_for` already resolved the kind.
                        "comparison" => vec![comparison, company, branch, specification],
                        "executive-shortage" | "executive-recommendation" => {
                            vec![id, company, branch.clone(), branch, from, to]
                        }
                        // Registered bind order: enforced arm leads with the
                        // actor department/assignment/user/role scope binds.
                        "executive-metric" if enforced => vec![
                            department,
                            assignment,
                            user_id,
                            role,
                            company,
                            branch.clone(),
                            branch,
                            from,
                            to,
                        ],
                        "executive-metric" => {
                            vec![company, branch.clone(), branch, from, to]
                        }
                        _ => Vec::new(),
                    };
                    let mut query = sqlx::query(statement);
                    for value in &values {
                        query = query.bind(value.as_deref());
                    }
                    let rows = query
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    if is_row_kind(&kind) {
                        let row = rows
                            .first()
                            .map(|row| map(&kind, row))
                            .transpose()?;
                        Ok(LaneData::One(row))
                    } else {
                        let mut mapped = Vec::with_capacity(rows.len());
                        for row in &rows {
                            mapped.push(map(&kind, row)?);
                        }
                        Ok(LaneData::List(mapped))
                    }
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn execute_plan<'a>(
        &'a self,
        request: LanePlanRequest<'a>,
    ) -> LaneReadFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let sql = request.sql.to_owned();
        let values = request.values.to_vec();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let sql = sql.clone();
                let values = values.clone();
                Box::pin(async move {
                    let effect = plan_effect(&sql);
                    let executable = plan_executable_sql(&sql);
                    let arguments = bind_plan_values(&values).map_err(PgTransactionError::Business)?;
                    let result = match effect {
                        PlanEffect::Rows => {
                            let rows = sqlx::query_with(sqlx::AssertSqlSafe(executable), arguments)
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| PgTransactionError::Business(unavailable()))?;
                            if rows.len() > MAX_PLAN_ROWS {
                                return Err(PgTransactionError::Business(unavailable()));
                            }
                            let rows = rows
                                .iter()
                                .map(plan_row_to_json)
                                .collect::<Result<Vec<_>, _>>()
                                .map_err(PgTransactionError::Business)?;
                            serde_json::json!({"rows": rows})
                        }
                        PlanEffect::Guard => {
                            let row = sqlx::query_with(sqlx::AssertSqlSafe(executable), arguments)
                                .fetch_one(&mut *connection)
                                .await
                                .map_err(|_| PgTransactionError::Business(unavailable()))?;
                            let value = row
                                .try_get::<Option<bool>, _>("value")
                                .map_err(|_| PgTransactionError::Business(unavailable()))?;
                            serde_json::json!({"value": value})
                        }
                        PlanEffect::Affected => {
                            let executed = sqlx::query_with(sqlx::AssertSqlSafe(executable), arguments)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| PgTransactionError::Business(unavailable()))?;
                            serde_json::json!({"affected": executed.rows_affected()})
                        }
                    };
                    Ok(result)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [(&str, &str); 7] = [
        ("recommendations", RECOMMENDATIONS_SQL),
        ("scenarios", SCENARIOS_SQL),
        ("scenario", SCENARIO_SQL),
        ("scoped-recommendation", SCOPED_RECOMMENDATION_SQL),
        ("comparison", COMPARISON_SQL),
        ("resources", RESOURCES_SQL),
        ("calendar", CALENDAR_SQL),
    ];

    #[test]
    fn each_kind_resolves_one_fixed_statement() {
        for (kind, sql) in ALL {
            assert_eq!(sql_for(kind), Some(sql));
        }
        assert_eq!(sql_for("scenarios"), Some(SCENARIOS_SQL));
        assert_eq!(sql_for("executive-shortage"), Some(EXEC_SHORTAGE_SQL.as_str()));
        assert_eq!(
            sql_for("executive-recommendation"),
            Some(EXEC_PROPOSED_SQL.as_str())
        );
        assert_eq!(sql_for(""), None);
        assert_eq!(sql_for("resources"), Some(RESOURCES_SQL));
        assert_eq!(sql_for("calendar"), Some(CALENDAR_SQL));
        assert_eq!(sql_for("warehouses"), None);
    }

    #[test]
    fn list_statements_bind_company_and_both_branch_arguments() {
        for statement in [RECOMMENDATIONS_SQL, SCENARIOS_SQL, RESOURCES_SQL, CALENDAR_SQL] {
            assert!(statement.contains("company_id=$1"));
            assert!(statement.contains("($2::text IS NULL OR "));
            assert!(statement.contains("=$3)"));
        }
    }

    #[test]
    fn row_statements_bind_their_closed_identity_fields() {
        assert!(SCENARIO_SQL.contains("id=$1 AND company_id=$2"));
        assert!(SCOPED_RECOMMENDATION_SQL.contains("r.id=$1 AND s.company_id=$2"));
        assert!(COMPARISON_SQL.contains("s.id=$1 AND s.company_id=$2"));
        assert!(COMPARISON_SQL.contains("s.branch_id=$3 AND s.specification_id=$4"));
        for statement in [SCENARIO_SQL, SCOPED_RECOMMENDATION_SQL, COMPARISON_SQL] {
            assert!(statement.contains("LIMIT 1"));
        }
        for (_, statement) in ALL {
            assert!(!statement.contains("LOCK"));
            assert!(!statement.contains("UPDATE"));
        }
    }

    #[test]
    fn executive_statements_are_bytes_exact_and_select_the_closed_branch() {
        for (statement, binds, jsonpath) in [
            (&*EXEC_SHORTAGE_SQL, 7, true),
            (&*EXEC_PROPOSED_SQL, 6, false),
            (&*EXEC_CAPACITY_SQL, 6, false),
        ] {
            assert!(statement.contains("shortage_count FROM jsonb_array_elements("));
            assert!(statement.contains(") shortage ON TRUE WHERE "));
            assert!(statement.contains("$6"));
            assert_eq!(statement.matches('$').count(), binds);
            assert_eq!(statement.matches('?').count(), usize::from(jsonpath));
            if jsonpath {
                assert!(statement.contains("'$[*] ? (@.shortageMilli > 0)'"));
            } else {
                assert!(!statement.contains("'$[*]"));
            }
        }
        let scope = LaneScope::new_executive(
            "executive-recommendation",
            "company-1",
            None,
            Some("recommendation-1"),
            Some("2026-01-01"),
            Some("2026-12-31"),
            Some("capacity"),
        )
        .unwrap();
        assert_eq!(sql_for_scope(&scope), Some(EXEC_CAPACITY_SQL.as_str()));
        let scope = LaneScope::new_executive(
            "executive-recommendation",
            "company-1",
            None,
            Some("recommendation-1"),
            Some("2026-01-01"),
            Some("2026-12-31"),
            Some("proposed"),
        )
        .unwrap();
        assert_eq!(sql_for_scope(&scope), Some(EXEC_PROPOSED_SQL.as_str()));
        let scope = LaneScope::new_executive(
            "executive-shortage",
            "company-1",
            None,
            Some("scenario-1"),
            Some("2026-01-01"),
            Some("2026-12-31"),
            None,
        )
        .unwrap();
        assert_eq!(sql_for_scope(&scope), Some(EXEC_SHORTAGE_SQL.as_str()));
    }

    #[test]
    fn executive_version_ref_is_the_bare_duplicate_column() {
        for statement in [&*EXEC_SHORTAGE_SQL, &*EXEC_PROPOSED_SQL, &*EXEC_CAPACITY_SQL] {
            let at = statement
                .find("r.scenario_version,r.created_at recommendation_created_at")
                .expect("bare duplicate projection");
            assert_eq!(
                statement[..at].matches(',').count(),
                SCENARIO_VERSION_REF_COLUMN
            );
            assert!(statement[..at].contains("s.version scenario_version"));
        }
    }

    #[test]
    fn executive_metric_statements_rebind_all_eighteen_variants() {
        for metric in [
            "planning-shortage-scenarios",
            "proposed-planning-recommendations",
            "capacity-feasible-recommendations",
        ] {
            for shape in ["month", "status", "branch"] {
                for enforced in [false, true] {
                    let scope = LaneScope::new_executive_metric(
                        "executive-metric",
                        "company-1",
                        None,
                        Some(metric),
                        Some(shape),
                        enforced,
                        None,
                        enforced.then_some("assignment-1"),
                        enforced.then_some("user-1"),
                        enforced.then_some("records.write"),
                        Some("2026-01-01"),
                        Some("2026-12-31"),
                    )
                    .unwrap();
                    let statement = sql_for_scope(&scope).unwrap();
                    let binds = if enforced { 9 } else { 5 };
                    assert!(statement.contains("count(*)::text value"), "{metric}/{shape}");
                    assert!(statement.contains("$1"), "{metric}/{shape}/{enforced}");
                    assert!(statement.contains(&format!("${binds}")), "{metric}/{shape}");
                    assert!(
                        !statement.contains(&format!("${}", binds + 1)),
                        "{metric}/{shape}/{enforced}"
                    );
                    // Registered bind count matches the executed bind vector;
                    // the shortage jsonpath keeps its quoted `?` intact.
                    let registered =
                        exec_metric_sql(metric, shape, enforced).expect("registered metric");
                    assert_eq!(
                        crate::public::read_source::placeholder_count(registered),
                        binds,
                        "{metric}/{shape}/{enforced}"
                    );
                    assert!(
                        statement.matches('?').count() <= 1,
                        "{metric}/{shape}/{enforced}: {statement}"
                    );
                }
            }
        }
        // The bare kind never resolves a metric statement: the closed
        // metric/shape/enforced scope facts are mandatory.
        assert_eq!(sql_for("executive-metric"), None);
        let list = LaneScope::new_list("executive-metric", "company-1", None).unwrap();
        assert_eq!(sql_for_scope(&list), None);
    }

    #[test]
    fn statements_touch_only_planning_owned_relations() {
        let allowed = [
            "planning_recommendations",
            "planning_scenarios",
            "production_resources",
            "production_resource_calendar",
            // Manufacturing specification name stays inlined in the registered
            // scenarios statement until Manufacturing exposes a native subquery.
            "manufacturing_specifications",
        ];
        for (kind, statement) in ALL {
            // The executive projection intentionally inlines cross-owner joins
            // and a jsonb_array_elements FROM until those owners expose a port.
            if kind.starts_with("executive-") {
                continue;
            }
            let mut consumed = statement;
            while let Some(index) = consumed.find(" FROM ") {
                let tail = &consumed[index + 6..];
                let table = tail
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or("");
                assert!(allowed.contains(&table), "foreign relation: {table}");
                consumed = tail;
            }
        }
    }

    #[test]
    fn every_registered_plan_converts_with_exact_arity_and_no_unquoted_placeholder() {
        use crate::public::read_source::{PLANS, TAIL_PLANS, WRITE_PLANS};
        let mut rows = 0usize;
        let mut guards = 0usize;
        let mut affected = 0usize;
        for plan in PLANS.iter().chain(TAIL_PLANS.iter()).chain(WRITE_PLANS.iter()) {
            let effect = plan_effect(plan.sql);
            match effect {
                PlanEffect::Rows => rows += 1,
                PlanEffect::Guard => guards += 1,
                PlanEffect::Affected => affected += 1,
            }
            let executable = plan_executable_sql(plan.sql);
            let arity = crate::public::read_source::placeholder_count(plan.sql);
            assert_eq!(arity, plan.binds.len(), "{}", plan.kind);
            let mut quote: Option<char> = None;
            let mut binds = 0usize;
            let mut chars = executable.chars().peekable();
            while let Some(ch) = chars.next() {
                if let Some(open) = quote {
                    if ch == open {
                        if chars.peek() == Some(&open) {
                            chars.next();
                        } else {
                            quote = None;
                        }
                    }
                } else if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                } else if ch == '?' {
                    panic!("unconverted placeholder in {}", plan.kind);
                } else if ch == '$' {
                    binds += 1;
                }
            }
            assert_eq!(binds, arity, "{}", plan.kind);
            if effect == PlanEffect::Guard {
                assert!(executable.starts_with("SELECT "), "{}", plan.kind);
                assert!(executable.ends_with(" AS value"), "{}", plan.kind);
            }
        }
        assert_eq!((rows, guards, affected), (33, 13, 1));
    }

    #[test]
    fn plan_binds_accept_scalars_and_reject_composite_values() {
        use serde_json::json;
        assert!(bind_plan_values(&[
            Value::Null,
            Value::Bool(true),
            json!(42),
            json!(-7),
            json!("h001"),
        ])
        .is_ok());
        assert!(bind_plan_values(&[json!([1, 2])]).is_err());
        assert!(bind_plan_values(&[json!({"a": 1})]).is_err());
        assert!(bind_plan_values(&[json!(1.5)]).is_err());
    }

    #[test]
    fn guard_wrapping_keeps_scalar_predicates_selectable() {
        assert_eq!(
            plan_executable_sql("EXISTS(SELECT 1 FROM t WHERE id=?)"),
            "SELECT EXISTS(SELECT 1 FROM t WHERE id=$1) AS value"
        );
        assert_eq!(
            plan_executable_sql("COALESCE((SELECT sum(x) FROM t),0)+?<=?"),
            "SELECT COALESCE((SELECT sum(x) FROM t),0)+$1<=$2 AS value"
        );
        assert_eq!(
            plan_executable_sql("UPDATE t SET version=version+1 WHERE id=?"),
            "UPDATE t SET version=version+1 WHERE id=$1"
        );
        assert_eq!(
            positional("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
    }

    #[test]
    fn numeric_wire_decode_matches_postgres_text() {
        let wire = |ndigits: i16, weight: i16, sign: u16, scale: i16, digits: &[i16]| {
            let mut bytes = Vec::new();
            for part in [ndigits, weight] {
                bytes.extend_from_slice(&part.to_be_bytes());
            }
            bytes.extend_from_slice(&sign.to_be_bytes());
            bytes.extend_from_slice(&scale.to_be_bytes());
            for digit in digits {
                bytes.extend_from_slice(&digit.to_be_bytes());
            }
            bytes
        };
        assert_eq!(numeric_text(&wire(1, 0, 0, 0, &[45])).as_deref(), Some("45"));
        assert_eq!(
            numeric_text(&wire(2, 1, 0, 0, &[1, 0])).as_deref(),
            Some("10000")
        );
        assert_eq!(
            numeric_text(&wire(3, 1, 0, 1, &[1, 2345, 6000])).as_deref(),
            Some("12345.6")
        );
        assert_eq!(numeric_text(&wire(1, 0, 0x4000, 0, &[7])).as_deref(), Some("-7"));
        assert_eq!(numeric_text(&wire(0, 0, 0, 0, &[])).as_deref(), Some("0"));
        assert_eq!(
            numeric_text(&wire(1, -1, 0, 2, &[4500])).as_deref(),
            Some("0.45")
        );
        assert_eq!(
            numeric_text(&wire(1, -2, 0, 5, &[1000])).as_deref(),
            Some("0.00001")
        );
        assert_eq!(
            numeric_text(&wire(0, 0, 0xD000, 0, &[])).as_deref(),
            Some("Infinity")
        );
        assert_eq!(numeric_text(&wire(-1, 0, 0, 0, &[])), None);
        assert_eq!(numeric_text(&wire(2, 0, 0, 0, &[5])), None);
        assert_eq!(numeric_text(&wire(1, 0, 0, 0, &[10000])), None);
        assert_eq!(numeric_text(&[0, 0, 0]), None);
    }
}
