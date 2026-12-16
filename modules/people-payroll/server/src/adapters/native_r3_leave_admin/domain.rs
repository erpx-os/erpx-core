//! Pure types and route rules for the native R3 leave-administration
//! family (`GET|POST .../leave/admin`). The resource set and every
//! per-resource field, default and bound mirror the retained
//! `leaveAdminSchema` discriminated union (zod defaults filled, unknown
//! keys stripped); the `applyAdministration` pure checks split into
//! [`date_range_check`] and [`duplicate_rule_check`] so the command runs
//! them in the retained replay-relative order. Staged writes execute in
//! `postgres`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_KEY: usize = 180;

/// Retained `leaveAdminSchema` resources, in schema order.
pub const ADMIN_RESOURCES: [&str; 7] = [
    "type",
    "calendar",
    "policy",
    "holiday",
    "assignment",
    "assignment_end",
    "adjustment",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveAdminTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveAdminActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
}

impl LeaveAdminActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
}

/// Bounded route-level gate: the body must name one retained resource.
/// Deeper field validation is the command port's retained zod schema.
pub fn admin_resource(body: &Value) -> Option<String> {
    let resource = body.get("resource").and_then(Value::as_str)?;
    ADMIN_RESOURCES
        .contains(&resource)
        .then(|| resource.to_owned())
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

/// Route-level schema failure: the retained route answered the first zod
/// issue message under `VALIDATION_FAILED`.
pub fn validation_failed(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn schema_bad() -> BusinessError {
    validation_failed("Invalid leave administration request.")
}

pub fn not_found_message(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", message)
}

pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn idempotency_conflict() -> BusinessError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

/// Retained `nativePpCommit` key gate: `^[a-zA-Z0-9:_.-]{8,180}$`.
pub fn command_key_required() -> BusinessError {
    invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

pub fn valid_command_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

/// Retained `requirePermission(actor, 'leave.policy.manage')` surface
/// behind `POST .../leave/admin` (the purchase wrapper's first gate).
pub fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

/// Retained `requireCompanyAuthority(actor, 'leave.policy.manage')` surface
/// behind `GET .../leave/admin`.
pub fn company_authority_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_AUTHORITY_REQUIRED",
        "A company-authorized HR administrator or owner is required.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_LEAVE_ADMIN_UNAVAILABLE",
        "The native People Payroll leave administration service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_LEAVE_ADMIN_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn valid_origin(origin: &str) -> bool {
    origin.starts_with("https://")
        && origin.len() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

/// Retained `leaveEvidencePurposes`.
pub const EVIDENCE_PURPOSES: [&str; 2] = ["medical_certificate", "leave_supporting_photo"];
/// Retained policy-rule `grantKind` enum.
pub const GRANT_KINDS: [&str; 4] = ["annual", "period", "accrual", "untracked"];
/// Retained policy-rule `accrualPeriod` enum.
pub const ACCRUAL_PERIODS: [&str; 3] = ["monthly", "quarterly", "annual"];
/// Retained policy-rule `evidenceDueStage` enum.
pub const EVIDENCE_DUE_STAGES: [&str; 2] = ["before_submit", "before_final_approval"];

#[derive(Clone, Debug, PartialEq)]
pub struct PolicyRuleInput {
    pub leave_type_id: String,
    pub grant_kind: String,
    pub grant_units: f64,
    pub accrual_units: f64,
    pub accrual_period: Option<String>,
    pub carryover_limit: Option<f64>,
    pub employee_eligible: bool,
    pub contractor_eligible: bool,
    pub evidence_purpose: Option<String>,
    pub evidence_min_units: Option<f64>,
    pub evidence_min_count: i64,
    pub evidence_due_stage: String,
    pub evidence_grace_days: i64,
    pub evidence_note: String,
}

/// Schema-validated `leaveAdminSchema` output (zod defaults filled).
#[derive(Clone, Debug, PartialEq)]
pub enum AdminInput {
    Type {
        code: String,
        name: String,
        description: String,
        tracked: bool,
        evidence_after_units: Option<f64>,
        evidence_note: String,
    },
    Calendar {
        name: String,
        timezone: String,
    },
    Policy {
        policy_key: String,
        version: i64,
        name: String,
        effective_from: String,
        effective_to: Option<String>,
        timezone: String,
        workweek: Vec<i64>,
        allow_negative: bool,
        rules: Vec<PolicyRuleInput>,
    },
    Holiday {
        calendar_id: String,
        date: String,
        name: String,
    },
    Assignment {
        engagement_id: String,
        policy_version_id: String,
        calendar_id: Option<String>,
        effective_from: String,
        effective_to: Option<String>,
    },
    AssignmentEnd {
        id: String,
        expected_version: i64,
        effective_to: String,
    },
    Adjustment {
        engagement_id: String,
        leave_type_id: String,
        units: f64,
        effective_date: String,
        note: String,
    },
}

impl AdminInput {
    pub fn resource(&self) -> &'static str {
        match self {
            Self::Type { .. } => "type",
            Self::Calendar { .. } => "calendar",
            Self::Policy { .. } => "policy",
            Self::Holiday { .. } => "holiday",
            Self::Assignment { .. } => "assignment",
            Self::AssignmentEnd { .. } => "assignment_end",
            Self::Adjustment { .. } => "adjustment",
        }
    }

    /// Retained timezone gate surface: only `calendar`/`policy` carry one.
    pub fn timezone(&self) -> Option<&str> {
        match self {
            Self::Calendar { timezone, .. } | Self::Policy { timezone, .. } => Some(timezone),
            _ => None,
        }
    }

    /// The parsed input exactly as retained replay/commit fingerprint it
    /// (defaults filled, unknown keys stripped).
    pub fn normalized_json(&self) -> Value {
        match self {
            Self::Type {
                code,
                name,
                description,
                tracked,
                evidence_after_units,
                evidence_note,
            } => json!({
                "resource": "type", "code": code, "name": name,
                "description": description, "tracked": tracked,
                "evidenceAfterUnits": evidence_after_units, "evidenceNote": evidence_note,
            }),
            Self::Calendar { name, timezone } => json!({
                "resource": "calendar", "name": name, "timezone": timezone,
            }),
            Self::Policy {
                policy_key,
                version,
                name,
                effective_from,
                effective_to,
                timezone,
                workweek,
                allow_negative,
                rules,
            } => json!({
                "resource": "policy", "policyKey": policy_key, "version": version,
                "name": name, "effectiveFrom": effective_from, "effectiveTo": effective_to,
                "timezone": timezone, "workweek": workweek, "allowNegative": allow_negative,
                "rules": rules.iter().map(|rule| json!({
                    "leaveTypeId": rule.leave_type_id, "grantKind": rule.grant_kind,
                    "grantUnits": rule.grant_units, "accrualUnits": rule.accrual_units,
                    "accrualPeriod": rule.accrual_period, "carryoverLimit": rule.carryover_limit,
                    "employeeEligible": rule.employee_eligible,
                    "contractorEligible": rule.contractor_eligible,
                    "evidencePurpose": rule.evidence_purpose,
                    "evidenceMinUnits": rule.evidence_min_units,
                    "evidenceMinCount": rule.evidence_min_count,
                    "evidenceDueStage": rule.evidence_due_stage,
                    "evidenceGraceDays": rule.evidence_grace_days,
                    "evidenceNote": rule.evidence_note,
                })).collect::<Vec<Value>>(),
            }),
            Self::Holiday {
                calendar_id,
                date,
                name,
            } => json!({
                "resource": "holiday", "calendarId": calendar_id, "date": date, "name": name,
            }),
            Self::Assignment {
                engagement_id,
                policy_version_id,
                calendar_id,
                effective_from,
                effective_to,
            } => json!({
                "resource": "assignment", "engagementId": engagement_id,
                "policyVersionId": policy_version_id, "calendarId": calendar_id,
                "effectiveFrom": effective_from, "effectiveTo": effective_to,
            }),
            Self::AssignmentEnd {
                id,
                expected_version,
                effective_to,
            } => json!({
                "resource": "assignment_end", "id": id,
                "expectedVersion": expected_version, "effectiveTo": effective_to,
            }),
            Self::Adjustment {
                engagement_id,
                leave_type_id,
                units,
                effective_date,
                note,
            } => json!({
                "resource": "adjustment", "engagementId": engagement_id,
                "leaveTypeId": leave_type_id, "units": units,
                "effectiveDate": effective_date, "note": note,
            }),
        }
    }
}

fn chars_ok(value: &str, min: usize, max: usize) -> bool {
    let count = value.chars().count();
    (min..=max).contains(&count)
}

fn field<'a>(body: &'a Value, key: &str) -> Result<&'a Value, BusinessError> {
    body.as_object()
        .and_then(|object| object.get(key))
        .ok_or_else(schema_bad)
}

