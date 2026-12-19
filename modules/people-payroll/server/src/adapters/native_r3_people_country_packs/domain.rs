//! Pure response types and invariants for the native R3 country-packs read.
//! No `sqlx`, no `axum`, no I/O: the domain owns the DTO and value bounds;
//! PostgreSQL execution lives in `postgres`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};

/// The retained `listCountryPacks` read returns the raw projection rows with
/// snake_case column names and no further shaping. Field order is pinned by
/// the HTTP payload test so the JSON body is byte-identical to the TS route.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CountryPackRow {
    pub id: String,
    pub country_code: String,
    /// `version` is a text column in `hr_country_packs` (see createCountryPack).
    pub version: String,
    pub status: String,
    pub effective_from: Option<String>,
    pub effective_to: Option<String>,
    pub adapter_id: Option<String>,
    pub source_digest: Option<String>,
    pub record_version: i64,
    pub export_formats_json: serde_json::Value,
    pub validated_by: Option<String>,
    pub updated_at: String,
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_COUNTRY_PACKS_REQUEST_INVALID",
        "Use one bounded Company identity.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_COUNTRY_PACKS_READ_UNAVAILABLE",
        "The native People Payroll country-pack service is unavailable.",
    )
}

/// Bounded Company identity validation. The value travels only as a bind
/// parameter; this check rejects anything that could be mistaken for SQL.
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

/// Retained commit key guard (`nativePpCommit`): 422 COMMAND_KEY_REQUIRED.
pub fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn write_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_COUNTRY_PACKS_WRITE_UNAVAILABLE",
        "The native People Payroll country-pack write service is unavailable.",
    )
}

pub fn valid_command_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'.' || b == b'-')
}

/// Gateway work-context actor for the two writes (the `x-erpx-context-*`
/// header shape the payroll-run writes slice consumes). The retained
/// handler builds the actor from the authenticated session; composition
/// forwards the same bounded fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountryPackActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl CountryPackActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    /// Retained `samePerson(actor, userId)`: the gateway actor carries no
    /// `iam.personUserIds` list, so this is the direct user-id equality
    /// arm only (same deviation as the payroll-run writes slice).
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

pub fn require_permission(actor: &CountryPackActor, permission: &str) -> Result<(), BusinessError> {
    if actor.has(permission) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

/// `countryPackSchema` (`domain/people-payroll.ts:70-75`): countryCode is
/// length-2 then uppercased, version trimmed 1..=40, rules a record,
/// exportFormats items max 80 (no trim), max 20, default `[]`. Unknown
/// keys are stripped (zod object default), matching the retained parse.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreateCountryPackInput {
    pub country_code: String,
    pub version: String,
    pub rules: serde_json::Value,
    pub export_formats: Vec<String>,
}

impl CreateCountryPackInput {
    /// Parsed-input image hashed by both retained command digests.
    pub fn input_value(&self) -> serde_json::Value {
        serde_json::json!({
            "countryCode": self.country_code,
            "version": self.version,
            "rules": self.rules,
            "exportFormats": self.export_formats,
        })
    }
}

pub fn parse_create_country_pack(input: &serde_json::Value) -> Result<CreateCountryPackInput, BusinessError> {
    let object = input.as_object().ok_or_else(|| validation("Request body must be an object."))?;
    let country_raw = object
        .get("countryCode")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| validation("countryCode is required."))?;
    if country_raw.chars().count() != 2 {
        return Err(validation("countryCode must contain exactly 2 character(s)."));
    }
    let country_code = country_raw.to_uppercase();
    let version_raw = object
        .get("version")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| validation("version is required."))?;
    let version = version_raw.trim().to_owned();
    if version.chars().count() < 1 {
        return Err(validation("version must contain at least 1 character(s)."));
    }
    if version.chars().count() > 40 {
        return Err(validation("version must contain at most 40 character(s)."));
    }
    let rules = object
        .get("rules")
        .filter(|value| value.is_object())
        .cloned()
        .ok_or_else(|| validation("rules must be an object."))?;
    let mut export_formats = Vec::new();
    if let Some(raw) = object.get("exportFormats") {
        let items = raw
            .as_array()
            .ok_or_else(|| validation("exportFormats must be an array."))?;
        if items.len() > 20 {
            return Err(validation("exportFormats must contain at most 20 item(s)."));
        }
        for item in items {
            let text = item
                .as_str()
                .ok_or_else(|| validation("exportFormats items must be strings."))?;
            if text.chars().count() > 80 {
                return Err(validation("exportFormats items must contain at most 80 character(s)."));
            }
            export_formats.push(text.to_owned());
        }
    }
    Ok(CreateCountryPackInput {
        country_code,
        version,
        rules,
        export_formats,
    })
}

