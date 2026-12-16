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

/// D5a write inputs, mirroring `countryPackSchema` /
/// `countryPackTransitionSchema` (domain/people-payroll.ts:70-80).
/// Unknown JSON keys are stripped (zod default), never rejected.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CreateCountryPackInput {
    pub country_code: String,
    pub version: String,
    pub rules: serde_json::Value,
    pub export_formats: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct TransitionCountryPackInput {
    pub expected_version: i64,
    pub status: String,
    pub proof: String,
}

/// Create result field order mirrors the TS literal (app :930).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CreatedCountryPack {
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

/// Transition result mirrors app :954.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct TransitionedCountryPack {
    pub id: String,
    pub status: String,
    #[serde(rename = "recordVersion")]
    pub record_version: i64,
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn parse_create_input(body: &serde_json::Value) -> Result<CreateCountryPackInput, BusinessError> {
    let object = body.as_object().ok_or_else(|| validation("Country pack input must be an object."))?;
    let raw_country = object.get("countryCode").and_then(serde_json::Value::as_str)
        .ok_or_else(|| validation("countryCode must be a 2 character code."))?;
    if raw_country.chars().count() != 2 {
        return Err(validation("countryCode must be a 2 character code."));
    }
    let version = object.get("version").and_then(serde_json::Value::as_str).unwrap_or("").trim();
    if version.is_empty() || version.chars().count() > 40 {
        return Err(validation("version must be 1 to 40 characters."));
    }
    let rules = object.get("rules").cloned().unwrap_or(serde_json::Value::Null);
    if !rules.is_object() {
        return Err(validation("rules must be an object."));
    }
    let mut export_formats = Vec::new();
    if let Some(raw) = object.get("exportFormats") {
        let list = raw.as_array().ok_or_else(|| validation("exportFormats must be an array."))?;
        if list.len() > 20 {
            return Err(validation("exportFormats must have at most 20 entries."));
        }
        for entry in list {
            let entry = entry.as_str().ok_or_else(|| validation("exportFormats entries must be strings."))?;
            if entry.chars().count() > 80 {
                return Err(validation("exportFormats entries must be at most 80 characters."));
            }
            export_formats.push(entry.to_owned());
        }
    }
    Ok(CreateCountryPackInput {
        country_code: raw_country.to_uppercase(),
        version: version.to_owned(),
        rules,
        export_formats,
    })
}

pub fn parse_transition_input(body: &serde_json::Value) -> Result<TransitionCountryPackInput, BusinessError> {
    let object = body.as_object().ok_or_else(|| validation("Country pack transition input must be an object."))?;
    let expected_version = match object.get("expectedVersion") {
        None | Some(serde_json::Value::Null) => 1,
        Some(value) => value.as_i64().filter(|v| *v > 0)
            .ok_or_else(|| validation("expectedVersion must be a positive integer."))?,
    };
    let status = object.get("status").and_then(serde_json::Value::as_str).unwrap_or("");
    if !matches!(status, "validated" | "active" | "superseded") {
        return Err(validation("status must be validated, active or superseded."));
    }
    let proof = object.get("proof").and_then(serde_json::Value::as_str).unwrap_or("").trim();
    if proof.is_empty() || proof.chars().count() > 2000 {
        return Err(validation("proof must be 1 to 2000 characters."));
    }
    Ok(TransitionCountryPackInput { expected_version, status: status.to_owned(), proof: proof.to_owned() })
}

pub fn pack_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "COUNTRY_PACK_NOT_FOUND", "Country pack not found.")
}

pub fn pack_changed() -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "COUNTRY_PACK_CHANGED", "The rule pack changed. Reload before deciding.")
}

pub fn self_review_forbidden() -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "SELF_REVIEW_FORBIDDEN", "A different person must review the statutory rule pack.")
}

pub fn invalid_transition() -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "INVALID_COUNTRY_PACK_TRANSITION", "Country pack status must progress testing → validated → active.")
}

pub fn evidence_missing() -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "PAYROLL_RULE_EVIDENCE_MISSING", "Create a new rule revision with its retained source digest.")
}

pub fn adapter_unsupported() -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "PAYROLL_ADAPTER_RULES_UNSUPPORTED", "Install the source-dated Thai rule revision supported by the calculation adapter before validating this pack.")
}

pub fn write_unavailable() -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "PEOPLE_PAYROLL_COUNTRY_PACKS_WRITE_UNAVAILABLE", "The native People Payroll country-pack write service is unavailable.")
}