fn text(body: &Value, key: &str, min: usize, max: usize) -> Result<String, BusinessError> {
    let value = field(body, key)?
        .as_str()
        .filter(|value| chars_ok(value, min, max))
        .ok_or_else(schema_bad)?;
    Ok(value.to_owned())
}

fn text_or(body: &Value, key: &str, max: usize, default: &str) -> Result<String, BusinessError> {
    match body.get(key) {
        None => Ok(default.to_owned()),
        Some(value) => value
            .as_str()
            .filter(|value| chars_ok(value, 0, max))
            .map(str::to_owned)
            .ok_or_else(schema_bad),
    }
}

fn bool_or(body: &Value, key: &str, default: bool) -> Result<bool, BusinessError> {
    match body.get(key) {
        None => Ok(default),
        Some(value) => value.as_bool().ok_or_else(schema_bad),
    }
}

fn int_value(value: &Value) -> Option<i64> {
    if let Some(int) = value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|u| i64::try_from(u).ok()))
    {
        return Some(int);
    }
    let float = value.as_f64()?;
    if float.is_finite()
        && float.fract() == 0.0
        && float >= i64::MIN as f64
        && float <= i64::MAX as f64
    {
        Some(float as i64)
    } else {
        None
    }
}

fn int_or(body: &Value, key: &str, default: i64) -> Result<i64, BusinessError> {
    match body.get(key) {
        None => Ok(default),
        Some(value) => int_value(value).ok_or_else(schema_bad),
    }
}

