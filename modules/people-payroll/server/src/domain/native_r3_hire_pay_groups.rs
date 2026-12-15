//! Pure contract for the exact route
//! `GET|POST /api/v1/holdings/{holdingSlug}/people/hire-handoffs/{id}/pay-groups`.
//!
//! Parity sources: the retired Next handler (`route.ts`: GET answers
//! `{data: hireHandoffWorkspace(actor, id, {strictProduct: true})}`
//! with `Cache-Control: private, no-store`; POST checks Origin first,
//! then `Idempotency-Key: COMMAND_KEY_REQUIRED`, strict
//! `hireHandoffPayGroupSchema` body, 201 `{data}`), workspace shaping
//! (`hire-handoff-workspace.ts`), creation command
//! (`createHireHandoffPayGroup` over `withHireHandoffPayGroupCommand`),
//! and the zod gates (`domain/hire-handoff-pay-group.ts`,
//! `payGroupSchema` in `domain/people-payroll.ts`).
//!
//! This module owns only pure dispatch facts: bounded identifiers,
//! strict body validation, normalization, the replay envelope,
//! accepted-hire eligibility, the GET workspace enrichment decision,
//! and error codes. Execution stays with the retained sibling
//! engines: POST (serializable unit, `leases()` fences, queued
//! authority, purchase boundary, envelope replay/commit, image
//! witnesses) in `native_r3_hire_handoff_pay_group`; GET reads in
//! `native_r3_people_core`; GET purchase/can-create gate in
//! `PgHireWorkspaceGate`. No SQL lives here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};

pub const PATH: &str = "/api/v1/holdings/{holding_slug}/people/hire-handoffs/{id}/pay-groups";
pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_KEY: usize = 180;
/// TS bounded identity fields (`z.string().min(1).max(180)`).
pub const MAX_ID: usize = 180;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

/// Bounded WorkContext facts the gateway mints for this route.
/// `assignment_id` stays optional: GET strict verification and the
/// can-create gate must never synthesize one (absent answers false /
/// authority denial downstream); POST requires it at dispatch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Actor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    pub permissions: Vec<String>,
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID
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

fn exact_keys(body: &Value, allowed: &[&str]) -> bool {
    match body.as_object() {
        Some(map) => {
            let mut got: Vec<&str> = map.keys().map(String::as_str).collect();
            let mut want = allowed.to_vec();
            got.sort_unstable();
            want.sort_unstable();
            got == want
        }
        None => false,
    }
}

fn subset_keys(body: &Value, allowed: &[&str]) -> bool {
    match body.as_object() {
        Some(map) => map.keys().all(|key| allowed.contains(&key.as_str())),
        None => false,
    }
}

fn str_field<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

fn positive_int(body: &Value, key: &str) -> bool {
    body.get(key).and_then(Value::as_i64).is_some_and(|v| v > 0)
}

/// `payGroupSchema.strict()`: required name (trimmed 1..=120),
/// countryCode (2 chars), currency (3 chars), frequency enum;
/// optional timezone (1..=80), overtimeMultiplierBps (10000..=50000),
/// prorationMethod enum. Length checks here; trim/uppercase/defaults
/// in `normalize_input`, exactly as the retired zod transforms do.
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

/// `hireHandoffPayGroupSchema` (strict outer object): both expected
/// versions positive ints, `input` a strict pay-group object.
pub fn valid_hire_pay_group(body: &Value) -> bool {
    exact_keys(
        body,
        &["expectedOfferVersion", "expectedCandidateVersion", "input"],
    ) && positive_int(body, "expectedOfferVersion")
        && positive_int(body, "expectedCandidateVersion")
        && body.get("input").is_some_and(valid_pay_group)
}

/// Normalized `payGroupSchema` output (zod trim/uppercase/defaults).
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

/// Retained `hireHandoffPayGroupEnvelope(handoffId, input)`: replay
/// and commit bind this complete envelope, never the bare input.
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

/// Accepted-hire source facts the eligibility rule reads (retained
/// `talent_rd_hire_source_row` projection).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HireSourceFacts {
    pub offer_status: String,
    pub offer_version: i64,
    pub source_offer_version: i64,
    pub candidate_status: String,
    pub retention_until: String,
    pub consent_evidence: String,
    pub accepted_evidence: String,
    pub currency: String,
}

/// Retained `eligible(source)` (workspace and creation share it):
/// accepted, current offer version, active candidate, retention not
/// past the UTC `YYYY-MM-DD` day, both evidences non-blank.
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

pub fn has_permission(actor: &Actor, permission: &str) -> bool {
    actor.permissions.iter().any(|item| item == permission)
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_HIRE_PAY_GROUPS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin for this action.",
    )
}

pub fn command_key_required() -> BusinessError {
    invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

/// Retained `requirePermission(actor, "people.manage")` denial (GET
/// workspace and POST creation both gate on it first).
pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

/// Retained Company-HR scope denial (workspace rethrows
/// `companyScope` as this code/message; creation requires the same
/// scope plus `payroll.prepare` inside the sibling engine).
pub fn company_hr_scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_HR_SCOPE_REQUIRED",
        "Use a Company HR assignment for the handoff.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_HIRE_PAY_GROUPS_UNAVAILABLE",
        "The native People Payroll hire-handoffs pay-groups service is unavailable.",
    )
}

