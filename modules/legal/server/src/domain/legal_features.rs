//! Native Legal feature-workflow domain rules.
//!
//! Faithful port of the retained TypeScript feature specs
//! (`modules/legal/ui/src/lib/legal/features-domain.ts`): the ten workflow
//! categories, their fields, state machines, evidence/independent-review
//! states, field choices and the privacy-case decision rules. Category,
//! table and applicable-kind triples stay consistent with
//! `crate::domain::auxiliary::FEATURE_SPECS` (asserted in tests).
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

/// Retained `fail()` equivalent (422 `LEGAL_INVALID`). The TypeScript messages
/// interpolate the offending field; the native error type is static-text, so
/// callers pass the closest static wording.
pub fn legal_invalid(message: &'static str) -> BusinessError {
    invalid("LEGAL_INVALID", message)
}

/// `true` when `value` is a `YYYY-MM-DD` string naming a real calendar date,
/// mirroring the retained `dateSchema` (shape plus round-trip check).
pub fn valid_calendar_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |start: usize, len: usize| -> Option<i64> {
        let mut out: i64 = 0;
        for byte in &bytes[start..start + len] {
            if !byte.is_ascii_digit() {
                return None;
            }
            out = out * 10 + i64::from(byte - b'0');
        }
        Some(out)
    };
    let (Some(year), Some(month), Some(day)) = (digits(0, 4), digits(5, 2), digits(8, 2)) else {
        return false;
    };
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Days since the Unix epoch for a civil date (Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Epoch milliseconds for an ISO-8601 timestamp with timezone of the shape
/// `YYYY-MM-DDTHH:MM:SS(.fff)?(Z|±HH:MM)`, or `None` when malformed. Mirrors
/// the retained privacy-case `knownAt` validation, without a date library.
pub fn iso8601_millis(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 20 || bytes[10] != b'T' || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    if !valid_calendar_date(&value[..10]) {
        return None;
    }
    let pair = |start: usize| -> Option<i64> {
        let hi = bytes[start];
        let lo = bytes[start + 1];
        if !hi.is_ascii_digit() || !lo.is_ascii_digit() {
            return None;
        }
        Some(i64::from(hi - b'0') * 10 + i64::from(lo - b'0'))
    };
    let (hour, minute, second) = (pair(11)?, pair(14)?, pair(17)?);
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut rest = &value[19..];
    let mut millis: i64 = 0;
    if let Some(stripped) = rest.strip_prefix('.') {
        let digits = stripped.chars().take_while(|c| c.is_ascii_digit()).count();
        if !(1..=3).contains(&digits) {
            return None;
        }
        let mut scale = 100i64;
        for ch in stripped[..digits].chars() {
            millis += i64::from(ch as u32 - '0' as u32) * scale;
            scale /= 10;
        }
        rest = &stripped[digits..];
    }
    let offset_millis: i64 = if rest == "Z" {
        0
    } else if rest.len() == 6
        && (rest.starts_with('+') || rest.starts_with('-'))
        && rest.as_bytes()[3] == b':'
    {
        let sign = if rest.starts_with('-') { -1 } else { 1 };
        let oh: i64 = rest[1..3].parse().ok()?;
        let om: i64 = rest[4..6].parse().ok()?;
        if oh > 23 || om > 59 {
            return None;
        }
        sign * (oh * 3_600_000 + om * 60_000)
    } else {
        return None;
    };
    let day = i64::from_str_radix(&value[8..10], 10).ok()?;
    let month = i64::from_str_radix(&value[5..7], 10).ok()?;
    let year = i64::from_str_radix(&value[..4], 10).ok()?;
    Some(
        days_from_civil(year, month, day) * 86_400_000
            + hour * 3_600_000
            + minute * 60_000
            + second * 1_000
            + millis
            - offset_millis,
    )
}

/// One retained feature field. `field_type` is `None` for the retained
/// `textarea` default.
pub struct FeatureFieldSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub field_type: Option<&'static str>,
    pub required: bool,
}

const fn field(key: &'static str, label: &'static str) -> FeatureFieldSpec {
    FeatureFieldSpec {
        key,
        label,
        field_type: None,
        required: true,
    }
}

const fn optional(key: &'static str, label: &'static str) -> FeatureFieldSpec {
    FeatureFieldSpec {
        key,
        label,
        field_type: None,
        required: false,
    }
}