fn positive_int(body: &Value, key: &str) -> Result<i64, BusinessError> {
    let value = field(body, key)?;
    int_value(value)
        .filter(|value| *value > 0)
        .ok_or_else(schema_bad)
}

fn number(body: &Value, key: &str) -> Result<f64, BusinessError> {
    field(body, key)?
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(schema_bad)
}

fn number_or(body: &Value, key: &str, default: f64) -> Result<f64, BusinessError> {
    match body.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_f64()
            .filter(|value| value.is_finite())
            .ok_or_else(schema_bad),
    }
}

fn opt_number(body: &Value, key: &str) -> Result<Option<f64>, BusinessError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| value.is_finite())
            .map(Some)
            .ok_or_else(schema_bad),
    }
}

fn opt_text(body: &Value, key: &str) -> Result<Option<String>, BusinessError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|value| chars_ok(value, 1, usize::MAX))
            .map(|value| Some(value.to_owned()))
            .ok_or_else(schema_bad),
    }
}

fn enum_text<'a>(value: Option<&'a str>, allowed: &[&str]) -> Result<String, BusinessError> {
    value
        .filter(|value| allowed.contains(value))
        .map(str::to_owned)
        .ok_or_else(schema_bad)
}

fn iso_field(body: &Value, key: &str) -> Result<String, BusinessError> {
    let value = text(body, key, 10, 10)?;
    if valid_iso_date(&value) {
        Ok(value)
    } else {
        Err(schema_bad())
    }
}

fn opt_iso_field(body: &Value, key: &str) -> Result<Option<String>, BusinessError> {
    match opt_text(body, key)? {
        None => Ok(None),
        Some(value) if valid_iso_date(&value) => Ok(Some(value)),
        Some(_) => Err(schema_bad()),
    }
}

