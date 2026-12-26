//! Pure DTOs, schema parses and invariants for the native R3 people core
//! writes (Table D D28-D34): person create, engagement create / pay-group /
//! transition, compensation create / transition, pay-group create. No
//! `sqlx`, no `axum`, no I/O. PostgreSQL execution lives in `postgres`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_CORE_WRITES_REQUEST_INVALID",
        "Use one bounded Company identity.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_CORE_WRITES_UNAVAILABLE",
        "The native People Payroll core write service is unavailable.",
    )
}

pub fn write_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_CORE_WRITES_WRITE_UNAVAILABLE",
        "The native People Payroll core write service is unavailable.",
    )
}

/// Bounded identity validation (same bound as the country-packs slice).
pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

/// Holding slugs are lowercase path segments only.
pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Retained `BusinessRuleError(422, "VALIDATION_FAILED", firstIssue)`
/// transport for schema failures (`parsed()` in the retained handler).
pub fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

pub fn unprocessable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

pub fn valid_command_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'.' || b == b'-')
}

/// Gateway work-context actor for the seven writes (the
/// `x-erpx-context-*` header shape the sibling slices consume). `beta`
/// mirrors the retained `WorkContext.beta` gate on engagement transitions:
/// the header wins, otherwise the roster-slice `beta` permission proxy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoreWriteActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub beta: bool,
}

impl CoreWriteActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    /// Retained `samePerson(actor, userId)`: direct user-id equality arm
    /// only (same deviation as the sibling slices; the gateway actor
    /// carries no `iam.personUserIds` list).
    pub fn same_person(&self, user_id: Option<&str>) -> bool {
        user_id == Some(self.user_id.as_str())
    }

    pub fn authority_json(&self) -> String {
        serde_json::json!({
            "role": self.role,
            "assignmentId": self.assignment_id,
            "companyId": self.company_id,
            "branchId": self.branch_id,
            "departmentId": self.department_id,
        })
        .to_string()
    }
}

pub fn require_permission(actor: &CoreWriteActor, permission: &str) -> Result<(), BusinessError> {
    if actor.has(permission) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

// ---- shared zod-mirror helpers -------------------------------------------

fn object(
    input: &serde_json::Value,
) -> Result<&serde_json::Map<String, serde_json::Value>, BusinessError> {
    input
        .as_object()
        .ok_or_else(|| validation("Request body must be an object."))
}

fn req_str<'a>(
    obj: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<&'a str, BusinessError> {
    obj.get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            validation(match key {
                "legalName" => "legalName is required.",
                "countryCode" => "countryCode is required.",
                "personId" => "personId is required.",
                "workerType" => "workerType is required.",
                "employmentType" => "employmentType is required.",
                "startDate" => "startDate is required.",
                "jobTitle" => "jobTitle is required.",
                "currency" => "currency is required.",
                "engagementId" => "engagementId is required.",
                "effectiveFrom" => "effectiveFrom is required.",
                "payFrequency" => "payFrequency is required.",
                "name" => "name is required.",
                "frequency" => "frequency is required.",
                "status" => "status is required.",
                _ => "A required string field is missing.",
            })
        })
}

fn opt_str<'a>(
    obj: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<Option<&'a str>, BusinessError> {
    match obj.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(validation(
            "A nullable string field must be a string or null.",
        )),
    }
}

fn trimmed(
    value: &str,
    min: usize,
    max: usize,
    label: &'static str,
) -> Result<String, BusinessError> {
    let text = value.trim().to_owned();
    let count = text.chars().count();
    if count < min {
        return Err(validation(match label {
            "legalName" => "legalName must contain at least 1 character(s).",
            _ => "A trimmed field is too short.",
        }));
    }
    if count > max {
        return Err(validation("A trimmed field is too long."));
    }
    Ok(text)
}

fn upper_code(value: &str, len: usize) -> Result<String, BusinessError> {
    if value.chars().count() != len {
        return Err(validation(if len == 2 {
            "countryCode must contain exactly 2 character(s)."
        } else {
            "currency must contain exactly 3 character(s)."
        }));
    }
    Ok(value.to_uppercase())
}

fn js_integer(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                return Some(integer);
            }
            if let Some(unsigned) = number.as_u64() {
                return i64::try_from(unsigned).ok();
            }
            let float = number.as_f64()?;
            if float.is_finite()
                && float.fract() == 0.0
                && float >= i64::MIN as f64
                && float <= i64::MAX as f64
            {
                return Some(float as i64);
            }
            None
        }
        _ => None,
    }
}

