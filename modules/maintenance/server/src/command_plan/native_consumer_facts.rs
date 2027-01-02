//! Rust mirrors of the remaining TypeScript consumer dispatchers that feed
//! the `maintenance/command-plan` registry (`native_read_sql.rs`). The HTTP
//! handlers and every registered statement already exist in Rust; what was
//! still TypeScript-only was the closed selection of a kind plus bind
//! assembly in `calendar-maintenance-facts.ts`,
//! `executive-metric-projections.ts`, `attachments-service-facts.ts` and
//! `package-obligations.ts`. Each function here mirrors that selection
//! byte-for-byte and fails closed (`None` / `Err`) wherever the TypeScript
//! planned kind `''` or threw. No SQL is composed here: a planned value
//! pairs the registered statement with its positional binds, exactly as
//! the retired bridge executed it on the caller's own unit.
use crate::command_plan::native_read_sql::{PlanClass, PlanStatement, plan_statement};
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// One registered statement plus its positional binds, ready for the
/// caller-unit execution the command-plan bridge performed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedConsumerStatement {
    pub statement: &'static PlanStatement,
    pub values: Vec<Value>,
}

fn planned(
    kind: &str,
    class: PlanClass,
    values: Vec<Value>,
) -> Option<PlannedConsumerStatement> {
    let statement = plan_statement(kind)?;
    if statement.class != class || statement.bind_count != values.len() {
        return None;
    }
    Some(PlannedConsumerStatement { statement, values })
}

fn text(value: &Option<String>) -> Value {
    value.clone().map_or(Value::Null, Value::String)
}

// --- calendar-maintenance-facts.ts -------------------------------------------

/// One asset-source predicate image (`{where, args}`), as produced by the
/// Assets `assetSourcePredicate` for `maintenance_work` / `maintenance_plan`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarPredicate {
    pub where_clause: String,
    pub args: Vec<Value>,
}

/// Closed predicate-shape dispatch. Mirrors `calendarFactsKind`: both
/// predicates move together (TRUE/FALSE with no binds, or the eight-bind
/// scope predicate whose purchase arm is TRUE under shadow and the clock
/// EXISTS under enforcement); any other shape plans no kind.
pub fn calendar_facts_kind(
    work: &CalendarPredicate,
    plan: &CalendarPredicate,
) -> Option<&'static str> {
    let both_empty = work.args.is_empty() && plan.args.is_empty();
    if both_empty && work.where_clause == "TRUE" && plan.where_clause == "TRUE" {
        return Some(crate::command_plan::native_read_sql::MAINTENANCE_RD_CALENDAR_FACTS_TRUE);
    }
    if both_empty && work.where_clause == "FALSE" && plan.where_clause == "FALSE" {
        return Some(crate::command_plan::native_read_sql::MAINTENANCE_RD_CALENDAR_FACTS_FALSE);
    }
    if work.args.len() == 8 && plan.args.len() == 8 {
        let work_clock = work.where_clause.contains("asset_source_clock");
        let plan_clock = plan.where_clause.contains("asset_source_clock");
        if work_clock && plan_clock {
            return Some(crate::command_plan::native_read_sql::MAINTENANCE_RD_CALENDAR_FACTS_ENFORCED);
        }
        if !work_clock
            && !plan_clock
            && work.where_clause.ends_with("AND TRUE")
            && plan.where_clause.ends_with("AND TRUE")
        {
            return Some(crate::command_plan::native_read_sql::MAINTENANCE_RD_CALENDAR_FACTS_SHADOW);
        }
    }
    None
}

/// Calendar facts binds in the retired order: the eleven fact values with
/// value2/value3/value8/value9/value10 duplicated, then the work predicate
/// binds, then the plan predicate binds, then the limit (value11).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarFactsInput {
    pub value1: String,
    pub value2: Option<String>,
    pub value3: Option<String>,
    pub value4: String,
    pub value5: i64,
    pub value6: i64,
    pub value7: String,
    pub value8: String,
    pub value9: Option<String>,
    pub value10: String,
    pub value11: i64,
}

