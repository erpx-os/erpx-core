//! Pure DTOs, schema gate and decision order for
//! `POST .../people/hire-handoffs[/consume]` (`consumeHireHandoff`).
//! Mirrors `domain/people-handoffs.ts` (`hireConsumptionSchema`,
//! `companyScope`) and the retained application checks in
//! `application/people-handoffs.ts:26-38`, in order. No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OPERATION: &str = "people.hire-handoff.consume";
pub const MAX_BODY: usize = 64 * 1024;

/// Gateway-trusted actor for the consume gate.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HireActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl HireActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Parsed `hireConsumptionSchema` (strict object, schema order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HireInput {
    pub handoff_id: String,
    pub expected_offer_version: i64,
    pub expected_candidate_version: i64,
    pub country_code: String,
    pub pay_group_id: String,
    pub reconcile_person_id: Option<String>,
    pub expected_person_version: Option<i64>,
    pub evidence_ref: String,
}

/// `talent_rd_hire_source_row` projection (retained `Source` fields the
/// application reads, plus the digest bind set).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SourceRow {
    pub id: String,
    pub offer_id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub candidate_id: String,
    pub source_offer_version: i64,
    pub offer_version: i64,
    pub offer_status: String,
    pub start_date: String,
    pub currency: String,
    pub base_amount_minor: i64,
    pub job_title: String,
    pub candidate_version: i64,
    pub candidate_status: String,
    pub retention_until: String,
    pub legal_name: String,
    pub email: String,
    pub phone: Option<String>,
    pub privacy_hold: bool,
    pub accepted_evidence: Option<String>,
    pub consent_evidence: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayGroupRow {
    pub id: String,
    pub currency: String,
    pub frequency: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PersonRow {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub merged_into_id: Option<String>,
}

/// Retained consume result under `{data}` (201).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ConsumeResult {
    pub id: String,
    #[serde(rename = "handoffId")]
    pub handoff_id: String,
    #[serde(rename = "personId")]
    pub person_id: String,
    #[serde(rename = "engagementId")]
    pub engagement_id: String,
    #[serde(rename = "compensationId")]
    pub compensation_id: String,
    pub status: String,
    pub version: i64,
    pub reconciled: bool,
}

/// Decision bundle handed to the money port and the Pg unit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConsumePlan {
    pub source: SourceRow,
    pub group: PayGroupRow,
    pub result: ConsumeResult,
    pub digest: String,
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_HIRE_CONSUME_UNAVAILABLE",
        "The native People Payroll hire-handoff consume service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_HIRE_CONSUME_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn err(status: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(status, code, message)
}

pub fn permission_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn company_hr_scope_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "COMPANY_HR_SCOPE_REQUIRED",
        "Use a Company HR or Legal assignment for the handoff.",
    )
}

/// Retained gate order: `authorize(people.manage)` then `companyScope`.
pub fn require_consume(actor: &HireActor) -> Result<(), BusinessError> {
    if !actor.has("people.manage") {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(company_hr_scope_required());
    }
    Ok(())
}

pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Retained commit key gate (`nativePpLedgerCommit`):
/// `/^[a-zA-Z0-9:_.-]{8,180}$/`.
pub fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn validation() -> BusinessError {
    invalid(
        "VALIDATION_FAILED",
        "Use the exact hire-consumption fields with valid values.",
    )
}

fn positive(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .filter(|number| *number > 0 && value.as_u64().is_some())
}

fn text(value: &Value) -> Option<&str> {
    value.as_str()
}