fn req_positive_int(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<i64, BusinessError> {
    obj.get(key)
        .and_then(js_integer)
        .filter(|value| *value > 0)
        .ok_or_else(|| validation("expectedVersion must be a positive integer."))
}

fn js_number(value: &serde_json::Value) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite())
}

/// `z.string().date()`: `YYYY-MM-DD` and a real calendar date.
pub fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digit = |index: usize| bytes[index].is_ascii_digit();
    if !(0..4).all(digit) || !(5..7).all(digit) || !(8..10).all(digit) {
        return false;
    }
    let year: i32 = value[0..4].parse().unwrap_or(-1);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ][(month - 1) as usize];
    day <= days
}

fn date_field(value: &str) -> Result<String, BusinessError> {
    if valid_date(value) {
        Ok(value.to_owned())
    } else {
        Err(validation("A date field must be a valid YYYY-MM-DD date."))
    }
}

fn email_field(value: &str) -> Result<String, BusinessError> {
    let parts: Vec<&str> = value.split('@').collect();
    let ok = parts.len() == 2
        && !parts[0].is_empty()
        && !parts[1].is_empty()
        && !value.bytes().any(|b| b.is_ascii_whitespace())
        && parts[1].contains('.');
    if ok {
        Ok(value.to_owned())
    } else {
        Err(validation("email must be a valid email address."))
    }
}

fn amount_field(value: &str) -> bool {
    let (whole, frac) = match value.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.is_none_or(|frac| {
            (1..=6).contains(&frac.len()) && frac.bytes().all(|b| b.is_ascii_digit())
        })
}

/// `createPersonSchema` (`domain/people-payroll.ts:9-16`). `userId` is
/// `z.never().optional()`: any present value fails validation, so the
/// retained insert always binds a null user id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreatePersonInput {
    pub legal_name: String,
    pub preferred_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub country_code: String,
}

impl CreatePersonInput {
    pub fn input_value(&self) -> serde_json::Value {
        let mut map = serde_json::json!({
            "legalName": self.legal_name,
            "countryCode": self.country_code,
        });
        if let Some(value) = &self.preferred_name {
            map["preferredName"] = serde_json::Value::String(value.clone());
        }
        if let Some(value) = &self.email {
            map["email"] = serde_json::Value::String(value.clone());
        }
        if let Some(value) = &self.phone {
            map["phone"] = serde_json::Value::String(value.clone());
        }
        map
    }
}

pub fn parse_create_person(input: &serde_json::Value) -> Result<CreatePersonInput, BusinessError> {
    let obj = object(input)?;
    if obj.contains_key("userId") {
        return Err(validation("userId is not accepted when creating a person."));
    }
    let legal_name = trimmed(req_str(obj, "legalName")?, 1, 200, "legalName")?;
    let preferred_name = match obj.get("preferredName") {
        None => None,
        Some(serde_json::Value::String(text)) => Some(trimmed(text, 0, 160, "preferredName")?),
        Some(_) => return Err(validation("preferredName must be a string.")),
    };
    let email = match obj.get("email") {
        None => None,
        Some(serde_json::Value::String(text)) => Some(email_field(text)?),
        Some(_) => return Err(validation("email must be a valid email address.")),
    };
    let phone = match obj.get("phone") {
        None => None,
        Some(serde_json::Value::String(text)) => Some(trimmed(text, 0, 60, "phone")?),
        Some(_) => return Err(validation("phone must be a string.")),
    };
    let country_code = upper_code(req_str(obj, "countryCode")?, 2)?;
    Ok(CreatePersonInput {
        legal_name,
        preferred_name,
        email,
        phone,
        country_code,
    })
}

/// Retained create result (`application/people-payroll.ts:719`), field
/// order pinned to the TS object literal.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CreatePersonResult {
    pub id: String,
    #[serde(rename = "legalName")]
    pub legal_name: String,
    pub status: String,
    pub version: i64,
}

/// `createEngagementSchema` (`domain/people-payroll.ts:17-29`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreateEngagementInput {
    pub person_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub worker_type: String,
    pub employment_type: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub manager_person_id: Option<String>,
    pub job_title: String,
    pub currency: String,
    pub pay_group_id: Option<String>,
}

impl CreateEngagementInput {
    pub fn input_value(&self) -> serde_json::Value {
        let mut map = serde_json::json!({
            "personId": self.person_id,
            "workerType": self.worker_type,
            "employmentType": self.employment_type,
            "startDate": self.start_date,
            "jobTitle": self.job_title,
            "currency": self.currency,
            "branchId": self.branch_id,
            "departmentId": self.department_id,
            "endDate": self.end_date,
            "managerPersonId": self.manager_person_id,
            "payGroupId": self.pay_group_id,
        });
        map["branchId"] = opt_value(&self.branch_id);
        map["departmentId"] = opt_value(&self.department_id);
        map["endDate"] = opt_value(&self.end_date);
        map["managerPersonId"] = opt_value(&self.manager_person_id);
        map["payGroupId"] = opt_value(&self.pay_group_id);
        map
    }
}