pub fn calendar_facts_plan(
    facts: &CalendarFactsInput,
    work: &CalendarPredicate,
    plan: &CalendarPredicate,
) -> Option<PlannedConsumerStatement> {
    let kind = calendar_facts_kind(work, plan)?;
    let mut values = vec![
        json!(facts.value1),
        text(&facts.value2),
        text(&facts.value2),
        text(&facts.value3),
        text(&facts.value3),
        json!(facts.value4),
        json!(facts.value5),
        json!(facts.value6),
        json!(facts.value7),
        json!(facts.value8),
        json!(facts.value8),
        text(&facts.value9),
        text(&facts.value9),
        json!(facts.value10),
        json!(facts.value10),
    ];
    values.extend(work.args.iter().cloned());
    values.extend(plan.args.iter().cloned());
    values.push(json!(facts.value11));
    planned(kind, PlanClass::Read, values)
}

// --- executive-metric-projections.ts -----------------------------------------

/// Scope binds shared by every executive metric read:
/// `[companyId, branchId, branchId, departmentId, departmentId]`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutiveScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl ExecutiveScope {
    fn args(&self) -> Vec<Value> {
        vec![
            json!(self.company_id),
            text(&self.branch_id),
            text(&self.branch_id),
            text(&self.department_id),
            text(&self.department_id),
        ]
    }
}

/// Strict `YYYY-MM-DD` to UTC-midnight epoch milliseconds. The TypeScript
/// `Date.parse` accepted the same shape; an invalid date bound NaN and
/// failed closed downstream, so `None` here is the same closed outcome.
fn date_midnight_ms(date: &str) -> Option<i64> {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = &date[range];
        if !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let year = digits(0..4)?;
    let month = digits(5..7)?;
    let day = digits(8..10)?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let month_days = [31, i32::from(leap) + 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if day < 1 || day > i64::from(month_days[(month - 1) as usize]) {
        return None;
    }
    // Days-from-civil (Howard Hinnant's algorithm), epoch 1970-01-01.
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = if shifted_year >= 0 {
        shifted_year
    } else {
        shifted_year - 399
    } / 400;
    let year_of_era = shifted_year - era * 400;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400_000)
}

/// Closed executive-metric dispatch mirroring the retired bridge: the
/// purchase source contributes either no binds (open) or three binds
/// (enforced); every breakdown except branch/department (and asset for
/// downtime) collapses onto the default label. Any other metric or
/// source shape plans no kind.
pub fn executive_metric_plan(
    metric: &str,
    breakdown: &str,
    source_args: &[Value],
    scope: &ExecutiveScope,
    from_date: &str,
    to_date: &str,
) -> Option<PlannedConsumerStatement> {
    use crate::command_plan::native_read_sql as sql;
    let enforced_suffix = |open: &'static str, enforced: &'static str| match source_args.len() {
        0 => Some(open),
        3 => Some(enforced),
        _ => None,
    };
    let (kind, values) = match metric {
        "open-work-orders" | "blocked-maintenance" => {
            let label = match breakdown {
                "branch" => "branch",
                "department" => "department",
                _ => "default",
            };
            let kind = match (metric, label) {
                ("open-work-orders", "branch") => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_BRANCH,
                    sql::MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_BRANCH,
                ),
                ("open-work-orders", "department") => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEPARTMENT,
                    sql::MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEPARTMENT,
                ),
                ("open-work-orders", _) => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_DEFAULT,
                    sql::MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_ENFORCED_DEFAULT,
                ),
                ("blocked-maintenance", "branch") => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_BRANCH,
                    sql::MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_BRANCH,
                ),
                ("blocked-maintenance", "department") => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEPARTMENT,
                    sql::MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEPARTMENT,
                ),
                _ => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_OPEN_DEFAULT,
                    sql::MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEFAULT,
                ),
            }?;
            let mut values = source_args.to_vec();
            values.extend(scope.args());
            (kind, values)
        }
        "asset-downtime" => {
            let from = date_midnight_ms(from_date)?;
            let to = date_midnight_ms(to_date)? + 86_400_000;
            let kind = match breakdown {
                "asset" => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_ASSET,
                    sql::MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_ASSET,
                ),
                "branch" => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_BRANCH,
                    sql::MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_BRANCH,
                ),
                "department" => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEPARTMENT,
                    sql::MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEPARTMENT,
                ),
                _ => enforced_suffix(
                    sql::MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_DEFAULT,
                    sql::MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_ENFORCED_DEFAULT,
                ),
            }?;
            let mut values = vec![json!(from), json!(to)];
            values.extend(source_args.iter().cloned());
            values.extend(scope.args());
            values.push(json!(to));
            values.push(json!(from));
            (kind, values)
        }
        _ => return None,
    };
    planned(kind, PlanClass::Read, values)
}