/// `countryPackTransitionSchema` (`domain/people-payroll.ts:76-80`):
/// expectedVersion int positive default 1, status enum, proof trimmed
/// 1..=2000. Unknown keys are stripped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitionCountryPackInput {
    pub expected_version: i64,
    pub status: String,
    pub proof: String,
}

impl TransitionCountryPackInput {
    pub fn input_value(&self) -> serde_json::Value {
        serde_json::json!({
            "expectedVersion": self.expected_version,
            "status": self.status,
            "proof": self.proof,
        })
    }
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
            if float.is_finite() && float.fract() == 0.0 && float >= i64::MIN as f64 && float <= i64::MAX as f64 {
                return Some(float as i64);
            }
            None
        }
        _ => None,
    }
}

pub fn parse_transition_country_pack(
    input: &serde_json::Value,
) -> Result<TransitionCountryPackInput, BusinessError> {
    let object = input.as_object().ok_or_else(|| validation("Request body must be an object."))?;
    let expected_version = match object.get("expectedVersion") {
        None => 1,
        Some(raw) => js_integer(raw)
            .filter(|value| *value > 0)
            .ok_or_else(|| validation("expectedVersion must be a positive integer."))?,
    };
    let status = object
        .get("status")
        .and_then(serde_json::Value::as_str)
        .filter(|value| matches!(*value, "validated" | "active" | "superseded"))
        .ok_or_else(|| validation("status must be one of validated, active, superseded."))?
        .to_owned();
    let proof_raw = object
        .get("proof")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| validation("proof is required."))?;
    let proof = proof_raw.trim().to_owned();
    if proof.chars().count() < 1 {
        return Err(validation("proof must contain at least 1 character(s)."));
    }
    if proof.chars().count() > 2000 {
        return Err(validation("proof must contain at most 2000 character(s)."));
    }
    Ok(TransitionCountryPackInput {
        expected_version,
        status,
        proof,
    })
}

/// Retained create result (`application/people-payroll.ts:930`), field
/// order pinned to the TS object literal.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CreateCountryPackResult {
    pub id: String,
    #[serde(rename = "countryCode")]
    pub country_code: String,
    pub version: String,
    pub status: String,
    #[serde(rename = "recordVersion")]
    pub record_version: i64,
    #[serde(rename = "adapterId")]
    pub adapter_id: Option<String>,
}

/// Retained transition result (`application/people-payroll.ts:954`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct TransitionCountryPackResult {
    pub id: String,
    pub status: String,
    #[serde(rename = "recordVersion")]
    pub record_version: i64,
}

/// `people_payroll_rd_payroll_country_pack` transition read row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackReadRow {
    pub status: String,
    pub country_code: String,
    pub version: String,
    pub rules_json: String,
    pub created_by: Option<String>,
    pub record_version: i64,
    pub source_digest: Option<String>,
    pub adapter_id: Option<String>,
}

/// Current command receipt row (`command_receipts` by command id).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReceiptRow {
    pub record_id: String,
    pub request_hash: String,
    pub result_json: Option<String>,
}