const fn number_field(key: &'static str, label: &'static str) -> FeatureFieldSpec {
    FeatureFieldSpec {
        key,
        label,
        field_type: Some("number"),
        required: false,
    }
}

/// One retained workflow category: label, fields, state machine and the
/// evidence / independent-review state sets. Table and applicable Legal
/// kinds live in `crate::domain::auxiliary::FEATURE_SPECS`.
pub struct FeatureSpec {
    pub category: &'static str,
    pub label: &'static str,
    pub fields: &'static [FeatureFieldSpec],
    pub states: &'static [(&'static str, &'static [&'static str])],
    pub initial: &'static str,
    pub evidence_states: &'static [&'static str],
    pub independent_states: &'static [&'static str],
}

const CASE_EVENT: FeatureSpec = FeatureSpec {
    category: "case_event",
    label: "Hearings, filings and case actions",
    fields: &[
        field(
            "eventType",
            "Hearing / filing / order / appeal / settlement / enforcement",
        ),
        field("authority", "Court or authority"),
        field("details", "Action and requirements"),
        optional("evidence", "Order, filing receipt or outcome"),
    ],
    states: &[
        ("planned", &["in_progress", "cancelled"]),
        ("in_progress", &["review", "completed", "cancelled"]),
        ("review", &["approved", "in_progress", "rejected"]),
        ("approved", &["completed"]),
        ("completed", &[]),
        ("cancelled", &[]),
        ("rejected", &["planned"]),
    ],
    initial: "planned",
    evidence_states: &["review", "completed"],
    independent_states: &["approved"],
};

const COMPLIANCE_ACTION: FeatureSpec = FeatureSpec {
    category: "compliance_action",
    label: "Controls, findings and remediation",
    fields: &[
        field("control", "Requirement and control"),
        field("assessment", "Applicability, assessment and finding"),
        optional("remediation", "Corrective action"),
        optional("evidence", "Audit or remediation evidence"),
    ],
    states: &[
        ("open", &["remediation", "review", "not_applicable"]),
        ("remediation", &["review"]),
        ("review", &["verified", "remediation"]),
        ("verified", &["closed"]),
        ("not_applicable", &["open"]),
        ("closed", &["open"]),
    ],
    initial: "open",
    evidence_states: &["review", "verified", "not_applicable"],
    independent_states: &["verified"],
};

const PRIVACY_CASE: FeatureSpec = FeatureSpec {
    category: "privacy_case",
    label: "Data-subject requests and breaches",
    fields: &[
        field("caseType", "subject_request / breach / processing"),
        field("basis", "Purpose, legal basis and applicable rule"),
        field("scope", "Data, subjects, systems and recipients"),
        optional("assessment", "Identity verification or impact assessment"),
        optional("response", "Response, notification and remediation"),
        optional("evidence", "Response / notification receipt"),
        optional("knownAt", "Known event time (ISO 8601 with timezone)"),
        optional("riskLevel", "Risk: low / medium / high"),
        optional(
            "notificationDecision",
            "Notification: required / not_required / pending",
        ),
        optional("notificationBasis", "Notification decision basis"),
        optional(
            "identityVerification",
            "Identity: verified / missing_information / not_verified",
        ),
        optional("missingInformation", "Information still required"),
        optional(
            "thirdPartyData",
            "Third-party data: none / present / unknown",
        ),
        optional(
            "thirdPartyHandling",
            "Third-party handling: redacted / separate_consent / restricted_review",
        ),
        optional(
            "responseDecision",
            "Response: provide / partial / refuse / notify / no_notification",
        ),
        optional(
            "refusalReason",
            "Reason for refusing or limiting the response",
        ),
    ],
    states: &[
        (
            "received",
            &["awaiting_information", "assessed", "rejected"],
        ),
        ("awaiting_information", &["assessed", "rejected"]),
        (
            "assessed",
            &["awaiting_information", "in_progress", "review"],
        ),
        ("in_progress", &["review"]),
        (
            "review",
            &["approved", "in_progress", "awaiting_information"],
        ),
        ("approved", &["responded"]),
        ("responded", &["closed"]),
        ("closed", &["received"]),
        ("rejected", &[]),
    ],
    initial: "received",
    evidence_states: &[
        "awaiting_information",
        "assessed",
        "responded",
        "closed",
        "rejected",
    ],
    independent_states: &["approved", "rejected"],
};