fn opt_value(value: &Option<String>) -> serde_json::Value {
    match value {
        Some(text) => serde_json::Value::String(text.clone()),
        None => serde_json::Value::Null,
    }
}

pub fn parse_create_engagement(
    input: &serde_json::Value,
) -> Result<CreateEngagementInput, BusinessError> {
    let obj = object(input)?;
    let person_id = req_str(obj, "personId")?.to_owned();
    if person_id.is_empty() {
        return Err(validation("personId must contain at least 1 character(s)."));
    }
    let worker_type = req_str(obj, "workerType")?.to_owned();
    if !matches!(worker_type.as_str(), "employee" | "contractor") {
        return Err(validation(
            "workerType must be one of employee, contractor.",
        ));
    }
    let employment_type = req_str(obj, "employmentType")?.to_owned();
    if !matches!(
        employment_type.as_str(),
        "salaried" | "daily" | "hourly" | "shift" | "contractor"
    ) {
        return Err(validation(
            "employmentType must be one of salaried, daily, hourly, shift, contractor.",
        ));
    }
    let start_date = date_field(req_str(obj, "startDate")?)?;
    let end_date = match opt_str(obj, "endDate")? {
        None => None,
        Some(text) => Some(date_field(text)?),
    };
    let job_title = trimmed(req_str(obj, "jobTitle")?, 1, 160, "jobTitle")?;
    let currency = upper_code(req_str(obj, "currency")?, 3)?;
    Ok(CreateEngagementInput {
        person_id,
        branch_id: opt_str(obj, "branchId")?.map(str::to_owned),
        department_id: opt_str(obj, "departmentId")?.map(str::to_owned),
        worker_type,
        employment_type,
        start_date,
        end_date,
        manager_person_id: opt_str(obj, "managerPersonId")?.map(str::to_owned),
        job_title,
        currency,
        pay_group_id: opt_str(obj, "payGroupId")?.map(str::to_owned),
    })
}

/// Retained create result (`application/people-payroll.ts:741`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CreateEngagementResult {
    pub id: String,
    #[serde(rename = "personId")]
    pub person_id: String,
    pub status: String,
    pub version: i64,
}

/// `decimalToMinor` (`platform/contracts/src/money.ts:2`, scale 2):
/// fraction digits beyond the scale must be zero, magnitude bounded by
/// the JS safe-integer range. The retained plain-`Error` throws surface
/// here as `VALIDATION_FAILED` (documented deviation).
pub fn decimal_to_minor(value: &str) -> Result<i64, BusinessError> {
    let (whole, frac) = match value.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (value, ""),
    };
    if frac.len() > 2 && frac[2..].bytes().any(|b| b != b'0') {
        return Err(validation("Money supports at most 2 decimal places."));
    }
    let whole_units: i128 = whole
        .parse()
        .map_err(|_| validation("Money must be a decimal string."))?;
    let mut frac2 = frac.to_owned();
    frac2.truncate(2);
    while frac2.len() < 2 {
        frac2.push('0');
    }
    let frac_units: i128 = frac2
        .parse()
        .map_err(|_| validation("Money must be a decimal string."))?;
    let minor = whole_units * 100 + frac_units;
    if minor > 9_007_199_254_740_991 {
        return Err(validation("Money amount is too large."));
    }
    Ok(minor as i64)
}

/// One `compensationSchema` component (`domain/people-payroll.ts:41-49`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompensationComponent {
    pub code: String,
    pub label: String,
    pub kind: String,
    pub amount: String,
    pub taxable: bool,
    pub income_timing: Option<String>,
    pub social_security_wage: Option<bool>,
}

impl CompensationComponent {
    /// Retained `JSON.stringify(input.components)` image: zod key order
    /// (code,label,kind,amount,taxable,incomeTiming,socialSecurityWage),
    /// absent optionals omitted.
    pub fn json_image(&self) -> String {
        let mut out = format!(
            "{{\"code\":{},\"label\":{},\"kind\":{},\"amount\":{},\"taxable\":{}",
            serde_json::to_string(&self.code).unwrap_or_default(),
            serde_json::to_string(&self.label).unwrap_or_default(),
            serde_json::to_string(&self.kind).unwrap_or_default(),
            serde_json::to_string(&self.amount).unwrap_or_default(),
            self.taxable
        );
        if let Some(timing) = &self.income_timing {
            out.push_str(&format!(
                ",\"incomeTiming\":{}",
                serde_json::to_string(timing).unwrap_or_default()
            ));
        }
        if let Some(wage) = self.social_security_wage {
            out.push_str(&format!(",\"socialSecurityWage\":{wage}"));
        }
        out.push('}');
        out
    }