/// Strict `hireConsumptionSchema`: unknown keys fail, `countryCode`
/// defaults to `TH` and uppercases, `evidenceRef` trims to 8..=2000.
pub fn parse_input(body: &Value) -> Result<HireInput, BusinessError> {
    let object = body.as_object().ok_or_else(validation)?;
    let allowed = [
        "handoffId",
        "expectedOfferVersion",
        "expectedCandidateVersion",
        "countryCode",
        "payGroupId",
        "reconcilePersonId",
        "expectedPersonVersion",
        "evidenceRef",
    ];
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(validation());
    }
    let required_text = |key: &str| -> Result<String, BusinessError> {
        object
            .get(key)
            .and_then(text)
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(validation)
    };
    let required_version = |key: &str| -> Result<i64, BusinessError> {
        object.get(key).and_then(positive).ok_or_else(validation)
    };
    let country_code = match object.get("countryCode") {
        None | Some(Value::Null) => "TH".to_owned(),
        Some(value) => {
            let raw = value.as_str().ok_or_else(validation)?;
            if raw.chars().count() != 2 {
                return Err(validation());
            }
            raw.to_uppercase()
        }
    };
    let reconcile_person_id = match object.get("reconcilePersonId") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|raw| !raw.is_empty())
                .ok_or_else(validation)?
                .to_owned(),
        ),
    };
    let expected_person_version = match object.get("expectedPersonVersion") {
        None | Some(Value::Null) => None,
        Some(value) => Some(positive(value).ok_or_else(validation)?),
    };
    let evidence_raw = required_text("evidenceRef")?;
    let evidence_ref = evidence_raw.trim().to_owned();
    if !(8..=2000).contains(&evidence_ref.chars().count()) {
        return Err(validation());
    }
    Ok(HireInput {
        handoff_id: required_text("handoffId")?,
        expected_offer_version: required_version("expectedOfferVersion")?,
        expected_candidate_version: required_version("expectedCandidateVersion")?,
        country_code,
        pay_group_id: required_text("payGroupId")?,
        reconcile_person_id,
        expected_person_version,
        evidence_ref,
    })
}

/// Parsed input in schema order (retained fingerprint consumes this,
/// never raw body key order; absent optionals are omitted, as
/// `JSON.stringify` drops `undefined`).
pub fn parsed_input_json(input: &HireInput) -> String {
    let mut out = format!(
        "{{\"handoffId\":{},\"expectedOfferVersion\":{},\"expectedCandidateVersion\":{},\"countryCode\":{},\"payGroupId\":{}",
        quoted(&input.handoff_id),
        input.expected_offer_version,
        input.expected_candidate_version,
        quoted(&input.country_code),
        quoted(&input.pay_group_id),
    );
    if let Some(person) = &input.reconcile_person_id {
        out += &format!(",\"reconcilePersonId\":{}", quoted(person));
    }
    if let Some(version) = input.expected_person_version {
        out += &format!(",\"expectedPersonVersion\":{version}");
    }
    out += &format!(",\"evidenceRef\":{}}}", quoted(&input.evidence_ref));
    out
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Retained workflow fingerprint (`nativePpLedgerCommit`): actor,
/// assignment, role, authority, company, branch, department,
/// operation, recordId, input — with the thin header actor's empty
/// role and null authority/branch/department (same thin-actor class
/// as the landed overtime slice; a receipt written by the retained
/// TS commit carries the full WorkContext and will not replay here).
pub fn request_hash(actor: &HireActor, input: &HireInput, record_id: &str) -> String {
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":\"\",\"authority\":null,\"company\":{},\"branch\":null,\"department\":null,\"operation\":\"{OPERATION}\",\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.company_id),
        quoted(record_id),
        parsed_input_json(input),
    ))
}

/// `ports.hash(JSON.stringify(source))` over the typed projection.
pub fn source_digest(source: &SourceRow) -> String {
    sha256_hex(&serde_json::to_string(source).unwrap_or_default())
}

