//! Pure types and bounded body rules for the native R3 hire-handoff
//! pay-group creation (`POST .../people/hire-handoffs/{id}/pay-groups`).
//! Gates mirror the retired domain schemas exactly:
//! `hireHandoffPayGroupSchema` (strict outer object: positive
//! `expectedOfferVersion` / `expectedCandidateVersion` plus a strict
//! `payGroupSchema` input) and `payGroupSchema` (name 1..=120 trimmed,
//! 2-char country code, 3-char currency, frequency enum, optional
//! timezone/overtime/proration with engine defaults). The GET workspace
//! read on the same path is owned by `native_r3_people_core`.
//! Orchestration (Company-HR + payroll.prepare authority, queued
//! authority, purchase admission for `recruit.offers`, accepted-hire
//! source eligibility, command replay/commit) stays the retained
//! cross-owner engine behind composition ports; the five People-owned
//! statements live in `postgres`.

use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use sha2::Digest;

#[cfg(test)]
pub const MAX_BODY: usize = 64 * 1024;
#[cfg(test)]
pub const MAX_KEY: usize = 180;
/// TS domain `id` is `z.string().min(1).max(180)`.
pub const MAX_ID: usize = 180;

#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HirePayGroupTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HirePayGroupActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    /// Optional WorkContext facts the gateway may mint. `role` binds the
    /// queued-command authority reads; `branch_id`/`department_id` bind
    /// the Company-HR scope gate (present means scoped, never Company).
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Actor shape the people-core GET workspace hands to the gate port.
/// Unlike `HirePayGroupActor`, `assignment_id` stays optional: a
/// missing assignment must never be synthesized (can-create answers
/// `false`, a verifying purchase read answers the authority denial).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HireWorkspaceActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    pub permissions: Vec<String>,
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

fn obj(body: &Value) -> Option<&Map<String, Value>> {
    body.as_object()
}

fn keys(body: &Value) -> Option<Vec<&str>> {
    obj(body).map(|map| map.keys().map(String::as_str).collect())
}

fn exact_keys(body: &Value, allowed: &[&str]) -> bool {
    match keys(body) {
        Some(mut got) => {
            got.sort_unstable();
            let mut want = allowed.to_vec();
            want.sort_unstable();
            got == want
        }
        None => false,
    }
}

fn subset_keys(body: &Value, allowed: &[&str]) -> bool {
    match keys(body) {
        Some(got) => got.iter().all(|key| allowed.contains(key)),
        None => false,
    }
}

fn str_field<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

/// TS domain `id`: 1..=180 chars from the bounded identity charset.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn positive_int(body: &Value, key: &str) -> bool {
    body.get(key).and_then(Value::as_i64).is_some_and(|v| v > 0)
}

/// `payGroupSchema.strict()`: required name/country/currency/frequency,
/// optional timezone (1..=80), overtimeMultiplierBps (10000..=50000) and
/// prorationMethod, all defaulted by the retained engine. Country and
/// currency are length-checked here and uppercased there, exactly as the
/// retired zod transforms do.
pub fn valid_pay_group(input: &Value) -> bool {
    const ALLOWED: [&str; 7] = [
        "name",
        "countryCode",
        "currency",
        "frequency",
        "timezone",
        "overtimeMultiplierBps",
        "prorationMethod",
    ];
    if !subset_keys(input, &ALLOWED) {
        return false;
    }
    let name_ok = str_field(input, "name").is_some_and(|v| (1..=120).contains(&v.trim().len()));
    let country_ok = str_field(input, "countryCode").is_some_and(|v| v.len() == 2);
    let currency_ok = str_field(input, "currency").is_some_and(|v| v.len() == 3);
    let frequency_ok = ["weekly", "fortnightly", "semimonthly", "monthly"]
        .iter()
        .any(|candidate| str_field(input, "frequency") == Some(candidate));
    let timezone_ok = match input.get("timezone") {
        None => true,
        Some(Value::String(value)) => !value.is_empty() && value.len() <= 80,
        Some(_) => false,
    };
    let overtime_ok = match input.get("overtimeMultiplierBps") {
        None => true,
        Some(value) => value
            .as_i64()
            .is_some_and(|v| (10_000..=50_000).contains(&v)),
    };
    let proration_ok = match input.get("prorationMethod") {
        None => true,
        Some(Value::String(value)) => matches!(value.as_str(), "calendar_days" | "none"),
        Some(_) => false,
    };
    name_ok
        && country_ok
        && currency_ok
        && frequency_ok
        && timezone_ok
        && overtime_ok
        && proration_ok
}