    pub fn input_value(&self) -> serde_json::Value {
        let mut map = serde_json::json!({
            "code": self.code,
            "label": self.label,
            "kind": self.kind,
            "amount": self.amount,
            "taxable": self.taxable,
        });
        if let Some(timing) = &self.income_timing {
            map["incomeTiming"] = serde_json::Value::String(timing.clone());
        }
        if let Some(wage) = self.social_security_wage {
            map["socialSecurityWage"] = serde_json::Value::Bool(wage);
        }
        map
    }
}

/// `compensationSchema` (`domain/people-payroll.ts:30-50`).
#[derive(Clone, Debug, PartialEq)]
pub struct CreateCompensationInput {
    pub engagement_id: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub pay_frequency: String,
    pub base_amount: String,
    pub hourly_rate: String,
    pub daily_rate: String,
    pub standard_daily_hours: f64,
    pub expected_hours: f64,
    pub currency: String,
    pub components: Vec<CompensationComponent>,
}

impl CreateCompensationInput {
    pub fn input_value(&self) -> serde_json::Value {
        serde_json::json!({
            "engagementId": self.engagement_id,
            "effectiveFrom": self.effective_from,
            "effectiveTo": self.effective_to,
            "payFrequency": self.pay_frequency,
            "baseAmount": self.base_amount,
            "hourlyRate": self.hourly_rate,
            "dailyRate": self.daily_rate,
            "standardDailyHours": self.standard_daily_hours,
            "expectedHours": self.expected_hours,
            "currency": self.currency,
            "components": self.components.iter().map(CompensationComponent::input_value).collect::<Vec<_>>(),
        })
    }
}

fn amount_input(
    obj: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Result<String, BusinessError> {
    match obj.get(key) {
        None => Ok("0".to_owned()),
        Some(serde_json::Value::String(text)) if amount_field(text) => Ok(text.clone()),
        Some(_) => Err(validation("An amount field must be a decimal string.")),
    }
}

pub fn parse_create_compensation(
    input: &serde_json::Value,
) -> Result<CreateCompensationInput, BusinessError> {
    let obj = object(input)?;
    let engagement_id = req_str(obj, "engagementId")?.to_owned();
    if engagement_id.is_empty() {
        return Err(validation(
            "engagementId must contain at least 1 character(s).",
        ));
    }
    let pay_frequency = req_str(obj, "payFrequency")?.to_owned();
    if !matches!(
        pay_frequency.as_str(),
        "weekly" | "fortnightly" | "semimonthly" | "monthly" | "off_cycle"
    ) {
        return Err(validation(
            "payFrequency must be one of weekly, fortnightly, semimonthly, monthly, off_cycle.",
        ));
    }
    let standard_daily_hours = match obj.get("standardDailyHours") {
        None => 8.0,
        Some(raw) => js_number(raw)
            .filter(|value| *value > 0.0 && *value <= 24.0)
            .ok_or_else(|| validation("standardDailyHours must be positive and at most 24."))?,
    };
    let expected_hours = match obj.get("expectedHours") {
        None => 0.0,
        Some(raw) => js_number(raw)
            .filter(|value| *value >= 0.0 && *value <= 744.0)
            .ok_or_else(|| validation("expectedHours must be between 0 and 744."))?,
    };
    let mut components = Vec::new();
    if let Some(raw) = obj.get("components") {
        let items = raw
            .as_array()
            .ok_or_else(|| validation("components must be an array."))?;
        if items.len() > 50 {
            return Err(validation("components must contain at most 50 item(s)."));
        }
        for item in items {
            let comp = object(item)?;
            let code = req_str(comp, "code")?.to_owned();
            if code.is_empty() || code.chars().count() > 80 {
                return Err(validation(
                    "code must contain between 1 and 80 character(s).",
                ));
            }
            let label = req_str(comp, "label")?.to_owned();
            if label.is_empty() || label.chars().count() > 160 {
                return Err(validation(
                    "label must contain between 1 and 160 character(s).",
                ));
            }
            let kind = req_str(comp, "kind")?.to_owned();
            if !matches!(kind.as_str(), "earning" | "deduction" | "employer") {
                return Err(validation(
                    "kind must be one of earning, deduction, employer.",
                ));
            }
            let amount = req_str(comp, "amount")?.to_owned();
            if !amount_field(&amount) {
                return Err(validation("amount must be a decimal string."));
            }
            let taxable = match comp.get("taxable") {
                None => false,
                Some(serde_json::Value::Bool(flag)) => *flag,
                Some(_) => return Err(validation("taxable must be a boolean.")),
            };
            let income_timing = match comp.get("incomeTiming") {
                None => None,
                Some(serde_json::Value::String(text))
                    if matches!(text.as_str(), "regular" | "irregular" | "non_taxable") =>
                {
                    Some(text.clone())
                }
                Some(_) => {
                    return Err(validation(
                        "incomeTiming must be one of regular, irregular, non_taxable.",
                    ));
                }
            };
            let social_security_wage = match comp.get("socialSecurityWage") {
                None => None,
                Some(serde_json::Value::Bool(flag)) => Some(*flag),
                Some(_) => return Err(validation("socialSecurityWage must be a boolean.")),
            };
            components.push(CompensationComponent {
                code,
                label,
                kind,
                amount,
                taxable,
                income_timing,
                social_security_wage,
            });
        }
    }
    Ok(CreateCompensationInput {
        engagement_id,
        effective_from: date_field(req_str(obj, "effectiveFrom")?)?,
        effective_to: match opt_str(obj, "effectiveTo")? {
            None => None,
            Some(text) => Some(date_field(text)?),
        },
        pay_frequency,
        base_amount: amount_input(obj, "baseAmount")?,
        hourly_rate: amount_input(obj, "hourlyRate")?,
        daily_rate: amount_input(obj, "dailyRate")?,
        standard_daily_hours,
        expected_hours,
        currency: upper_code(req_str(obj, "currency")?, 3)?,
        components,
    })
}

/// `compensationTransitionSchema` (`domain/people-payroll.ts:51-54`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitionCompensationInput {
    pub status: String,
    pub expected_version: i64,
}