/// Retained workspace can-create short-circuit
/// (`hire-handoff-workspace.ts:28`): the expensive gate runs only
/// when there is no receipt, the source is eligible (`canConsume` is
/// exactly `!receipt && eligible` once receipt is null), and no
/// same-currency active pay group exists yet.
pub fn can_create_gate_needed(data: &Value) -> bool {
    data.get("receipt") == Some(&Value::Null)
        && data.get("canConsume") == Some(&Value::Bool(true))
        && data
            .get("payGroups")
            .and_then(Value::as_array)
            .is_some_and(|groups| groups.is_empty())
}

/// Retained workspace enrichment (`hire-handoff-workspace.ts:29`):
/// `canCreatePayGroup` appears only when true (conditional spread);
/// `purchase` appears only when the access read is defined (strict
/// GET always defines it on success). Codes are dropped by the gate.
pub fn enrich_workspace(data: Value, purchase: Option<Value>, can_create: bool) -> Value {
    let mut object = match data {
        Value::Object(map) => map,
        other => {
            let mut map = Map::new();
            map.insert("data".to_owned(), other);
            map
        }
    };
    if can_create {
        object.insert("canCreatePayGroup".to_owned(), Value::Bool(true));
    }
    if let Some(purchase) = purchase {
        object.insert("purchase".to_owned(), purchase);
    }
    Value::Object(object)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_body() -> Value {
        json!({
            "expectedOfferVersion": 3,
            "expectedCandidateVersion": 2,
            "input": {
                "name": " Monthly THB ",
                "countryCode": "th",
                "currency": "thb",
                "frequency": "monthly"
            }
        })
    }

    fn facts() -> HireSourceFacts {
        HireSourceFacts {
            offer_status: "accepted".into(),
            offer_version: 3,
            source_offer_version: 3,
            candidate_status: "active".into(),
            retention_until: "2026-12-31".into(),
            consent_evidence: "consent".into(),
            accepted_evidence: "accepted".into(),
            currency: "THB".into(),
        }
    }

    #[test]
    fn strict_body_gates_match_the_retired_schemas() {
        assert!(valid_hire_pay_group(&valid_body()));
        for mutate in [
            json!({"expectedOfferVersion":0,"expectedCandidateVersion":2,"input":{}}),
            json!({"expectedOfferVersion":3,"expectedCandidateVersion":2,"input":{"name":"x","countryCode":"TH","currency":"THB","frequency":"monthly"},"extra":1}),
        ] {
            assert!(!valid_hire_pay_group(&mutate), "{mutate}");
        }
        let bad_input = json!({"name":" ","countryCode":"THA","currency":"THB","frequency":"daily","overtimeMultiplierBps":1,"prorationMethod":"weekly","extra":true});
        assert!(!valid_pay_group(&bad_input));
        let defaults = json!({"name":"x","countryCode":"TH","currency":"THB","frequency":"weekly"});
        assert!(valid_pay_group(&defaults));
    }

    #[test]
    fn normalize_applies_trim_uppercase_and_defaults() {
        let (offer, candidate, input) = normalize_input(&valid_body()).unwrap();
        assert_eq!((offer, candidate), (3, 2));
        assert_eq!(input.name, "Monthly THB");
        assert_eq!(input.country_code, "TH");
        assert_eq!(input.currency, "THB");
        assert_eq!(input.timezone, "UTC");
        assert_eq!(input.overtime_bps, 15_000);
        assert_eq!(input.proration_method, "calendar_days");
        let env = envelope("handoff-1", offer, candidate, &input);
        assert_eq!(env["hireHandoffId"], json!("handoff-1"));
        assert_eq!(env["input"]["name"], json!("Monthly THB"));
    }

    #[test]
    fn eligibility_and_utc_date_match_the_retained_rule() {
        assert!(eligible(&facts(), "2026-12-31"));
        assert!(!eligible(&facts(), "2027-01-01"));
        let mut stale_version = facts();
        stale_version.source_offer_version = 2;
        assert!(!eligible(&stale_version, "2026-12-31"));
        let mut blank = facts();
        blank.accepted_evidence = "  ".into();
        assert!(!eligible(&blank, "2026-12-31"));
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(1_700_000_000_000), "2023-11-14");
    }

    #[test]
    fn workspace_enrichment_keeps_conditional_spread_semantics() {
        let data = json!({
            "companyId": "co-1",
            "receipt": null,
            "payGroups": [],
            "people": [],
            "canConsume": true
        });
        assert!(can_create_gate_needed(&data));
        let enriched = enrich_workspace(
            data.clone(),
            Some(json!({"newWork": true, "settleExisting": true, "history": true, "revision": 4})),
            true,
        );
        assert_eq!(enriched["canCreatePayGroup"], json!(true));
        assert_eq!(enriched["purchase"]["revision"], json!(4));
        let plain = enrich_workspace(data, None, false);
        assert!(plain.get("canCreatePayGroup").is_none());
        assert!(plain.get("purchase").is_none());
        let consumed = json!({"receipt": {"id": "r-1"}, "canConsume": false, "payGroups": []});
        assert!(!can_create_gate_needed(&consumed));
    }

    #[test]
    fn bounded_identities_reject_forged_values() {
        assert!(valid_id("paygrp-0123.ab:cd"));
        assert!(!valid_id("bad id"));
        assert!(!valid_id(""));
        assert!(valid_slug("acme-co_1"));
        assert!(!valid_slug("Acme"));
        assert!(valid_origin("https://acme.test"));
        assert!(!valid_origin("https://user@acme.test"));
        assert!(!valid_origin("http://acme.test"));
    }
}