/// `hireHandoffPayGroupSchema` (strict): both expected versions positive,
/// `input` a strict pay-group object.
pub fn valid_hire_pay_group(body: &Value) -> bool {
    exact_keys(
        body,
        &["expectedOfferVersion", "expectedCandidateVersion", "input"],
    ) && positive_int(body, "expectedOfferVersion")
        && positive_int(body, "expectedCandidateVersion")
        && body.get("input").is_some_and(valid_pay_group)
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

#[cfg(test)]
pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Retired `source()` 404 for a missing or not-yet-accepted hire handoff.
pub fn hire_handoff_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "HIRE_HANDOFF_NOT_FOUND",
        "The original accepted hire handoff is unavailable.",
    )
}

#[cfg(test)]
pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin for this action.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_HIRE_PAY_GROUP_UNAVAILABLE",
        "The native People Payroll hire-handoff pay-group service is unavailable.",
    )
}

#[cfg(test)]
pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_HIRE_PAY_GROUP_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

/// Retained-engine conflict codes (`HIRE_HANDOFF_SOURCE_CHANGED`,
/// `HIRE_HANDOFF_ALREADY_CONSUMED`, `HIRE_PAY_GROUP_ALREADY_AVAILABLE`,
/// `HIRE_PAY_GROUP_SOURCE_CHANGED`, ...).
pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn unprocessable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

/// Retained `requirePermission` denial.
pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

/// Retained `originalCompanyAuthority` scope denial.
pub fn company_hr_scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_HR_SCOPE_REQUIRED",
        "Use the original Company HR and payroll preparation assignment.",
    )
}

/// Retained strict-read authority denial (`people-handoffs.ts:269`).
pub fn talent_access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "TALENT_ACCESS_CHANGED",
        "Choose a current authorized Recruitment work role.",
    )
}

/// Retained strict-read entry 404 (`people-handoffs.ts:288`).
pub fn purchase_source_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "HIRE_HANDOFF_NOT_FOUND",
        "The current purchased source is unavailable in this Company.",
    )
}

pub fn queued_authority_changed(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", message)
}

pub fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

pub fn already_consumed() -> BusinessError {
    conflict(
        "HIRE_HANDOFF_ALREADY_CONSUMED",
        "This accepted hire is already consumed.",
    )
}

pub fn already_available() -> BusinessError {
    conflict(
        "HIRE_PAY_GROUP_ALREADY_AVAILABLE",
        "Choose the existing active same-currency Company pay group.",
    )
}

pub fn feature_coming_soon(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "FEATURE_COMING_SOON", message)
}

pub fn has_permission(actor: &HirePayGroupActor, permission: &str) -> bool {
    actor.permissions.iter().any(|item| item == permission)
}

/// Retained pre-transaction can-create gate
/// (`hire-handoff-pay-group.ts:40`): a scoped assignment or either
/// missing permission answers `false` without throwing or any DB work.
pub fn can_create_precheck(actor: &HirePayGroupActor) -> bool {
    actor.branch_id.is_none()
        && actor.department_id.is_none()
        && has_permission(actor, "people.manage")
        && has_permission(actor, "payroll.prepare")
}

/// Retained `talentPackageEnforcementMode` resolution
/// (`development-package-enforcement.ts:8-14`): unset is `disabled`,
/// any other unrecognized value is a configuration 503, and a
/// non-disabled mode outside the local environment is an
/// environment 503. Read per call by the gate.
pub fn talent_enforcement_mode(
    value: Option<&str>,
    environment_is_local: bool,
) -> Result<PackageEnforcementMode, BusinessError> {
    match value.unwrap_or("disabled") {
        "disabled" => Ok(PackageEnforcementMode::Disabled),
        "shadow" | "enforced" => {
            if !environment_is_local {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PACKAGE_ENFORCEMENT_ENVIRONMENT",
                    "Package enforcement is unavailable in this environment.",
                ));
            }
            Ok(if value == Some("shadow") {
                PackageEnforcementMode::Shadow
            } else {
                PackageEnforcementMode::Enforced
            })
        }
        _ => Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_CONFIGURATION",
            "Package enforcement is unavailable.",
        )),
    }
}