impl TransitionCompensationInput {
    pub fn input_value(&self) -> serde_json::Value {
        serde_json::json!({
            "status": self.status,
            "expectedVersion": self.expected_version,
        })
    }

    /// Retained `JSON.stringify(input)` image (zod key order) hashed into
    /// the workflow decision-evidence row.
    pub fn json_image(&self) -> String {
        format!(
            "{{\"status\":{},\"expectedVersion\":{}}}",
            serde_json::to_string(&self.status).unwrap_or_default(),
            self.expected_version
        )
    }
}

pub fn parse_transition_compensation(
    input: &serde_json::Value,
) -> Result<TransitionCompensationInput, BusinessError> {
    let obj = object(input)?;
    let status = req_str(obj, "status")?.to_owned();
    if !matches!(status.as_str(), "approved" | "superseded") {
        return Err(validation("status must be one of approved, superseded."));
    }
    Ok(TransitionCompensationInput {
        status,
        expected_version: req_positive_int(obj, "expectedVersion")?,
    })
}

/// `engagementTransitionSchema` (`domain/people-payroll.ts:55-59`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitionEngagementInput {
    pub status: String,
    pub expected_version: i64,
    pub end_date: Option<String>,
}

impl TransitionEngagementInput {
    pub fn input_value(&self) -> serde_json::Value {
        serde_json::json!({
            "status": self.status,
            "expectedVersion": self.expected_version,
            "endDate": self.end_date,
        })
    }
}

pub fn parse_transition_engagement(
    input: &serde_json::Value,
) -> Result<TransitionEngagementInput, BusinessError> {
    let obj = object(input)?;
    let status = req_str(obj, "status")?.to_owned();
    if !matches!(status.as_str(), "active" | "suspended" | "ended") {
        return Err(validation(
            "status must be one of active, suspended, ended.",
        ));
    }
    Ok(TransitionEngagementInput {
        status,
        expected_version: req_positive_int(obj, "expectedVersion")?,
        end_date: match opt_str(obj, "endDate")? {
            None => None,
            Some(text) => Some(date_field(text)?),
        },
    })
}

/// Retained transition result (`application/people-payroll.ts:806,837`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct TransitionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// `assignPayGroupSchema` (`domain/people-payroll.ts:166`): `payGroupId`
/// key required, nullable.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssignPayGroupInput {
    pub pay_group_id: Option<String>,
    pub expected_version: i64,
}

impl AssignPayGroupInput {
    pub fn input_value(&self) -> serde_json::Value {
        serde_json::json!({
            "payGroupId": self.pay_group_id,
            "expectedVersion": self.expected_version,
        })
    }
}