const CORPORATE_ACTION: FeatureSpec = FeatureSpec {
    category: "corporate_action",
    label: "Corporate filings and permit renewals",
    fields: &[
        field("actionType", "Meeting / resolution / filing / renewal"),
        field("authority", "Authority and submission channel"),
        field("requirements", "Required documents and conditions"),
        optional("evidence", "Minutes, resolution, receipt or renewed permit"),
    ],
    states: &[
        ("preparing", &["review", "cancelled"]),
        ("review", &["approved", "preparing", "rejected"]),
        ("approved", &["submitted"]),
        ("submitted", &["completed", "preparing"]),
        ("completed", &[]),
        ("cancelled", &[]),
        ("rejected", &["preparing"]),
    ],
    initial: "preparing",
    evidence_states: &["review", "submitted", "completed"],
    independent_states: &["approved"],
};

const IP_ACTION: FeatureSpec = FeatureSpec {
    category: "ip_action",
    label: "IP prosecution, renewal and infringement",
    fields: &[
        field(
            "actionType",
            "Application / response / renewal / infringement",
        ),
        field("authority", "Jurisdiction and authority"),
        field("requirements", "Classes, required action and grounds"),
        optional(
            "evidence",
            "Filing, payment, decision or settlement evidence",
        ),
    ],
    states: &[
        ("preparing", &["review", "cancelled"]),
        ("review", &["approved", "preparing", "rejected"]),
        ("approved", &["filed"]),
        ("filed", &["examined", "completed", "rejected"]),
        ("examined", &["preparing", "completed", "rejected"]),
        ("completed", &[]),
        ("cancelled", &[]),
        ("rejected", &["preparing"]),
    ],
    initial: "preparing",
    evidence_states: &["filed", "completed"],
    independent_states: &["approved"],
};

const COUNSEL_ENTRY: FeatureSpec = FeatureSpec {
    category: "counsel_entry",
    label: "Conflict review, time and fees",
    fields: &[
        field("entryType", "conflict / time / fee / invoice"),
        field("description", "Work, related parties and conflict search"),
        number_field("minutes", "Minutes"),
        number_field("amount", "Amount in minor currency units"),
        optional("evidence", "Timesheet, invoice or conflict review evidence"),
    ],
    states: &[
        ("draft", &["submitted", "cancelled"]),
        ("submitted", &["approved", "rejected", "draft"]),
        ("approved", &["billed", "closed"]),
        ("billed", &["closed"]),
        ("rejected", &["draft"]),
        ("closed", &[]),
        ("cancelled", &[]),
    ],
    initial: "draft",
    evidence_states: &["submitted", "billed"],
    independent_states: &["approved"],
};

const SCHEDULE: FeatureSpec = FeatureSpec {
    category: "schedule",
    label: "Commitments and scheduled deliverables",
    fields: &[
        field(
            "scheduleType",
            "Delivery / payment / notice / guarantee / insurance / renewal",
        ),
        field("requirement", "Required action"),
        number_field("amount", "Amount in minor currency units"),
        optional("evidence", "Completion evidence"),
    ],
    states: &[
        ("pending", &["in_progress", "waiver_review"]),
        ("in_progress", &["completed", "waiver_review"]),
        ("waiver_review", &["waived", "pending"]),
        ("waived", &[]),
        ("completed", &["in_progress"]),
    ],
    initial: "pending",
    evidence_states: &["completed", "waiver_review"],
    independent_states: &["waived"],
};

const CUSTODY: FeatureSpec = FeatureSpec {
    category: "custody",
    label: "Evidence custody and transfers",
    fields: &[
        field("documentId", "Document version ID"),
        field("from", "Transferor and location"),
        field("to", "Recipient and location"),
        field("purpose", "Purpose and condition"),
        optional("evidence", "Receipt and integrity observation"),
    ],
    states: &[
        ("prepared", &["transferred", "cancelled"]),
        ("transferred", &["received", "disputed"]),
        ("received", &[]),
        ("disputed", &["received"]),
        ("cancelled", &[]),
    ],
    initial: "prepared",
    evidence_states: &["transferred", "received", "disputed"],
    independent_states: &["received"],
};

const POLICY_ACK: FeatureSpec = FeatureSpec {
    category: "policy_ack",
    label: "Policy acknowledgement",
    fields: &[
        field("documentId", "Policy document version ID"),
        field("instruction", "Acknowledgement instruction"),
        optional("evidence", "Acknowledgement statement"),
    ],
    states: &[("pending", &["acknowledged"]), ("acknowledged", &[])],
    initial: "pending",
    evidence_states: &["acknowledged"],
    independent_states: &[],
};