/// Retained `originalCompanyAuthority` (hire-handoff-pay-group.ts:30):
/// `people.manage`, then `payroll.prepare`, then Company scope.
pub fn require_company_authority(actor: &HirePayGroupActor) -> Result<(), BusinessError> {
    if !has_permission(actor, "people.manage") || !has_permission(actor, "payroll.prepare") {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(company_hr_scope_required());
    }
    Ok(())
}

/// Normalized `payGroupSchema` output (zod transforms/defaults applied):
/// trimmed name, uppercased country/currency, engine defaults.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HirePayGroupInput {
    pub name: String,
    pub country_code: String,
    pub currency: String,
    pub frequency: String,
    pub timezone: String,
    pub overtime_bps: i64,
    pub proration_method: String,
}

/// `(expectedOfferVersion, expectedCandidateVersion, input)` after the
/// retired zod parse. Caller has already run `valid_hire_pay_group`.
pub fn normalize_input(body: &Value) -> Option<(i64, i64, HirePayGroupInput)> {
    let offer = body.get("expectedOfferVersion")?.as_i64()?;
    let candidate = body.get("expectedCandidateVersion")?.as_i64()?;
    let input = body.get("input")?;
    Some((
        offer,
        candidate,
        HirePayGroupInput {
            name: input.get("name")?.as_str()?.trim().to_owned(),
            country_code: input.get("countryCode")?.as_str()?.to_ascii_uppercase(),
            currency: input.get("currency")?.as_str()?.to_ascii_uppercase(),
            frequency: input.get("frequency")?.as_str()?.to_owned(),
            timezone: match input.get("timezone") {
                Some(Value::String(value)) => value.clone(),
                _ => "UTC".to_owned(),
            },
            overtime_bps: input
                .get("overtimeMultiplierBps")
                .and_then(Value::as_i64)
                .unwrap_or(15_000),
            proration_method: match input.get("prorationMethod") {
                Some(Value::String(value)) => value.clone(),
                _ => "calendar_days".to_owned(),
            },
        },
    ))
}

/// Retained `hireHandoffPayGroupEnvelope(handoffId, input)`: replay and
/// commit bind this complete envelope, never the bare pay-group input.
pub fn envelope(
    handoff_id: &str,
    expected_offer: i64,
    expected_candidate: i64,
    input: &HirePayGroupInput,
) -> Value {
    json!({
        "hireHandoffId": handoff_id,
        "expectedOfferVersion": expected_offer,
        "expectedCandidateVersion": expected_candidate,
        "input": {
            "name": input.name,
            "countryCode": input.country_code,
            "currency": input.currency,
            "frequency": input.frequency,
            "timezone": input.timezone,
            "overtimeMultiplierBps": input.overtime_bps,
            "prorationMethod": input.proration_method,
        },
    })
}

/// Retained workflow fingerprint over the actor facts this header actor
/// carries plus the envelope. The retired WorkContext also stamped
/// `authority` (session/revision) and the caller-side `iam` versions;
/// no bounded header mints them yet, so they bind as absent here and a
/// cross-era replay of a TypeScript receipt answers
/// `IDEMPOTENCY_CONFLICT` (the `native_r3_leave_admin` posture).
pub fn fingerprint(
    actor: &HirePayGroupActor,
    operation: &str,
    record_id: &str,
    envelope: &Value,
) -> String {
    let identity = json!({
        "actor": actor.user_id,
        "assignment": actor.assignment_id,
        "role": actor.role,
        "authority": Value::Null,
        "company": actor.company_id,
        "branch": actor.branch_id,
        "department": actor.department_id,
        "operation": operation,
        "recordId": record_id,
        "input": envelope,
    });
    let text = serde_json::to_string(&identity).unwrap_or_default();
    sha2::Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Accepted-hire source facts the eligibility rule reads
/// (`talent_rd_hire_source_row` projection).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HireSourceFacts {
    pub offer_status: String,
    pub offer_version: i64,
    pub source_offer_version: i64,
    pub candidate_status: String,
    pub candidate_version: i64,
    pub retention_until: String,
    pub consent_evidence: String,
    pub accepted_evidence: String,
    pub currency: String,
}