pub fn parse_assign_pay_group(
    input: &serde_json::Value,
) -> Result<AssignPayGroupInput, BusinessError> {
    let obj = object(input)?;
    if !obj.contains_key("payGroupId") {
        return Err(validation("payGroupId is required."));
    }
    Ok(AssignPayGroupInput {
        pay_group_id: opt_str(obj, "payGroupId")?.map(str::to_owned),
        expected_version: req_positive_int(obj, "expectedVersion")?,
    })
}

/// Retained assign result (`application/people-payroll.ts:786`): no status.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct AssignPayGroupResult {
    pub id: String,
    pub version: i64,
}

/// `payGroupSchema` (`domain/people-payroll.ts:61-69`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreatePayGroupInput {
    pub name: String,
    pub country_code: String,
    pub currency: String,
    pub frequency: String,
    pub timezone: String,
    pub overtime_multiplier_bps: i64,
    pub proration_method: String,
}

impl CreatePayGroupInput {
    pub fn input_value(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "countryCode": self.country_code,
            "currency": self.currency,
            "frequency": self.frequency,
            "timezone": self.timezone,
            "overtimeMultiplierBps": self.overtime_multiplier_bps,
            "prorationMethod": self.proration_method,
        })
    }
}

pub fn parse_create_pay_group(
    input: &serde_json::Value,
) -> Result<CreatePayGroupInput, BusinessError> {
    let obj = object(input)?;
    let frequency = req_str(obj, "frequency")?.to_owned();
    if !matches!(
        frequency.as_str(),
        "weekly" | "fortnightly" | "semimonthly" | "monthly"
    ) {
        return Err(validation(
            "frequency must be one of weekly, fortnightly, semimonthly, monthly.",
        ));
    }
    let timezone = match obj.get("timezone") {
        None => "UTC".to_owned(),
        Some(serde_json::Value::String(text)) if !text.is_empty() && text.chars().count() <= 80 => {
            text.clone()
        }
        Some(_) => {
            return Err(validation(
                "timezone must contain between 1 and 80 character(s).",
            ));
        }
    };
    let overtime_multiplier_bps = match obj.get("overtimeMultiplierBps") {
        None => 15000,
        Some(raw) => js_integer(raw)
            .filter(|value| (10000..=50000).contains(value))
            .ok_or_else(|| {
                validation("overtimeMultiplierBps must be an integer between 10000 and 50000.")
            })?,
    };
    let proration_method = match obj.get("prorationMethod") {
        None => "calendar_days".to_owned(),
        Some(serde_json::Value::String(text))
            if matches!(text.as_str(), "calendar_days" | "none") =>
        {
            text.clone()
        }
        Some(_) => {
            return Err(validation(
                "prorationMethod must be one of calendar_days, none.",
            ));
        }
    };
    Ok(CreatePayGroupInput {
        name: trimmed(req_str(obj, "name")?, 1, 120, "name")?,
        country_code: upper_code(req_str(obj, "countryCode")?, 2)?,
        currency: upper_code(req_str(obj, "currency")?, 3)?,
        frequency,
        timezone,
        overtime_multiplier_bps,
        proration_method,
    })
}

/// Retained create result (`application/people-payroll.ts:914`):
/// `{id, ...input, status}` in literal order.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CreatePayGroupResult {
    pub id: String,
    pub name: String,
    #[serde(rename = "countryCode")]
    pub country_code: String,
    pub currency: String,
    pub frequency: String,
    pub timezone: String,
    #[serde(rename = "overtimeMultiplierBps")]
    pub overtime_multiplier_bps: i64,
    #[serde(rename = "prorationMethod")]
    pub proration_method: String,
    pub status: String,
}

/// Retained compensation create result (`application/people-payroll.ts:770`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CreateCompensationResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

// ---- read rows ------------------------------------------------------------

/// Current command receipt row (`command_receipts` by command id).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReceiptRow {
    pub record_id: String,
    pub request_hash: String,
    pub result_json: Option<String>,
}

/// `people_payroll_rd_payroll_engagement_scoped` projection used by
/// `createCompensation` (`SELECT e.* ...`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EngagementScopedRow {
    pub currency: String,
    pub version: i64,
}

/// `people_payroll_rd_payroll_compensation_scoped` projection used by
/// `transitionCompensation` (`SELECT c.*,e.person_id,...`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompensationScopedRow {
    pub created_by: Option<String>,
    pub engagement_id: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
}

/// `people_payroll_rd_payroll_engagement_user_scoped` projection used by
/// `transitionEngagement` (`SELECT e.*,p.user_id ...`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EngagementUserRow {
    pub person_id: String,
    pub user_id: Option<String>,
    pub status: String,
    pub start_date: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub position_id: Option<String>,
    pub level_id: Option<String>,
    pub manager_person_id: Option<String>,
}