const INTAKE: FeatureSpec = FeatureSpec {
    category: "intake",
    label: "Information requests and responses",
    fields: &[
        field("question", "Information required"),
        optional("response", "Response"),
        optional("evidence", "Response evidence"),
    ],
    states: &[
        ("requested", &["responded", "cancelled"]),
        ("responded", &["accepted", "requested"]),
        ("accepted", &[]),
        ("cancelled", &[]),
    ],
    initial: "requested",
    evidence_states: &["responded"],
    independent_states: &[],
};

/// Every retained feature workflow spec, in retained order.
pub const FEATURE_WORKFLOW_SPECS: [&FeatureSpec; 10] = [
    &CASE_EVENT,
    &COMPLIANCE_ACTION,
    &PRIVACY_CASE,
    &CORPORATE_ACTION,
    &IP_ACTION,
    &COUNSEL_ENTRY,
    &SCHEDULE,
    &CUSTODY,
    &POLICY_ACK,
    &INTAKE,
];

/// The retained workflow spec for one category, if it is a current kind.
pub fn feature_spec(category: &str) -> Option<&'static FeatureSpec> {
    FEATURE_WORKFLOW_SPECS
        .iter()
        .find(|spec| spec.category == category)
        .copied()
}

/// Allowed transitions out of `state` in this workflow (empty when the
/// state is unknown or terminal).
pub fn feature_next_states(spec: &FeatureSpec, state: &str) -> &'static [&'static str] {
    spec.states
        .iter()
        .find(|(name, _)| *name == state)
        .map(|(_, next)| *next)
        .unwrap_or(&[])
}

const PRIVACY_FIELD_CHOICES: [(&str, &[&str]); 7] = [
    ("caseType", &["subject_request", "breach", "processing"]),
    ("riskLevel", &["low", "medium", "high"]),
    (
        "notificationDecision",
        &["required", "not_required", "pending"],
    ),
    (
        "identityVerification",
        &["verified", "missing_information", "not_verified"],
    ),
    ("thirdPartyData", &["none", "present", "unknown"]),
    (
        "thirdPartyHandling",
        &["redacted", "separate_consent", "restricted_review"],
    ),
    (
        "responseDecision",
        &["provide", "partial", "refuse", "notify", "no_notification"],
    ),
];

fn field_choices(category: &str) -> &'static [(&'static str, &'static [&'static str])] {
    match category {
        "case_event" => &[(
            "eventType",
            &[
                "hearing",
                "filing",
                "order",
                "appeal",
                "settlement",
                "enforcement",
            ],
        )],
        "corporate_action" => &[(
            "actionType",
            &["meeting", "resolution", "filing", "renewal"],
        )],
        "ip_action" => &[(
            "actionType",
            &["application", "response", "renewal", "infringement"],
        )],
        "schedule" => &[(
            "scheduleType",
            &[
                "delivery",
                "payment",
                "notice",
                "guarantee",
                "insurance",
                "renewal",
            ],
        )],
        "privacy_case" => &PRIVACY_FIELD_CHOICES,
        "counsel_entry" => &[("entryType", &["conflict", "time", "fee", "invoice"])],
        _ => &[],
    }
}

fn get<'a>(data: &'a std::collections::BTreeMap<String, String>, key: &str) -> &'a str {
    data.get(key).map(String::as_str).unwrap_or_default()
}

/// Retained privacy-case validation: field choices, a timezone-bearing
/// known-at instant not in the future, and a known-at instant for breaches.
pub fn validate_privacy_case(
    data: &std::collections::BTreeMap<String, String>,
    now: i64,
) -> Result<(), BusinessError> {
    for (field, values) in PRIVACY_FIELD_CHOICES {
        let value = get(data, field);
        if !value.is_empty() && !values.contains(&value) {
            return Err(legal_invalid("Choose a valid privacy decision field."));
        }
    }
    let known_at = get(data, "knownAt");
    if !known_at.is_empty() {
        if known_at.len() < 10 || !valid_calendar_date(&known_at[..10]) {
            return Err(legal_invalid("Use a valid calendar date."));
        }
        let Some(millis) = iso8601_millis(known_at) else {
            return Err(legal_invalid(
                "Known event time requires an ISO 8601 timestamp with a timezone.",
            ));
        };
        if millis > now {
            return Err(legal_invalid("Known event time cannot be in the future."));
        }
    }
    if get(data, "caseType") == "breach" && known_at.is_empty() {
        return Err(legal_invalid(
            "Record when the breach became known, independently of ticket creation.",
        ));
    }
    Ok(())
}