/// The one adapter-recognized pack (ui thai-payroll-pack.ts).
pub const THAI_ADAPTER_ID: &str = "thai-payroll-v1";
pub const THAI_PACK_VERSION: &str = "TH-2026-10-02-r1";
/// sha256 of the JS-canonical expected pack (in-lane computed, §12).
pub const THAI_SOURCE_DIGEST: &str =
    "7e7b2aa4b4092e998d5072ec6b5cd596abb10b32f5850b1d12831c5440d36ecb";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecognizedThaiPack {
    pub adapter_id: &'static str,
    pub source_digest: &'static str,
    pub effective_from: &'static str,
    pub effective_to: &'static str,
}

/// Recursive key-sort canonical form (domain/payroll-statutory.ts:18-22).
/// Equality against the expected pack is ordering-independent (any
/// deterministic total order); the digest above is the JS-canonical
/// hash and is pinned by test against this function's output.
pub fn canonical_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => {
            let mut entries: Vec<(&String, &serde_json::Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let inner: Vec<String> = entries.iter()
                .map(|(k, v)| format!("{}:{}", serde_json::to_string(k).unwrap_or_default(), canonical_json(v)))
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        serde_json::Value::Array(list) => {
            let inner: Vec<String> = list.iter().map(canonical_json).collect();
            format!("[{}]", inner.join(","))
        }
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".to_owned()),
    }
}

pub fn expected_thai_pack() -> serde_json::Value {
    serde_json::json!({
        "adapter": THAI_ADAPTER_ID,
        "calculationScope": "monthly-section40(1)-section33",
        "certified": false,
        "rules": {
            "countryCode": "TH", "currency": "THB", "version": THAI_PACK_VERSION,
            "effectiveFrom": "2026-01-01", "effectiveTo": "2026-12-31",
            "standardExpenseRateBps": 5000, "standardExpenseCapMinor": 10000000,
            "taxBands": [
                {"upToMinor": 15000000, "rateBps": 0},
                {"upToMinor": 30000000, "rateBps": 500},
                {"upToMinor": 50000000, "rateBps": 1000},
                {"upToMinor": 75000000, "rateBps": 1500},
                {"upToMinor": 100000000, "rateBps": 2000},
                {"upToMinor": 200000000, "rateBps": 2500},
                {"upToMinor": 500000000, "rateBps": 3000},
                {"upToMinor": null, "rateBps": 3500},
            ],
            "socialSecurity": {"employeeRateBps": 500, "employerRateBps": 500,
                "minimumWageBaseMinor": 165000, "maximumWageBaseMinor": 1750000,
                "roundingUnitMinor": 100},
        },
        "sources": [
            {"kind": "withholding_method", "url": "https://www.rd.go.th/3558.html", "sha256": "541cd5d79114c346ddfd5ffebd8baf3d1745e7da061e366de30297177948bb8a"},
            {"kind": "employment_expense", "url": "https://www.rd.go.th/5937.html", "sha256": "7c4b70b52f97b39e371284cdfdcab9f75b56a44b27cadd549bdf9934221e882a"},
            {"kind": "tax_bands", "url": "https://www.rd.go.th/5938.html", "sha256": "5ec38d0dbbb7ee5d226ad1a7422aa14ff603dcf29dfc566e47e48bd04bc0a3b4"},
            {"kind": "sso_wage_base", "url": "https://ratchakitcha.soc.go.th/documents/98728.pdf", "sha256": "529c7de6cbf8697e4777e1489639b60833131abece6f9bb7e7778c6ad3f6b07b"},
        ],
    })
}

/// Mirror of application/payroll-statutory.ts:71-75. Non-TH country or
/// non-2026 version is unsupported, exactly as TS (create catches it,
/// transition propagates it).
pub fn recognized_thai_pack(
    rules: &serde_json::Value,
    country_code: &str,
    version: &str,
) -> Result<RecognizedThaiPack, BusinessError> {
    if country_code != "TH" || version != THAI_PACK_VERSION
        || canonical_json(rules) != canonical_json(&expected_thai_pack())
    {
        return Err(adapter_unsupported());
    }
    Ok(RecognizedThaiPack {
        adapter_id: THAI_ADAPTER_ID,
        source_digest: THAI_SOURCE_DIGEST,
        effective_from: "2026-01-01",
        effective_to: "2026-12-31",
    })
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
}