// --- attachments-service-facts.ts --------------------------------------------

/// The one attachment target type this owner serves.
pub const ATTACHMENT_TARGET_MAINTENANCE_WORK: &str = "maintenance_work";

/// Owner version guard binds `[targetId, companyId, version]`. Any other
/// target type yields no guard, exactly as the retired fact source did.
pub fn attachment_version_guard(
    target_type: &str,
    target_id: &str,
    company_id: &str,
    version: i64,
) -> Option<PlannedConsumerStatement> {
    if target_type != ATTACHMENT_TARGET_MAINTENANCE_WORK {
        return None;
    }
    planned(
        crate::command_plan::native_read_sql::MAINTENANCE_GD_ATTACHMENT_WORK,
        PlanClass::Guard,
        vec![json!(target_id), json!(company_id), json!(version)],
    )
}

/// Atomic version-step binds `[now, targetId, expectedVersion]`. The
/// retired source returned `null` for unsupported targets before its
/// (unreachable, given the one-element allow-set) 422 branch, so an
/// unsupported target is `None` here as well.
pub fn attachment_version_step(
    target_type: &str,
    target_id: &str,
    expected_version: i64,
    now: i64,
) -> Option<PlannedConsumerStatement> {
    if target_type != ATTACHMENT_TARGET_MAINTENANCE_WORK {
        return None;
    }
    planned(
        crate::command_plan::native_read_sql::MAINTENANCE_WR_ATTACHMENT_WORK_VERSION,
        PlanClass::Write,
        vec![json!(now), json!(target_id), json!(expected_version)],
    )
}

// --- package-obligations.ts --------------------------------------------------