/// Retained `parseFeature` data validation over an already shape-checked
/// input: known fields only, required fields present, number fields are
/// nonnegative whole units, privacy rules and workflow field choices.
pub fn validate_feature_data(
    category: &str,
    data: &std::collections::BTreeMap<String, String>,
    now: i64,
) -> Result<(), BusinessError> {
    let spec = feature_spec(category)
        .ok_or_else(|| legal_invalid("Choose a current Legal feature category."))?;
    for key in data.keys() {
        if !spec.fields.iter().any(|f| f.key == key.as_str()) {
            return Err(legal_invalid("Remove unknown workflow fields."));
        }
    }
    for f in spec.fields {
        let value = get(data, f.key);
        if f.required && value.trim().is_empty() {
            return Err(legal_invalid("Complete the required workflow fields."));
        }
        if !value.is_empty()
            && f.field_type == Some("number")
            && !(value.len() <= 14 && value.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(legal_invalid(
                "Use nonnegative whole units for numeric workflow fields.",
            ));
        }
    }
    if category == "privacy_case" {
        validate_privacy_case(data, now)?;
    }
    for (field, values) in field_choices(category) {
        let value = get(data, field);
        if !value.is_empty() && !values.contains(&value) {
            return Err(legal_invalid("Choose a valid workflow field value."));
        }
    }
    Ok(())
}