fn parse_rule(value: &Value) -> Result<PolicyRuleInput, BusinessError> {
    if !value.is_object() {
        return Err(schema_bad());
    }
    let grant_units = number_or(value, "grantUnits", 0.0)?;
    let accrual_units = number_or(value, "accrualUnits", 0.0)?;
    if grant_units < 0.0 || accrual_units < 0.0 {
        return Err(schema_bad());
    }
    let carryover_limit = opt_number(value, "carryoverLimit")?;
    if carryover_limit.is_some_and(|value| value < 0.0) {
        return Err(schema_bad());
    }
    let evidence_min_units = opt_number(value, "evidenceMinUnits")?;
    if evidence_min_units.is_some_and(|value| !(value > 0.0 && value <= 365.0)) {
        return Err(schema_bad());
    }
    let evidence_min_count = int_or(value, "evidenceMinCount", 0)?;
    if !(0..=100).contains(&evidence_min_count) {
        return Err(schema_bad());
    }
    let evidence_grace_days = int_or(value, "evidenceGraceDays", 0)?;
    if !(0..=365).contains(&evidence_grace_days) {
        return Err(schema_bad());
    }
    let evidence_note = match value.get("evidenceNote") {
        None => String::new(),
        Some(raw) => {
            let trimmed = raw.as_str().map(str::trim).ok_or_else(schema_bad)?;
            if !chars_ok(trimmed, 0, 500) {
                return Err(schema_bad());
            }
            trimmed.to_owned()
        }
    };
    let evidence_purpose = match value.get("evidencePurpose") {
        None | Some(Value::Null) => None,
        Some(raw) => Some(enum_text(raw.as_str(), &EVIDENCE_PURPOSES)?),
    };
    let rule = PolicyRuleInput {
        leave_type_id: text(value, "leaveTypeId", 1, usize::MAX)?,
        grant_kind: enum_text(field(value, "grantKind")?.as_str(), &GRANT_KINDS)?,
        grant_units,
        accrual_units,
        accrual_period: match value.get("accrualPeriod") {
            None | Some(Value::Null) => None,
            Some(raw) => Some(enum_text(raw.as_str(), &ACCRUAL_PERIODS)?),
        },
        carryover_limit,
        employee_eligible: bool_or(value, "employeeEligible", true)?,
        contractor_eligible: bool_or(value, "contractorEligible", false)?,
        evidence_purpose,
        evidence_min_units,
        evidence_min_count,
        evidence_due_stage: match value.get("evidenceDueStage") {
            None => "before_final_approval".to_owned(),
            Some(raw) => enum_text(raw.as_str(), &EVIDENCE_DUE_STAGES)?,
        },
        evidence_grace_days,
        evidence_note,
    };
    let configured = rule.evidence_purpose.is_some()
        || rule.evidence_min_units.is_some()
        || rule.evidence_min_count > 0;
    if configured
        && (rule.evidence_purpose.is_none()
            || rule.evidence_min_units.is_none()
            || rule.evidence_min_count < 1)
    {
        return Err(validation_failed(
            "Evidence rules need a purpose, minimum leave units, and at least one required file.",
        ));
    }
    Ok(rule)
}

/// Retained `applyAdministration` date check, run after replay.
pub fn date_range_check(input: &AdminInput) -> Result<(), BusinessError> {
    let (from, to) = match input {
        AdminInput::Policy {
            effective_from,
            effective_to,
            ..
        }
        | AdminInput::Assignment {
            effective_from,
            effective_to,
            ..
        } => (effective_from, effective_to),
        _ => return Ok(()),
    };
    if to.as_ref().is_some_and(|to| to < from) {
        return Err(invalid(
            "LEAVE_DATE_RANGE",
            "Effective end must not precede the start.",
        ));
    }
    Ok(())
}

/// Retained `applyAdministration` duplicate-rule check, run after the
/// timezone gate.
pub fn duplicate_rule_check(input: &AdminInput) -> Result<(), BusinessError> {
    if let AdminInput::Policy { rules, .. } = input {
        let mut seen = std::collections::HashSet::new();
        if rules
            .iter()
            .any(|rule| !seen.insert(rule.leave_type_id.as_str()))
        {
            return Err(invalid(
                "LEAVE_RULE_DUPLICATE",
                "Use one rule per leave type in this policy.",
            ));
        }
    }
    Ok(())
}