/// Retained progression (`application/people-payroll.ts:948`).
pub fn allowed_transition(from: &str, to: &str) -> bool {
    (from == "testing" && to == "validated")
        || (from == "validated" && to == "active")
        || (from == "active" && to == "superseded")
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecognizedPack {
    pub adapter_id: String,
    pub source_digest: String,
    pub effective_from: Option<String>,
    pub effective_to: Option<String>,
}

fn unsupported() -> BusinessError {
    conflict(
        "PAYROLL_ADAPTER_RULES_UNSUPPORTED",
        "Install the source-dated Thai rule revision supported by the calculation adapter before validating this pack.",
    )
}

/// `recognizedThaiPack` over the retained Rust Thai pack evidence
/// (`native_r3_payroll_deferred::recognized_thai_pack`, which owns the
/// canonical comparison and digest). Create maps the unsupported error
/// to `None`; transition propagates it via `recognized_pack_strict`.
pub fn recognized_pack(
    rules: &serde_json::Value,
    country_code: &str,
    version: &str,
) -> Result<Option<RecognizedPack>, BusinessError> {
    let digest = match crate::adapters::native_r3_payroll_deferred::recognized_thai_pack(
        rules,
        country_code,
        version,
    ) {
        Ok(digest) => digest,
        Err(error) if error.code == "PAYROLL_ADAPTER_RULES_UNSUPPORTED" => return Ok(None),
        Err(error) => return Err(error),
    };
    let pack: serde_json::Value =
        serde_json::from_str(crate::adapters::native_r3_payroll_deferred::THAI_PACK_JSON)
            .map_err(|_| unavailable())?;
    let text = |key: &str| {
        pack.get("rules")
            .and_then(|rules| rules.get(key))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    Ok(Some(RecognizedPack {
        adapter_id: crate::adapters::native_r3_payroll_deferred::THAI_ADAPTER_ID.to_owned(),
        source_digest: digest,
        effective_from: text("effectiveFrom"),
        effective_to: text("effectiveTo"),
    }))
}

pub fn recognized_pack_strict(
    rules: &serde_json::Value,
    country_code: &str,
    version: &str,
) -> Result<RecognizedPack, BusinessError> {
    recognized_pack(rules, country_code, version)?.ok_or_else(unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn company_identity_is_bounded() {
        assert!(valid_id("acme-co"));
        assert!(valid_id("comp_1.acme:worker"));
        assert!(!valid_id(""));
        assert!(!valid_id("a b"));
        assert!(!valid_id("x'; DROP TABLE hr_country_packs --"));
    }

    #[test]
    fn holding_slug_is_bounded() {
        assert!(valid_slug("acme"));
        assert!(valid_slug("north-star_1"));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug("a/b"));
    }

    fn create_body(value: serde_json::Value) -> Result<CreateCountryPackInput, BusinessError> {
        parse_create_country_pack(&value)
    }

    #[test]
    fn create_schema_mirrors_zod_transforms_and_defaults() {
        let parsed = create_body(serde_json::json!({
            "countryCode": "th",
            "version": "  v1 ",
            "rules": {"a": 1},
            "extra": true
        }))
        .unwrap();
        assert_eq!(parsed.country_code, "TH");
        assert_eq!(parsed.version, "v1");
        assert_eq!(parsed.export_formats, Vec::<String>::new());
        assert!(create_body(serde_json::json!({"countryCode":"THA","version":"1","rules":{}})).is_err());
        assert!(create_body(serde_json::json!({"countryCode":"TH","version":"  ","rules":{}})).is_err());
        assert!(create_body(serde_json::json!({"countryCode":"TH","version":"1","rules":[]})).is_err());
        let long_item = "x".repeat(81);
        assert!(create_body(serde_json::json!({"countryCode":"TH","version":"1","rules":{},"exportFormats":[long_item]})).is_err());
        let many: Vec<String> = (0..21).map(|i| i.to_string()).collect();
        assert!(create_body(serde_json::json!({"countryCode":"TH","version":"1","rules":{},"exportFormats":many})).is_err());
        let ok = create_body(serde_json::json!({"countryCode":"TH","version":"1","rules":{},"exportFormats":["csv"]})).unwrap();
        assert_eq!(ok.export_formats, vec!["csv".to_owned()]);
        let err = create_body(serde_json::json!({"countryCode":"THA","version":"1","rules":{}})).unwrap_err();
        assert_eq!(err.code, "VALIDATION_FAILED");
        assert_eq!(err.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn transition_schema_defaults_and_bounds() {
        let parsed = parse_transition_country_pack(&serde_json::json!({
            "status": "validated", "proof": "  evidence  "
        }))
        .unwrap();
        assert_eq!(parsed.expected_version, 1);
        assert_eq!(parsed.proof, "evidence");
        assert!(parse_transition_country_pack(&serde_json::json!({"expectedVersion":0,"status":"validated","proof":"p"})).is_err());
        assert!(parse_transition_country_pack(&serde_json::json!({"expectedVersion":1.5,"status":"validated","proof":"p"})).is_err());
        assert!(parse_transition_country_pack(&serde_json::json!({"expectedVersion":2.0,"status":"validated","proof":"p"})).is_ok());
        assert!(parse_transition_country_pack(&serde_json::json!({"status":"testing","proof":"p"})).is_err());
        assert!(parse_transition_country_pack(&serde_json::json!({"status":"active","proof":"  "})).is_err());
    }

    #[test]
    fn progression_is_testing_validated_active_superseded_only() {
        assert!(allowed_transition("testing", "validated"));
        assert!(allowed_transition("validated", "active"));
        assert!(allowed_transition("active", "superseded"));
        assert!(!allowed_transition("testing", "active"));
        assert!(!allowed_transition("validated", "superseded"));
        assert!(!allowed_transition("superseded", "active"));
        assert!(!allowed_transition("active", "validated"));
    }

    #[test]
    fn recognized_pack_matches_retained_thai_evidence() {
        let pack: serde_json::Value = serde_json::from_str(
            crate::adapters::native_r3_payroll_deferred::THAI_PACK_JSON,
        )
        .unwrap();
        let recognized = recognized_pack(&pack, "TH", "TH-2026-10-02-r1").unwrap().unwrap();
        assert_eq!(recognized.adapter_id, "thai-payroll-v1");
        assert_eq!(recognized.effective_from.as_deref(), Some("2026-01-01"));
        assert_eq!(recognized.effective_to.as_deref(), Some("2026-12-31"));
        assert_eq!(
            recognized.source_digest,
            crate::adapters::native_r3_payroll_deferred::recognized_thai_pack(
                &pack,
                "TH",
                "TH-2026-10-02-r1"
            )
            .unwrap()
        );
        assert!(recognized_pack(&pack, "SG", "TH-2026-10-02-r1").unwrap().is_none());
        let strict = recognized_pack_strict(&serde_json::json!({}), "TH", "TH-2026-10-02-r1").unwrap_err();
        assert_eq!(strict.code, "PAYROLL_ADAPTER_RULES_UNSUPPORTED");
        assert_eq!(strict.kind, FailureKind::Conflict);
    }

    #[test]
    fn command_key_and_actor_gates() {
        assert!(valid_command_key("cmd-0001"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("bad key!"));
        let actor = CountryPackActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            role: "payroll".into(),
            permissions: vec!["payroll.prepare".into()],
            branch_id: None,
            department_id: None,
        };
        assert!(require_permission(&actor, "payroll.prepare").is_ok());
        let denied = require_permission(&actor, "people.compensation.approve").unwrap_err();
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert!(actor.same_person(Some("user-1")));
        assert!(!actor.same_person(Some("user-2")));
        assert!(!actor.same_person(None));
    }

    #[test]
    fn write_results_keep_retained_field_order() {
        let created = serde_json::to_string(&CreateCountryPackResult {
            id: "pack-1".into(),
            country_code: "TH".into(),
            version: "v1".into(),
            status: "testing".into(),
            record_version: 1,
            adapter_id: None,
        })
        .unwrap();
        assert_eq!(
            created,
            r#"{"id":"pack-1","countryCode":"TH","version":"v1","status":"testing","recordVersion":1,"adapterId":null}"#
        );
        let transitioned = serde_json::to_string(&TransitionCountryPackResult {
            id: "pack-1".into(),
            status: "validated".into(),
            record_version: 2,
        })
        .unwrap();
        assert_eq!(transitioned, r#"{"id":"pack-1","status":"validated","recordVersion":2}"#);
    }
}