/// Retained privacy decision gate for a transition target state. Returns
/// the blocking reason, or `None` when the decision may proceed.
pub fn privacy_decision_error(
    data: &std::collections::BTreeMap<String, String>,
    state: &str,
) -> Option<&'static str> {
    let has = |key: &str| !get(data, key).trim().is_empty();
    if state == "awaiting_information" && !has("missingInformation") {
        return Some("Record the information still required.");
    }
    if ["assessed", "review", "approved", "responded", "closed"].contains(&state) {
        if !has("assessment") {
            return Some("Record the identity or impact assessment.");
        }
        if get(data, "caseType") == "subject_request" {
            if get(data, "identityVerification").is_empty()
                || get(data, "thirdPartyData").is_empty()
            {
                return Some(
                    "Record identity verification and whether third-party data is present.",
                );
            }
            if state != "assessed" && get(data, "identityVerification") != "verified" {
                return Some(
                    "Obtain the missing identity information before independent response review.",
                );
            }
            if state != "assessed" && get(data, "thirdPartyData") == "unknown" {
                return Some("Assess third-party data before independent response review.");
            }
            if state != "assessed"
                && get(data, "thirdPartyData") == "present"
                && !has("thirdPartyHandling")
            {
                return Some("Record how third-party data will be protected.");
            }
            if state != "assessed"
                && !["provide", "partial", "refuse"].contains(&get(data, "responseDecision"))
            {
                return Some("Choose the proposed data-subject response.");
            }
            if ["partial", "refuse"].contains(&get(data, "responseDecision"))
                && !has("refusalReason")
            {
                return Some("Record the reason for limiting or refusing the response.");
            }
        }
        if get(data, "caseType") == "breach" && state != "assessed" {
            if get(data, "riskLevel").is_empty()
                || !["required", "not_required"].contains(&get(data, "notificationDecision"))
                || !has("notificationBasis")
            {
                return Some(
                    "Review the risk and a reasoned notification decision before approval.",
                );
            }
            let expected = if get(data, "notificationDecision") == "required" {
                "notify"
            } else {
                "no_notification"
            };
            if get(data, "responseDecision") != expected {
                return Some("The response must match the reviewed notification decision.");
            }
        }
    }
    if state == "rejected"
        && (get(data, "responseDecision") != "refuse" || !has("refusalReason") || !has("response"))
    {
        return Some(
            "A refused request requires a reason and the response to be independently reviewed.",
        );
    }
    if ["responded", "closed"].contains(&state) && !has("response") {
        return Some("Retain the response or notification evidence.");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::auxiliary::FEATURE_SPECS;
    use std::collections::BTreeMap;

    fn data(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn specs_cover_every_retained_category() {
        assert_eq!(FEATURE_WORKFLOW_SPECS.len(), FEATURE_SPECS.len());
        for (category, _, _) in FEATURE_SPECS {
            assert!(feature_spec(category).is_some(), "{category}");
        }
        for spec in FEATURE_WORKFLOW_SPECS {
            assert!(!spec.label.is_empty());
            assert!(
                spec.states.iter().any(|(name, _)| *name == spec.initial),
                "{} initial state must exist",
                spec.category
            );
            for (_, next) in spec.states {
                for target in *next {
                    assert!(
                        spec.states.iter().any(|(name, _)| name == target),
                        "{} -> {target} must be a known state",
                        spec.category
                    );
                }
            }
        }
    }

    #[test]
    fn calendar_dates_round_trip() {
        assert!(valid_calendar_date("2026-02-28"));
        assert!(valid_calendar_date("2024-02-29"));
        assert!(!valid_calendar_date("2026-02-29"));
        assert!(!valid_calendar_date("2026-13-01"));
        assert!(!valid_calendar_date("2026-1-01"));
        assert!(!valid_calendar_date("2026-01-32"));
        assert!(!valid_calendar_date("abcd-01-01"));
    }

    #[test]
    fn iso8601_requires_timezone_and_real_instant() {
        // 2026-01-01T00:00:00Z is 1767225600000 epoch millis.
        assert_eq!(
            iso8601_millis("2026-01-01T00:00:00Z"),
            Some(1_767_225_600_000)
        );
        assert_eq!(
            iso8601_millis("2026-01-01T01:00:00+01:00"),
            Some(1_767_225_600_000)
        );
        assert_eq!(
            iso8601_millis("2026-01-01T00:00:00.250Z"),
            Some(1_767_225_600_250)
        );
        assert_eq!(iso8601_millis("2026-01-01T00:00:00"), None);
        assert_eq!(iso8601_millis("2026-02-30T00:00:00Z"), None);
        assert_eq!(iso8601_millis("2026-01-01 00:00:00Z"), None);
    }

    #[test]
    fn feature_data_validation_matches_retained_rules() {
        let now = 1_767_225_600_000;
        // Unknown field.
        assert!(
            validate_feature_data("intake", &data(&[("question", "Q?"), ("bogus", "x")]), now)
                .is_err()
        );
        // Missing required field.
        assert!(validate_feature_data("intake", &data(&[]), now).is_err());
        // Valid minimal intake.
        assert!(validate_feature_data("intake", &data(&[("question", "Q?")]), now).is_ok());
        // Number fields must be whole units.
        assert!(
            validate_feature_data(
                "counsel_entry",
                &data(&[
                    ("entryType", "time"),
                    ("description", "d"),
                    ("amount", "12.5")
                ]),
                now
            )
            .is_err()
        );
        assert!(
            validate_feature_data(
                "counsel_entry",
                &data(&[
                    ("entryType", "time"),
                    ("description", "d"),
                    ("amount", "1250")
                ]),
                now
            )
            .is_ok()
        );
        // Invalid workflow choice.
        assert!(
            validate_feature_data(
                "case_event",
                &data(&[("eventType", "party"), ("authority", "a"), ("details", "d")]),
                now
            )
            .is_err()
        );
        // Breach without known-at instant.
        assert!(
            validate_feature_data(
                "privacy_case",
                &data(&[("caseType", "breach"), ("basis", "b"), ("scope", "s"),]),
                now
            )
            .is_err()
        );
        // Future known-at instant.
        assert!(
            validate_feature_data(
                "privacy_case",
                &data(&[
                    ("caseType", "breach"),
                    ("basis", "b"),
                    ("scope", "s"),
                    ("knownAt", "2027-01-01T00:00:00Z"),
                ]),
                now
            )
            .is_err()
        );
    }

    #[test]
    fn privacy_decision_gate_matches_retained_rules() {
        let base = data(&[("caseType", "subject_request"), ("assessment", "done")]);
        assert!(privacy_decision_error(&base, "assessed").is_some());
        let mut ready = base.clone();
        ready.insert("identityVerification".into(), "verified".into());
        ready.insert("thirdPartyData".into(), "none".into());
        assert_eq!(privacy_decision_error(&ready, "assessed"), None);
        assert!(privacy_decision_error(&ready, "review").is_some());
        ready.insert("responseDecision".into(), "provide".into());
        assert_eq!(privacy_decision_error(&ready, "review"), None);
        // Rejected requires refuse + reason + response.
        assert!(privacy_decision_error(&ready, "rejected").is_some());
    }
}