/// Full `leaveAdminSchema` mirror: defaults filled, bounds and enums
/// enforced, evidence-rule completeness refined. The accrual-shape check
/// stays with the command (it interleaves with per-rule existence reads).
pub fn parse_admin_input(body: &Value) -> Result<AdminInput, BusinessError> {
    let resource = admin_resource(body).ok_or_else(schema_bad)?;
    match resource.as_str() {
        "type" => {
            let evidence_after_units = opt_number(body, "evidenceAfterUnits")?;
            if evidence_after_units.is_some_and(|value| value <= 0.0) {
                return Err(schema_bad());
            }
            Ok(AdminInput::Type {
                code: text(body, "code", 1, 40)?,
                name: text(body, "name", 1, 100)?,
                description: text_or(body, "description", 500, "")?,
                tracked: bool_or(body, "tracked", true)?,
                evidence_after_units,
                evidence_note: text_or(body, "evidenceNote", 500, "")?,
            })
        }
        "calendar" => Ok(AdminInput::Calendar {
            name: text(body, "name", 1, 100)?,
            timezone: text(body, "timezone", 1, 80)?,
        }),
        "policy" => {
            let raw_rules = field(body, "rules")?
                .as_array()
                .filter(|rules| !rules.is_empty())
                .ok_or_else(schema_bad)?;
            let rules = raw_rules
                .iter()
                .map(parse_rule)
                .collect::<Result<Vec<_>, _>>()?;
            let raw_workweek = field(body, "workweek")?
                .as_array()
                .filter(|days| !days.is_empty())
                .ok_or_else(schema_bad)?;
            let mut workweek = Vec::with_capacity(raw_workweek.len());
            for day in raw_workweek {
                let day = int_value(day)
                    .filter(|day| (1..=7).contains(day))
                    .ok_or_else(schema_bad)?;
                workweek.push(day);
            }
            Ok(AdminInput::Policy {
                policy_key: text(body, "policyKey", 1, 80)?,
                version: positive_int(body, "version")?,
                name: text(body, "name", 1, 100)?,
                effective_from: iso_field(body, "effectiveFrom")?,
                effective_to: opt_iso_field(body, "effectiveTo")?,
                timezone: text(body, "timezone", 1, 80)?,
                workweek,
                allow_negative: bool_or(body, "allowNegative", false)?,
                rules,
            })
        }
        "holiday" => Ok(AdminInput::Holiday {
            calendar_id: text(body, "calendarId", 1, usize::MAX)?,
            date: iso_field(body, "date")?,
            name: text(body, "name", 1, 100)?,
        }),
        "assignment" => Ok(AdminInput::Assignment {
            engagement_id: text(body, "engagementId", 1, usize::MAX)?,
            policy_version_id: text(body, "policyVersionId", 1, usize::MAX)?,
            calendar_id: opt_text(body, "calendarId")?,
            effective_from: iso_field(body, "effectiveFrom")?,
            effective_to: opt_iso_field(body, "effectiveTo")?,
        }),
        "assignment_end" => Ok(AdminInput::AssignmentEnd {
            id: text(body, "id", 1, usize::MAX)?,
            expected_version: positive_int(body, "expectedVersion")?,
            effective_to: iso_field(body, "effectiveTo")?,
        }),
        _ => {
            let units = number(body, "units")?;
            if !(-365.0..=365.0).contains(&units) || units == 0.0 {
                return Err(schema_bad());
            }
            Ok(AdminInput::Adjustment {
                engagement_id: text(body, "engagementId", 1, usize::MAX)?,
                leave_type_id: text(body, "leaveTypeId", 1, usize::MAX)?,
                units,
                effective_date: iso_field(body, "effectiveDate")?,
                note: text(body, "note", 1, 500)?,
            })
        }
    }
}

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Strict `YYYY-MM-DD` calendar date (retained `z.iso.date()`).
pub fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let year = value[..4].parse::<i64>().unwrap_or(-1);
    let month = value[5..7].parse::<i64>().unwrap_or(0);
    let day = value[8..10].parse::<i64>().unwrap_or(0);
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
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

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn format_iso(days: i64) -> String {
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Retained `addLeaveDays(iso, delta)` for validated ISO dates.
pub fn add_days(iso: &str, delta: i64) -> String {
    if !valid_iso_date(iso) {
        return iso.to_owned();
    }
    let year = iso[..4].parse::<i64>().unwrap_or(0);
    let month = iso[5..7].parse::<i64>().unwrap_or(1);
    let day = iso[8..10].parse::<i64>().unwrap_or(1);
    format_iso(days_from_civil(year, month, day) + delta)
}

/// UTC ISO date of an epoch-millis instant (retained
/// `new Date(now).toISOString().slice(0, 10)`).
pub fn iso_from_ms(now_ms: i64) -> String {
    format_iso(now_ms.div_euclid(86_400_000))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resource_gate_matches_the_retained_union() {
        assert_eq!(
            admin_resource(&json!({"resource": "assignment_end"})).as_deref(),
            Some("assignment_end")
        );
        assert_eq!(
            admin_resource(&json!({"resource": "policy"})).as_deref(),
            Some("policy")
        );
        assert_eq!(admin_resource(&json!({"resource": "bogus"})), None);
        assert_eq!(admin_resource(&json!({})), None);
        assert_eq!(admin_resource(&json!({"resource": 7})), None);
    }

    #[test]
    fn bounds_are_pure() {
        assert!(valid_id("co-1"));
        assert!(!valid_slug("Acme"));
        assert!(valid_origin("https://acme.test"));
    }

    fn policy(rules: Value) -> Value {
        json!({
            "resource": "policy", "policyKey": "std", "version": 1, "name": "Standard",
            "effectiveFrom": "2027-01-01", "timezone": "Asia/Bangkok",
            "workweek": [1, 2, 3, 4, 5], "rules": rules,
        })
    }

    #[test]
    fn schema_defaults_fill_like_zod() {
        let input = parse_admin_input(&json!({
            "resource": "type", "code": "annual", "name": "Annual",
        }))
        .unwrap();
        assert_eq!(input.resource(), "type");
        assert_eq!(input.normalized_json()["tracked"], json!(true));
        assert_eq!(input.normalized_json()["description"], json!(""));
        assert_eq!(input.normalized_json()["evidenceAfterUnits"], Value::Null);

        let rule = json!({"leaveTypeId": "t-1", "grantKind": "annual"});
        let input = parse_admin_input(&policy(json!([rule]))).unwrap();
        let normalized = input.normalized_json();
        assert_eq!(normalized["allowNegative"], json!(false));
        assert_eq!(normalized["effectiveTo"], Value::Null);
        let rule = &normalized["rules"][0];
        assert_eq!(rule["grantUnits"], json!(0.0));
        assert_eq!(rule["employeeEligible"], json!(true));
        assert_eq!(rule["contractorEligible"], json!(false));
        assert_eq!(rule["evidenceDueStage"], json!("before_final_approval"));
        assert_eq!(rule["evidenceMinCount"], json!(0));
    }

    #[test]
    fn schema_rejects_malformed_fields() {
        for body in [
            json!({"resource": "calendar", "name": "H"}),
            json!({"resource": "calendar", "name": "H", "timezone": ""}),
            json!({"resource": "type", "code": "", "name": "Annual"}),
            json!({"resource": "type", "code": "annual", "name": "Annual", "tracked": "yes"}),
            json!({"resource": "adjustment", "engagementId": "e1", "leaveTypeId": "t1", "units": 0, "effectiveDate": "2027-01-01", "note": "fix"}),
            json!({"resource": "adjustment", "engagementId": "e1", "leaveTypeId": "t1", "units": 366, "effectiveDate": "2027-01-01", "note": "fix"}),
            json!({"resource": "holiday", "calendarId": "c1", "date": "2027-02-29", "name": "Day"}),
            json!({"resource": "holiday", "calendarId": "c1", "date": "2027-1-01", "name": "Day"}),
            json!({"resource": "assignment_end", "id": "a1", "expectedVersion": 0, "effectiveTo": "2027-01-01"}),
            policy(json!([{"leaveTypeId": "t1", "grantKind": "bogus"}])),
            policy(json!([])),
        ] {
            assert_eq!(
                parse_admin_input(&body).unwrap_err().code,
                "VALIDATION_FAILED",
                "{body}"
            );
        }
        let bad_workweek = json!({
            "resource": "policy", "policyKey": "std", "version": 1, "name": "S",
            "effectiveFrom": "2027-01-01", "timezone": "UTC", "workweek": [8],
            "rules": [{"leaveTypeId": "t1", "grantKind": "annual"}],
        });
        assert!(parse_admin_input(&bad_workweek).is_err());
        let bad_version = json!({
            "resource": "policy", "policyKey": "std", "version": 1.5, "name": "S",
            "effectiveFrom": "2027-01-01", "timezone": "UTC", "workweek": [1],
            "rules": [{"leaveTypeId": "t1", "grantKind": "annual"}],
        });
        assert!(parse_admin_input(&bad_version).is_err());
    }

    #[test]
    fn evidence_rule_completeness_matches_super_refine() {
        let incomplete = policy(json!([{
            "leaveTypeId": "t1", "grantKind": "annual",
            "evidencePurpose": "medical_certificate",
        }]));
        assert_eq!(
            parse_admin_input(&incomplete).unwrap_err().message,
            "Evidence rules need a purpose, minimum leave units, and at least one required file."
        );
        let complete = policy(json!([{
            "leaveTypeId": "t1", "grantKind": "annual",
            "evidencePurpose": "medical_certificate", "evidenceMinUnits": 2,
            "evidenceMinCount": 1, "evidenceNote": "  note  ",
        }]));
        let input = parse_admin_input(&complete).unwrap();
        assert_eq!(
            input.normalized_json()["rules"][0]["evidenceNote"],
            json!("note")
        );
        let unconfigured = policy(json!([{"leaveTypeId": "t1", "grantKind": "untracked"}]));
        assert!(parse_admin_input(&unconfigured).is_ok());
    }

    #[test]
    fn pure_apply_checks_keep_retained_codes() {
        let reversed = parse_admin_input(&json!({
            "resource": "assignment", "engagementId": "e1", "policyVersionId": "p1",
            "effectiveFrom": "2027-02-01", "effectiveTo": "2027-01-01",
        }))
        .unwrap();
        assert_eq!(
            date_range_check(&reversed).unwrap_err().code,
            "LEAVE_DATE_RANGE"
        );
        let dup = parse_admin_input(&policy(json!([
            {"leaveTypeId": "t1", "grantKind": "annual"},
            {"leaveTypeId": "t1", "grantKind": "period"},
        ])))
        .unwrap();
        assert_eq!(
            duplicate_rule_check(&dup).unwrap_err().code,
            "LEAVE_RULE_DUPLICATE"
        );
        // Accrual shape stays a command-level check after existence reads.
        let accrual = parse_admin_input(&policy(json!([{
            "leaveTypeId": "t1", "grantKind": "accrual", "accrualUnits": 0,
        }])))
        .unwrap();
        assert!(duplicate_rule_check(&accrual).is_ok());
    }

    #[test]
    fn calendar_math_matches_js_dates() {
        assert_eq!(add_days("2027-01-01", -1), "2026-12-31");
        assert_eq!(add_days("2028-02-28", 1), "2028-02-29");
        assert_eq!(add_days("2027-02-28", 1), "2027-03-01");
        assert_eq!(add_days("2027-12-31", 1), "2028-01-01");
        assert_eq!(iso_from_ms(0), "1970-01-01");
        assert_eq!(iso_from_ms(1_800_000_000_000), "2027-01-15");
        assert!(valid_iso_date("2028-02-29"));
        assert!(!valid_iso_date("2027-02-29"));
        assert!(!valid_iso_date("2027-13-01"));
        assert!(valid_command_key("k1-k2_k3.k4:k5"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("has space ok"));
    }
}