/// Retained `eligible(source)` (hire-handoff-pay-group.ts:34) against
/// the UTC `YYYY-MM-DD` day the retained `new Date().toISOString()` read.
pub fn eligible(source: &HireSourceFacts, today: &str) -> bool {
    source.offer_status == "accepted"
        && source.offer_version == source.source_offer_version
        && source.candidate_status == "active"
        && source.retention_until.as_str() >= today
        && !source.consent_evidence.trim().is_empty()
        && !source.accepted_evidence.trim().is_empty()
}

/// UTC `YYYY-MM-DD` for a millisecond clock (civil-from-days).
pub fn utc_date(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

#[cfg(test)]
pub fn valid_origin(origin: &str) -> bool {
    origin.starts_with("https://")
        && origin.len() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input() -> Value {
        json!({
            "name": "Monthly THB",
            "countryCode": "TH",
            "currency": "THB",
            "frequency": "monthly"
        })
    }

    fn valid_body() -> Value {
        json!({
            "expectedOfferVersion": 3,
            "expectedCandidateVersion": 2,
            "input": input()
        })
    }

    #[test]
    fn hire_pay_group_gates_match_the_schemas() {
        assert!(valid_hire_pay_group(&valid_body()));
        assert!(valid_pay_group(&input()));

        // Defaults may ride along; out-of-range values may not.
        let mut with_defaults = valid_body();
        with_defaults["input"]["timezone"] = json!("Asia/Bangkok");
        with_defaults["input"]["overtimeMultiplierBps"] = json!(15000);
        with_defaults["input"]["prorationMethod"] = json!("calendar_days");
        assert!(valid_hire_pay_group(&with_defaults));

        let mut bad = valid_body();
        bad["expectedOfferVersion"] = json!(0);
        assert!(!valid_hire_pay_group(&bad));

        let mut bad = valid_body();
        bad["expectedCandidateVersion"] = json!(-1);
        assert!(!valid_hire_pay_group(&bad));

        let mut bad = valid_body();
        bad["extra"] = json!(true);
        assert!(!valid_hire_pay_group(&bad));

        let mut bad = valid_body();
        bad["input"]["frequency"] = json!("daily");
        assert!(!valid_hire_pay_group(&bad));

        let mut bad = valid_body();
        bad["input"]["countryCode"] = json!("THA");
        assert!(!valid_hire_pay_group(&bad));

        let mut bad = valid_body();
        bad["input"]["currency"] = json!("TH");
        assert!(!valid_hire_pay_group(&bad));

        let mut bad = valid_body();
        bad["input"]["name"] = json!("  ");
        assert!(!valid_hire_pay_group(&bad));

        let mut bad = valid_body();
        bad["input"]["overtimeMultiplierBps"] = json!(9999);
        assert!(!valid_hire_pay_group(&bad));

        let mut bad = valid_body();
        bad["input"]["surprise"] = json!(true);
        assert!(!valid_hire_pay_group(&bad));

        let mut bad = valid_body();
        bad["input"].as_object_mut().unwrap().remove("name");
        assert!(!valid_hire_pay_group(&bad));
    }

    #[test]
    fn ids_are_bounded() {
        assert!(valid_id("handoff-abc-123"));
        assert!(!valid_id(""));
        assert!(!valid_id("x'; DROP TABLE hr_pay_groups --"));
        assert!(!valid_id(&"x".repeat(181)));
    }

    fn actor(permissions: &[&str], branch: Option<&str>) -> HirePayGroupActor {
        HirePayGroupActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            role: Some("hr-role".into()),
            branch_id: branch.map(str::to_owned),
            department_id: None,
        }
    }

    #[test]
    fn hire_company_authority_gates_match_retained() {
        assert!(
            require_company_authority(&actor(&["people.manage", "payroll.prepare"], None)).is_ok()
        );
        let denied = require_company_authority(&actor(&["people.manage"], None)).unwrap_err();
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
        let scoped = require_company_authority(&actor(
            &["people.manage", "payroll.prepare"],
            Some("branch-1"),
        ))
        .unwrap_err();
        assert_eq!(scoped.code, "COMPANY_HR_SCOPE_REQUIRED");
    }

    #[test]
    fn hire_normalize_applies_transforms_and_defaults() {
        let mut body = valid_body();
        body["input"]["name"] = json!("  Monthly THB  ");
        body["input"]["countryCode"] = json!("th");
        body["input"]["currency"] = json!("thb");
        let (offer, candidate, input) = normalize_input(&body).unwrap();
        assert_eq!((offer, candidate), (3, 2));
        assert_eq!(input.name, "Monthly THB");
        assert_eq!(input.country_code, "TH");
        assert_eq!(input.currency, "THB");
        assert_eq!(input.timezone, "UTC");
        assert_eq!(input.overtime_bps, 15_000);
        assert_eq!(input.proration_method, "calendar_days");

        let (_, _, input) = normalize_input(&valid_body()).unwrap();
        let env = envelope("handoff-1", 3, 2, &input);
        assert_eq!(env["hireHandoffId"], json!("handoff-1"));
        assert_eq!(env["expectedOfferVersion"], json!(3));
        assert_eq!(env["input"]["frequency"], json!("monthly"));

        let who = actor(&["people.manage", "payroll.prepare"], None);
        let first = fingerprint(&who, "people.pay-group.create", "paygrp-1", &env);
        assert_eq!(
            first,
            fingerprint(&who, "people.pay-group.create", "paygrp-1", &env)
        );
        assert_ne!(
            first,
            fingerprint(&who, "people.pay-group.create", "paygrp-2", &env)
        );
    }

    #[test]
    fn hire_can_create_precheck_and_mode_resolution_match_retained() {
        assert!(can_create_precheck(&actor(
            &["people.manage", "payroll.prepare"],
            None
        )));
        assert!(!can_create_precheck(&actor(
            &["people.manage", "payroll.prepare"],
            Some("branch-1")
        )));
        assert!(!can_create_precheck(&actor(&["payroll.prepare"], None)));
        assert!(!can_create_precheck(&actor(&["people.manage"], None)));
        let mut department = actor(&["people.manage", "payroll.prepare"], None);
        department.department_id = Some("dept-1".into());
        assert!(!can_create_precheck(&department));

        // Unset and explicit disabled never consult the environment.
        assert_eq!(
            talent_enforcement_mode(None, false),
            Ok(PackageEnforcementMode::Disabled)
        );
        assert_eq!(
            talent_enforcement_mode(Some("disabled"), false),
            Ok(PackageEnforcementMode::Disabled)
        );
        assert_eq!(
            talent_enforcement_mode(Some("shadow"), true),
            Ok(PackageEnforcementMode::Shadow)
        );
        assert_eq!(
            talent_enforcement_mode(Some("enforced"), true),
            Ok(PackageEnforcementMode::Enforced)
        );
        let bad = talent_enforcement_mode(Some("bogus"), true).unwrap_err();
        assert_eq!(bad.code, "PACKAGE_ENFORCEMENT_CONFIGURATION");
        let remote = talent_enforcement_mode(Some("enforced"), false).unwrap_err();
        assert_eq!(remote.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT");
    }

    #[test]
    fn hire_eligible_and_utc_date_match_retained() {
        let source = HireSourceFacts {
            offer_status: "accepted".into(),
            offer_version: 3,
            source_offer_version: 3,
            candidate_status: "active".into(),
            candidate_version: 2,
            retention_until: "2026-12-31".into(),
            consent_evidence: "consent".into(),
            accepted_evidence: "accepted".into(),
            currency: "THB".into(),
        };
        assert!(eligible(&source, "2026-12-31"));
        assert!(!eligible(&source, "2027-01-01"));
        let mut stale = source.clone();
        stale.source_offer_version = 2;
        assert!(!eligible(&stale, "2026-01-01"));
        let mut no_evidence = source;
        no_evidence.accepted_evidence = "  ".into();
        assert!(!eligible(&no_evidence, "2026-01-01"));

        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(1_704_067_200_000), "2024-01-01");
        assert_eq!(utc_date(1_735_689_600_000), "2025-01-01");
    }
}