/// UTC `YYYY-MM-DD` for a millisecond epoch (retained
/// `new Date(now).toISOString().slice(0,10)`).
pub fn today_of(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

/// Retained application checks in order (source, receipt, source
/// versions/status, privacy, pay group, reconcile, identity matches).
/// `person` is the reconcile read (only fetched when
/// `reconcilePersonId` is set); `matches` is always fetched.
#[allow(clippy::too_many_arguments)]
pub fn evaluate(
    input: &HireInput,
    source: Option<SourceRow>,
    receipt_exists: bool,
    group: Option<PayGroupRow>,
    matches: &[PersonRow],
    person: Option<&PersonRow>,
    key: &str,
    today: &str,
) -> Result<ConsumePlan, BusinessError> {
    let source = source.ok_or_else(|| {
        err(
            FailureKind::NotFound,
            "HIRE_HANDOFF_NOT_FOUND",
            "Hire handoff not found.",
        )
    })?;
    if receipt_exists {
        return Err(err(
            FailureKind::Conflict,
            "HIRE_HANDOFF_ALREADY_CONSUMED",
            "This accepted offer already has an immutable HR consumption receipt.",
        ));
    }
    if source.offer_status != "accepted"
        || source.offer_version != source.source_offer_version
        || source.offer_version != input.expected_offer_version
        || source.candidate_version != input.expected_candidate_version
    {
        return Err(err(
            FailureKind::Conflict,
            "HIRE_HANDOFF_SOURCE_CHANGED",
            "Review the current accepted offer and candidate revision before creating HR records.",
        ));
    }
    if source.candidate_status != "active"
        || source.retention_until.as_str() < today
        || source.consent_evidence.trim().is_empty()
        || source
            .accepted_evidence
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .is_empty()
    {
        return Err(err(
            FailureKind::Conflict,
            "HIRE_HANDOFF_PRIVACY_BLOCKED",
            "Active recruitment consent, retention and recorded offer acceptance are required.",
        ));
    }
    let group = group
        .filter(|group| group.currency == source.currency)
        .ok_or_else(|| {
            err(
                FailureKind::InvalidInput,
                "HIRE_PAY_GROUP_INVALID",
                "Choose an active same-currency Company pay group.",
            )
        })?;
    if input.reconcile_person_id.is_some() {
        let valid = person.is_some_and(|person| {
            Some(person.version) == input.expected_person_version
                && person.status == "active"
                && person.merged_into_id.is_none()
        });
        if !valid {
            return Err(err(
                FailureKind::Conflict,
                "HIRE_PERSON_CHANGED",
                "Review the current active unmerged HR identity revision.",
            ));
        }
    }
    if !matches.is_empty()
        && !person.is_some_and(|person| matches.iter().all(|row| row.id == person.id))
    {
        return Err(err(
            FailureKind::Conflict,
            "HIRE_IDENTITY_RECONCILIATION_REQUIRED",
            "Reconcile the existing Company person explicitly before consuming this offer.",
        ));
    }
    let reconciled = person.is_some();
    let person_id = person
        .map(|person| person.id.clone())
        .unwrap_or_else(|| format!("person-hire-{key}"));
    let result = ConsumeResult {
        id: format!("hire-consumption-{key}"),
        handoff_id: source.id.clone(),
        person_id,
        engagement_id: format!("engagement-hire-{key}"),
        compensation_id: format!("compensation-hire-{key}"),
        status: "consumed".to_owned(),
        version: 1,
        reconciled,
    };
    let digest = source_digest(&source);
    Ok(ConsumePlan {
        source,
        group,
        result,
        digest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> HireActor {
        HireActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "asg-1".into(),
            permissions: vec!["people.manage".into()],
            ..Default::default()
        }
    }

    fn input() -> HireInput {
        HireInput {
            handoff_id: "h-1".into(),
            expected_offer_version: 2,
            expected_candidate_version: 3,
            country_code: "TH".into(),
            pay_group_id: "pg-1".into(),
            reconcile_person_id: None,
            expected_person_version: None,
            evidence_ref: "evidence-1".into(),
        }
    }

    fn source() -> SourceRow {
        SourceRow {
            id: "h-1".into(),
            offer_id: "o-1".into(),
            company_id: "acme-co".into(),
            branch_id: "br-1".into(),
            department_id: None,
            candidate_id: "c-1".into(),
            source_offer_version: 2,
            offer_version: 2,
            offer_status: "accepted".into(),
            start_date: "2026-02-01".into(),
            currency: "THB".into(),
            base_amount_minor: 5000000,
            job_title: "Engineer".into(),
            candidate_version: 3,
            candidate_status: "active".into(),
            retention_until: "2026-12-31".into(),
            legal_name: "Ada".into(),
            email: "Ada@Example.com".into(),
            phone: None,
            privacy_hold: false,
            accepted_evidence: Some("offer-accepted".into()),
            consent_evidence: "consent".into(),
        }
    }

    fn group() -> PayGroupRow {
        PayGroupRow {
            id: "pg-1".into(),
            currency: "THB".into(),
            frequency: "monthly".into(),
        }
    }

    #[test]
    fn gate_order_permission_then_scope() {
        assert!(require_consume(&actor()).is_ok());
        let mut scoped = actor();
        scoped.branch_id = Some("br-1".into());
        assert_eq!(scoped_code(&scoped, &actor()), "COMPANY_HR_SCOPE_REQUIRED");
        let denied = HireActor::default();
        assert_eq!(
            require_consume(&denied).unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
    }

    fn scoped_code(scoped: &HireActor, _base: &HireActor) -> String {
        require_consume(scoped).unwrap_err().code.to_string()
    }

    #[test]
    fn schema_defaults_country_and_trims_evidence() {
        let body = serde_json::json!({
            "handoffId": "h-1",
            "expectedOfferVersion": 2,
            "expectedCandidateVersion": 3,
            "payGroupId": "pg-1",
            "evidenceRef": "  evidence-1  "
        });
        let parsed = parse_input(&body).unwrap();
        assert_eq!(parsed.country_code, "TH");
        assert_eq!(parsed.evidence_ref, "evidence-1");
        let bad = serde_json::json!({"handoffId": "h-1", "unknown": 1});
        assert!(parse_input(&bad).is_err());
        let lower = serde_json::json!({
            "handoffId": "h-1", "expectedOfferVersion": 1,
            "expectedCandidateVersion": 1, "countryCode": "th",
            "payGroupId": "pg-1", "evidenceRef": "evidence-1"
        });
        assert_eq!(parse_input(&lower).unwrap().country_code, "TH");
    }

    #[test]
    fn evaluate_order_and_ids() {
        let plan = evaluate(
            &input(),
            Some(source()),
            false,
            Some(group()),
            &[],
            None,
            "key-0001",
            "2026-01-15",
        )
        .unwrap();
        assert_eq!(plan.result.person_id, "person-hire-key-0001");
        assert_eq!(plan.result.id, "hire-consumption-key-0001");
        assert!(!plan.result.reconciled);

        let missing = evaluate(
            &input(),
            None,
            false,
            Some(group()),
            &[],
            None,
            "key-0001",
            "2026-01-15",
        )
        .unwrap_err();
        assert_eq!(missing.code, "HIRE_HANDOFF_NOT_FOUND");

        let consumed = evaluate(
            &input(),
            Some(source()),
            true,
            Some(group()),
            &[],
            None,
            "key-0001",
            "2026-01-15",
        )
        .unwrap_err();
        assert_eq!(consumed.code, "HIRE_HANDOFF_ALREADY_CONSUMED");

        let mut stale = source();
        stale.offer_version = 9;
        let changed = evaluate(
            &input(),
            Some(stale),
            false,
            Some(group()),
            &[],
            None,
            "key-0001",
            "2026-01-15",
        )
        .unwrap_err();
        assert_eq!(changed.code, "HIRE_HANDOFF_SOURCE_CHANGED");

        let mut wrong_group = group();
        wrong_group.currency = "USD".into();
        let invalid_group = evaluate(
            &input(),
            Some(source()),
            false,
            Some(wrong_group),
            &[],
            None,
            "key-0001",
            "2026-01-15",
        )
        .unwrap_err();
        assert_eq!(invalid_group.code, "HIRE_PAY_GROUP_INVALID");
    }

    #[test]
    fn evaluate_reconcile_and_match_rules() {
        let mut with_person = input();
        with_person.reconcile_person_id = Some("p-1".into());
        with_person.expected_person_version = Some(4);
        let person = PersonRow {
            id: "p-1".into(),
            version: 4,
            status: "active".into(),
            merged_into_id: None,
        };
        let plan = evaluate(
            &with_person,
            Some(source()),
            false,
            Some(group()),
            &[person.clone()],
            Some(&person),
            "key-0001",
            "2026-01-15",
        )
        .unwrap();
        assert_eq!(plan.result.person_id, "p-1");
        assert!(plan.result.reconciled);

        // Existing email match without explicit reconcile: blocked.
        let blocked = evaluate(
            &input(),
            Some(source()),
            false,
            Some(group()),
            &[person.clone()],
            None,
            "key-0001",
            "2026-01-15",
        )
        .unwrap_err();
        assert_eq!(blocked.code, "HIRE_IDENTITY_RECONCILIATION_REQUIRED");
    }

    #[test]
    fn today_matches_iso_dates() {
        assert_eq!(today_of(0), "1970-01-01");
        assert_eq!(today_of(1_704_067_200_000), "2024-01-01");
        assert_eq!(today_of(1_735_689_600_000), "2025-01-01");
    }

    #[test]
    fn fingerprint_uses_schema_order() {
        let parsed = parsed_input_json(&input());
        assert_eq!(
            parsed,
            r#"{"handoffId":"h-1","expectedOfferVersion":2,"expectedCandidateVersion":3,"countryCode":"TH","payGroupId":"pg-1","evidenceRef":"evidence-1"}"#
        );
        assert!(valid_commit_key("key-0001"));
        assert!(!valid_commit_key("short"));
    }
}