/// One `maintenance_rd_package_facts` row. Field order is the SQL column
/// order and the retired `JSON.stringify` key order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PackageObligationFact {
    pub kind: String,
    pub id: String,
    pub version: i64,
    pub state: String,
    pub pending: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageObligationInput {
    pub company_id: String,
    pub package_id: String,
    pub package_version: i64,
    pub module_id: String,
    pub now: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageObligations {
    pub company_id: String,
    pub package_id: String,
    pub module_id: &'static str,
    pub observed_at: i64,
    pub revision: String,
    pub outstanding: usize,
}

fn package_scope_error() -> BusinessError {
    BusinessError::invalid(
        "MAINTENANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED",
        "Use the locked Maintenance package obligation scope.",
    )
}

/// Scope gate from the retired TypeScript: module `maintenance`, package
/// `assets` / `assets-preventive` / `assets-parts-costs` at version 1, and
/// a non-negative safe observed-at instant (`i64` is always safe here).
pub fn validate_package_obligation_input(
    input: &PackageObligationInput,
) -> Result<(), BusinessError> {
    let valid = input.module_id == "maintenance"
        && matches!(
            input.package_id.as_str(),
            "assets" | "assets-preventive" | "assets-parts-costs"
        )
        && input.package_version == 1
        && input.now >= 0;
    if valid { Ok(()) } else { Err(package_scope_error()) }
}

/// `revision` is the SHA-256 hex of the retired byte string
/// `JSON.stringify({companyId, packageId, packageVersion, facts})`; the
/// object is assembled by hand because a sorted map would reorder keys.
/// `outstanding` counts pending facts. Source locking stays with the
/// caller's unit (`maintenance_lk_package_sources`); the retired
/// transaction-bound source assertion has no stateless equivalent.
pub fn package_obligations(
    input: &PackageObligationInput,
    facts: &[PackageObligationFact],
) -> Result<PackageObligations, BusinessError> {
    validate_package_obligation_input(input)?;
    let facts_json = serde_json::to_string(facts).map_err(|_| package_scope_error())?;
    let payload = format!(
        "{{\"companyId\":{},\"packageId\":{},\"packageVersion\":{},\"facts\":{}}}",
        serde_json::to_string(&input.company_id).map_err(|_| package_scope_error())?,
        serde_json::to_string(&input.package_id).map_err(|_| package_scope_error())?,
        input.package_version,
        facts_json,
    );
    let revision = hex_lower(&Sha256::digest(payload.as_bytes()));
    Ok(PackageObligations {
        company_id: input.company_id.clone(),
        package_id: input.package_id.clone(),
        module_id: "maintenance",
        observed_at: input.now,
        revision,
        outstanding: facts.iter().filter(|fact| fact.pending).count(),
    })
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_plan::native_read_sql as sql;

    fn predicate(where_clause: &str, args: Vec<Value>) -> CalendarPredicate {
        CalendarPredicate {
            where_clause: where_clause.into(),
            args,
        }
    }

    fn facts() -> CalendarFactsInput {
        CalendarFactsInput {
            value1: "company".into(),
            value2: Some("branch".into()),
            value3: None,
            value4: "user".into(),
            value5: 10,
            value6: 20,
            value7: "mine".into(),
            value8: "dept".into(),
            value9: Some("asset".into()),
            value10: "text".into(),
            value11: 7,
        }
    }

    #[test]
    fn calendar_kind_mirrors_closed_predicate_shapes() {
        let true_pred = predicate("TRUE", vec![]);
        assert_eq!(
            calendar_facts_kind(&true_pred, &true_pred),
            Some(sql::MAINTENANCE_RD_CALENDAR_FACTS_TRUE)
        );
        let false_pred = predicate("FALSE", vec![]);
        assert_eq!(
            calendar_facts_kind(&false_pred, &false_pred),
            Some(sql::MAINTENANCE_RD_CALENDAR_FACTS_FALSE)
        );
        let eight = || vec![json!("x"); 8];
        let clock = predicate("s.company_id=? AND asset_source_clock", eight());
        assert_eq!(
            calendar_facts_kind(&clock, &clock),
            Some(sql::MAINTENANCE_RD_CALENDAR_FACTS_ENFORCED)
        );
        let shadow = predicate("s.company_id=? AND TRUE", eight());
        assert_eq!(
            calendar_facts_kind(&shadow, &shadow),
            Some(sql::MAINTENANCE_RD_CALENDAR_FACTS_SHADOW)
        );
        // Mixed or unknown shapes fail closed, as kind '' did in TypeScript.
        assert_eq!(calendar_facts_kind(&true_pred, &false_pred), None);
        assert_eq!(calendar_facts_kind(&clock, &shadow), None);
        assert_eq!(calendar_facts_kind(&predicate("TRUE", eight()), &true_pred), None);
    }

    #[test]
    fn calendar_plan_repeats_retired_bind_order() {
        let work = predicate("TRUE", vec![]);
        let plan = predicate("TRUE", vec![]);
        let planned = calendar_facts_plan(&facts(), &work, &plan).unwrap();
        assert_eq!(planned.statement.kind, sql::MAINTENANCE_RD_CALENDAR_FACTS_TRUE);
        assert_eq!(planned.values.len(), 16);
        assert_eq!(
            planned.values,
            vec![
                json!("company"), json!("branch"), json!("branch"), Value::Null, Value::Null,
                json!("user"), json!(10), json!(20), json!("mine"), json!("dept"), json!("dept"),
                json!("asset"), json!("asset"), json!("text"), json!("text"), json!(7),
            ]
        );
        let eight = |mark: &str| predicate("asset_source_clock", vec![json!(mark); 8]);
        let enforced =
            calendar_facts_plan(&facts(), &eight("w"), &eight("p")).unwrap();
        assert_eq!(enforced.values.len(), 32);
        assert_eq!(enforced.values[15], json!("w"));
        assert_eq!(enforced.values[23], json!("p"));
        assert_eq!(enforced.values[31], json!(7));
    }

    fn scope() -> ExecutiveScope {
        ExecutiveScope {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
        }
    }

    #[test]
    fn executive_metric_kind_mirrors_retired_selection() {
        let open = executive_metric_plan(
            "open-work-orders", "branch", &[], &scope(), "2026-01-15", "2026-01-31",
        )
        .unwrap();
        assert_eq!(
            open.statement.kind,
            sql::MAINTENANCE_RD_EXEC_METRIC_OPEN_WORK_ORDERS_OPEN_BRANCH
        );
        assert_eq!(
            open.values,
            vec![json!("company"), json!("branch"), json!("branch"), Value::Null, Value::Null]
        );
        let enforced_src = vec![json!("a"), json!("b"), json!("c")];
        let blocked = executive_metric_plan(
            "blocked-maintenance", "month", &enforced_src, &scope(), "2026-01-15", "2026-01-31",
        )
        .unwrap();
        assert_eq!(
            blocked.statement.kind,
            sql::MAINTENANCE_RD_EXEC_METRIC_BLOCKED_MAINTENANCE_ENFORCED_DEFAULT
        );
        assert_eq!(blocked.values.len(), 8);
        // Unknown metric or source shape fails closed.
        assert!(
            executive_metric_plan(
                "unknown", "branch", &[], &scope(), "2026-01-15", "2026-01-31"
            )
            .is_none()
        );
        assert!(
            executive_metric_plan(
                "open-work-orders", "branch", &[json!(1)], &scope(), "2026-01-15", "2026-01-31"
            )
            .is_none()
        );
    }

    #[test]
    fn executive_downtime_window_binds_from_to_around_scope() {
        let planned = executive_metric_plan(
            "asset-downtime", "asset", &[], &scope(), "2026-01-15", "2026-01-31",
        )
        .unwrap();
        assert_eq!(
            planned.statement.kind,
            sql::MAINTENANCE_RD_EXEC_METRIC_ASSET_DOWNTIME_OPEN_ASSET
        );
        // 2026-01-15T00:00Z .. 2026-01-31T00:00Z + 1 day, scope, then to/from.
        assert_eq!(planned.values[0], json!(1_768_435_200_000_i64));
        assert_eq!(planned.values[1], json!(1_769_904_000_000_i64));
        assert_eq!(planned.values[7], json!(1_769_904_000_000_i64));
        assert_eq!(planned.values[8], json!(1_768_435_200_000_i64));
        assert!(date_midnight_ms("2026-02-30").is_none());
        assert!(date_midnight_ms("2026/01/15").is_none());
        assert_eq!(date_midnight_ms("1970-01-01"), Some(0));
    }

    #[test]
    fn attachment_facts_serve_only_maintenance_work() {
        let guard = attachment_version_guard("maintenance_work", "w1", "c1", 3).unwrap();
        assert_eq!(guard.statement.kind, sql::MAINTENANCE_GD_ATTACHMENT_WORK);
        assert_eq!(guard.values, vec![json!("w1"), json!("c1"), json!(3)]);
        let step = attachment_version_step("maintenance_work", "w1", 3, 99).unwrap();
        assert_eq!(
            step.statement.kind,
            sql::MAINTENANCE_WR_ATTACHMENT_WORK_VERSION
        );
        assert_eq!(step.values, vec![json!(99), json!("w1"), json!(3)]);
        assert!(attachment_version_guard("asset", "a1", "c1", 1).is_none());
        assert!(attachment_version_step("asset", "a1", 1, 2).is_none());
    }

    fn obligation_input() -> PackageObligationInput {
        PackageObligationInput {
            company_id: "company-1".into(),
            package_id: "assets".into(),
            package_version: 1,
            module_id: "maintenance".into(),
            now: 1_700_000_000_000,
        }
    }

    #[test]
    fn package_obligations_revision_matches_retired_stringify_bytes() {
        let facts = vec![
            PackageObligationFact {
                kind: "work".into(),
                id: "w1".into(),
                version: 2,
                state: "active".into(),
                pending: true,
            },
            PackageObligationFact {
                kind: "preventive-plan".into(),
                id: "p1".into(),
                version: 1,
                state: "cancelled".into(),
                pending: false,
            },
        ];
        let out = package_obligations(&obligation_input(), &facts).unwrap();
        assert_eq!(out.module_id, "maintenance");
        assert_eq!(out.observed_at, 1_700_000_000_000);
        assert_eq!(out.outstanding, 1);
        assert_eq!(
            out.revision,
            "66402fc71692ad5441949aa2c7ccee874022d6d4ff846ec4629d4ffc3b2c2ac2"
        );
    }

    #[test]
    fn package_obligation_scope_rejects_retired_violations() {
        for mutate in [
            |i: &mut PackageObligationInput| i.module_id = "assets".into(),
            |i: &mut PackageObligationInput| i.package_id = "finance".into(),
            |i: &mut PackageObligationInput| i.package_version = 2,
            |i: &mut PackageObligationInput| i.now = -1,
        ] {
            let mut input = obligation_input();
            mutate(&mut input);
            let error = package_obligations(&input, &[]).unwrap_err();
            assert_eq!(error.code, "MAINTENANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED");
        }
        for package in ["assets", "assets-preventive", "assets-parts-costs"] {
            let mut input = obligation_input();
            input.package_id = package.into();
            assert!(package_obligations(&input, &[]).is_ok());
        }
    }
}