/// Roster person row (`org_readrosterpeople` projection, the fields
/// `validateStaff` + `reportingIssues` consume).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterPerson {
    pub person_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub position_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub level_id: Option<String>,
    pub level_number: Option<i64>,
    pub status: String,
    pub person_status: String,
    pub start_date: String,
    pub end_date: Option<String>,
}

/// Roster position row (`org_readrosterpositions` projection).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterPosition {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub is_ceo: i64,
    pub active: i64,
}

/// Faithful port of `reportingIssues`
/// (`modules/organization/ui/src/lib/organization-domain.ts:51-74`).
pub fn reporting_issues(
    candidate: &RosterPerson,
    people: &[RosterPerson],
    positions: &[RosterPosition],
    today: &str,
) -> Vec<String> {
    let mut issues = Vec::new();
    let position = positions
        .iter()
        .find(|p| p.id == candidate.position_id.as_deref().unwrap_or_default() && p.active == 1);
    if candidate.level_number.is_none() {
        issues.push("Assign one of the six staff levels.".to_owned());
    }
    if position.is_none() {
        issues.push("Assign an active position.".to_owned());
    }
    if let Some(position) = position {
        if position.company_id != candidate.company_id
            || (position.branch_id.is_some() && position.branch_id != candidate.branch_id)
            || (position.department_id.is_some()
                && position.department_id != candidate.department_id)
        {
            issues.push("Position does not match staff placement.".to_owned());
        }
        if position.is_ceo != 0 && candidate.level_number != Some(1) {
            issues.push("The CEO must have Level 1.".to_owned());
        }
    }
    let Some(manager_id) = candidate.manager_person_id.clone() else {
        if position.is_none_or(|p| p.is_ceo == 0) {
            issues.push("Assign a reporting manager.".to_owned());
        }
        return issues;
    };
    let mut seen: Vec<String> = vec![candidate.person_id.clone()];
    let mut current_manager = Some(manager_id);
    let mut current_level = candidate.level_number;
    while let Some(manager_id) = current_manager {
        if seen.contains(&manager_id) {
            issues.push("Correct the circular reporting relationship.".to_owned());
            break;
        }
        seen.push(manager_id.clone());
        let managers: Vec<&RosterPerson> = people
            .iter()
            .filter(|p| {
                p.person_id == manager_id
                    && p.status == "active"
                    && p.person_status == "active"
                    && p.start_date.as_str() <= today
                    && p.end_date.as_deref().is_none_or(|end| end >= today)
            })
            .collect();
        let manager = if managers.len() == 1 {
            Some(managers[0])
        } else {
            None
        };
        let manager = match manager {
            Some(manager) => manager,
            None => {
                issues.push(
                    "The reporting manager needs one active engagement in this company.".to_owned(),
                );
                break;
            }
        };
        if manager.company_id != candidate.company_id {
            issues.push(
                "The reporting manager needs one active engagement in this company.".to_owned(),
            );
            break;
        }
        if manager.level_number.is_none()
            || current_level.is_none()
            || manager.level_number >= current_level
        {
            issues.push("The reporting manager must have a more senior level.".to_owned());
        }
        current_level = manager.level_number;
        current_manager = manager.manager_person_id.clone();
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn person_schema_mirrors_zod_bounds_and_never_user() {
        let parsed = parse_create_person(&serde_json::json!({
            "legalName": "  Jane Doe ", "countryCode": "th", "email": "jane@example.com"
        }))
        .unwrap();
        assert_eq!(parsed.legal_name, "Jane Doe");
        assert_eq!(parsed.country_code, "TH");
        assert!(
            parse_create_person(
                &serde_json::json!({"legalName":"Jane","countryCode":"TH","userId":"u-1"})
            )
            .is_err()
        );
        assert!(
            parse_create_person(&serde_json::json!({"legalName":" ","countryCode":"TH"})).is_err()
        );
        assert!(
            parse_create_person(&serde_json::json!({"legalName":"Jane","countryCode":"THA"}))
                .is_err()
        );
        assert!(
            parse_create_person(
                &serde_json::json!({"legalName":"Jane","countryCode":"TH","email":"nope"})
            )
            .is_err()
        );
    }

    #[test]
    fn engagement_and_pay_group_defaults_apply() {
        let group = parse_create_pay_group(&serde_json::json!({
            "name": "Monthly", "countryCode": "th", "currency": "thb", "frequency": "monthly"
        }))
        .unwrap();
        assert_eq!(group.country_code, "TH");
        assert_eq!(group.currency, "THB");
        assert_eq!(group.timezone, "UTC");
        assert_eq!(group.overtime_multiplier_bps, 15000);
        assert_eq!(group.proration_method, "calendar_days");
        assert!(parse_create_pay_group(&serde_json::json!({"name":"M","countryCode":"TH","currency":"THB","frequency":"yearly"})).is_err());
        let result = CreatePayGroupResult {
            id: "paygrp-1".into(),
            name: group.name.clone(),
            country_code: group.country_code.clone(),
            currency: group.currency.clone(),
            frequency: group.frequency.clone(),
            timezone: group.timezone.clone(),
            overtime_multiplier_bps: group.overtime_multiplier_bps,
            proration_method: group.proration_method.clone(),
            status: "active".into(),
        };
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            r#"{"id":"paygrp-1","name":"Monthly","countryCode":"TH","currency":"THB","frequency":"monthly","timezone":"UTC","overtimeMultiplierBps":15000,"prorationMethod":"calendar_days","status":"active"}"#
        );
    }

    #[test]
    fn compensation_defaults_and_component_image() {
        let parsed = parse_create_compensation(&serde_json::json!({
            "engagementId": "eng-1", "effectiveFrom": "2026-01-01", "payFrequency": "monthly",
            "currency": "thb",
            "components": [{"code":"allow","label":"Allowance","kind":"earning","amount":"10.5","incomeTiming":"regular"}]
        }))
        .unwrap();
        assert_eq!(parsed.currency, "THB");
        assert_eq!(parsed.base_amount, "0");
        assert_eq!(parsed.standard_daily_hours, 8.0);
        assert_eq!(parsed.expected_hours, 0.0);
        assert_eq!(
            parsed.components[0].json_image(),
            r#"{"code":"allow","label":"Allowance","kind":"earning","amount":"10.5","taxable":false,"incomeTiming":"regular"}"#
        );
        assert!(parse_create_compensation(&serde_json::json!({
            "engagementId":"e","effectiveFrom":"2026-02-30","payFrequency":"monthly","currency":"THB"
        })).is_err());
    }

    #[test]
    fn decimal_to_minor_mirrors_contract_rules() {
        assert_eq!(decimal_to_minor("12").unwrap(), 1200);
        assert_eq!(decimal_to_minor("12.5").unwrap(), 1250);
        assert_eq!(decimal_to_minor("12.500").unwrap(), 1250);
        assert!(decimal_to_minor("12.505").is_err());
        assert!(decimal_to_minor("99999999999999999").is_err());
    }

    #[test]
    fn transition_schemas_require_positive_versions() {
        assert!(
            parse_transition_compensation(
                &serde_json::json!({"status":"approved","expectedVersion":2})
            )
            .is_ok()
        );
        assert!(
            parse_transition_compensation(
                &serde_json::json!({"status":"active","expectedVersion":2})
            )
            .is_err()
        );
        assert!(
            parse_transition_engagement(&serde_json::json!({"status":"ended","expectedVersion":0}))
                .is_err()
        );
        assert!(
            parse_assign_pay_group(&serde_json::json!({"payGroupId":null,"expectedVersion":1}))
                .is_ok()
        );
        assert!(parse_assign_pay_group(&serde_json::json!({"expectedVersion":1})).is_err());
    }

    fn person(person_id: &str, level: Option<i64>, manager: Option<&str>) -> RosterPerson {
        RosterPerson {
            person_id: person_id.into(),
            company_id: "acme-co".into(),
            branch_id: None,
            department_id: None,
            position_id: Some("pos-1".into()),
            manager_person_id: manager.map(str::to_owned),
            level_id: Some("lvl".into()),
            level_number: level,
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2026-01-01".into(),
            end_date: None,
        }
    }

    #[test]
    fn reporting_issues_flags_missing_level_and_manager() {
        let positions = vec![RosterPosition {
            id: "pos-1".into(),
            company_id: "acme-co".into(),
            branch_id: None,
            department_id: None,
            is_ceo: 0,
            active: 1,
        }];
        let candidate = person("p-1", None, None);
        let issues = reporting_issues(
            &candidate,
            std::slice::from_ref(&candidate),
            &positions,
            "2026-06-01",
        );
        assert_eq!(
            issues,
            vec![
                "Assign one of the six staff levels.",
                "Assign a reporting manager."
            ]
        );
        let boss = person("p-2", Some(2), None);
        let candidate = person("p-1", Some(5), Some("p-2"));
        let issues = reporting_issues(
            &candidate,
            &[candidate.clone(), boss],
            &positions,
            "2026-06-01",
        );
        assert!(issues.is_empty(), "{issues:?}");
    }
}
