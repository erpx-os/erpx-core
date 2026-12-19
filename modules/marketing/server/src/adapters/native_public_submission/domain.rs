//! Pure domain for the native anonymous Marketing public-form submission.
//!
//! Mirrors the retired TypeScript contract byte for byte: trimmed text bounds
//! from `domain/public-submission.ts`, the presentation-reference shape from
//! `domain/presentation.ts`, the exact error codes/statuses of the retained
//! application, and the SHA-256 request-hash preimage the receipt replay
//! compares against. No I/O lives here. The transport rejects control
//! characters (the TS native client already does); trimmed values are stored.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const BODY_LIMIT: usize = 32 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Body {
    pub contact_name: String,
    pub contact_detail: String,
    pub brief: String,
    pub consent_accepted: bool,
    pub source: String,
    pub campaign_id: Option<String>,
    pub form_version: Option<i64>,
}

/// Wire envelope of `POST .../marketing/public-forms/{formId}/submissions`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Wire {
    pub versioned: bool,
    pub body: Body,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Form {
    pub id: String,
    pub company_id: String,
    pub version: i64,
    pub status: String,
    pub configuration_json: String,
}

/// Exact presentation references parsed from `configuration_json`
/// (`contentAssetId`/`contentVersion` must pair; media requires content).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Refs {
    pub consent_required: bool,
    pub content: Option<(String, i64)>,
    pub media: Option<String>,
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_PUBLIC_SUBMISSION_INVALID",
        "Use one bounded public form submission.",
    )
}
pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_PUBLIC_SUBMISSION_UNAVAILABLE",
        "The native Marketing public submission service is unavailable.",
    )
}
pub fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "FORM_NOT_FOUND", "Form not found.")
}
pub fn not_ready() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "FORM_NOT_READY",
        "The approved form presentation is currently unavailable.",
    )
}
pub fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FORM_CHANGED",
        "The approved form changed. Reload before submitting.",
    )
}
pub fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This submission key belongs to a different form.",
    )
}
pub fn version_required() -> BusinessError {
    BusinessError::invalid(
        "FORM_VERSION_REQUIRED",
        "Reload the approved form before submitting your request.",
    )
}
/// HTTP layer maps this code to 429; `FailureKind` has no too-many variant.
pub fn rate_limited() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FORM_RATE_LIMIT",
        "Too many submissions. Try again later.",
    )
}
pub fn branch_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FORM_BRANCH_REQUIRED",
        "The form has no active receiving branch.",
    )
}
pub fn campaign_unknown() -> BusinessError {
    BusinessError::invalid("CAMPAIGN_UNKNOWN", "Campaign ID is unavailable.")
}
pub fn presentation_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_PRESENTATION_INVALID",
        "Review the saved form presentation.",
    )
}

fn text(value: &Value, min: usize, max: usize) -> Result<String, BusinessError> {
    let raw = value.as_str().ok_or_else(invalid)?;
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count < min || count > max || trimmed.chars().any(|c| c.is_control()) {
        return Err(invalid());
    }
    Ok(trimmed.to_owned())
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn wire_body(value: &Value) -> Result<Body, BusinessError> {
    let object = value.as_object().ok_or_else(invalid)?;
    for key in object.keys() {
        if key != "versioned"
            && !matches!(
                key.as_str(),
                "contactName"
                    | "contactDetail"
                    | "brief"
                    | "consentAccepted"
                    | "source"
                    | "campaignId"
                    | "formVersion"
            )
        {
            return Err(invalid());
        }
    }
    let get = |name: &str| object.get(name).ok_or_else(invalid);
    let consent = get("consentAccepted")?;
    if consent.as_bool() != Some(true) {
        return Err(invalid());
    }
    let campaign_id = match object.get("campaignId") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let s = v.as_str().ok_or_else(invalid)?;
            if s.is_empty() || s.chars().count() > 200 || s.chars().any(|c| c.is_control()) {
                return Err(invalid());
            }
            Some(s.to_owned())
        }
    };
    let form_version = match object.get("formVersion") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let n = v.as_i64().filter(|n| *n >= 1).ok_or_else(invalid)?;
            if v.as_u64().is_none() && n < 0 {
                return Err(invalid());
            }
            Some(n)
        }
    };
    Ok(Body {
        contact_name: text(get("contactName")?, 2, 160)?,
        contact_detail: text(get("contactDetail")?, 3, 2000)?,
        brief: text(get("brief")?, 3, 3000)?,
        consent_accepted: true,
        source: text(get("source")?, 2, 120)?,
        campaign_id,
        form_version,
    })
}

/// Parse the exact transport envelope. Unknown members fail closed (the TS
/// client sends only `versioned` plus the submission fields).
pub fn parse_wire(value: &Value) -> Result<Wire, BusinessError> {
    let object = value.as_object().ok_or_else(invalid)?;
    for key in object.keys() {
        if key != "versioned"
            && !matches!(
                key.as_str(),
                "contactName"
                    | "contactDetail"
                    | "brief"
                    | "consentAccepted"
                    | "source"
                    | "campaignId"
                    | "formVersion"
            )
        {
            return Err(invalid());
        }
    }
    let versioned = object
        .get("versioned")
        .and_then(Value::as_bool)
        .ok_or_else(invalid)?;
    Ok(Wire {
        versioned,
        body: wire_body(value)?,
    })
}

/// Parse presentation references from a saved `configuration_json` text.
/// A malformed configuration is a presentation error, never a guess.
pub fn refs(configuration_json: &str) -> Result<Refs, BusinessError> {
    let value: Value =
        serde_json::from_str(configuration_json).map_err(|_| presentation_invalid())?;
    refs_value(&value)
}

pub fn refs_value(value: &Value) -> Result<Refs, BusinessError> {
    let object = value.as_object().ok_or_else(presentation_invalid)?;
    let consent_required = object
        .get("consentRequired")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let content_id = match object.get("contentAssetId") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let s = v
                .as_str()
                .filter(|s| !s.is_empty() && s.chars().count() <= 180)
                .ok_or_else(presentation_invalid)?;
            Some(s.to_owned())
        }
    };
    let content_version = match object.get("contentVersion") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_i64()
                .filter(|n| *n >= 1)
                .ok_or_else(presentation_invalid)?,
        ),
    };
    if content_id.is_some() != content_version.is_some() {
        return Err(presentation_invalid());
    }
    let media = match object.get("mediaPublicationId") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let s = v
                .as_str()
                .filter(|s| !s.is_empty() && s.chars().count() <= 180)
                .ok_or_else(presentation_invalid)?;
            Some(s.to_owned())
        }
    };
    if media.is_some() && content_id.is_none() {
        return Err(presentation_invalid());
    }
    Ok(Refs {
        consent_required,
        content: content_id.map(|id| (id, content_version.unwrap_or_default())),
        media,
    })
}

pub fn attribution(body: &Body, form: &Form) -> String {
    serde_json::json!({
        "campaignId": body.campaign_id.clone().unwrap_or_default(),
        "source": body.source,
        "capture": "public_form",
        "formId": form.id,
        "formVersion": form.version,
    })
    .to_string()
}

/// `Explicit form consent at <ISO-8601 UTC>` from epoch milliseconds
/// (civil-from-days; no clock crate in this owner).
pub fn consent_evidence(now_ms: i64) -> String {
    let secs = now_ms.div_euclid(1000);
    let millis = now_ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let day_secs = secs.rem_euclid(86_400);
    let (hour, minute, second) = (day_secs / 3600, (day_secs % 3600) / 60, day_secs % 60);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!(
        "Explicit form consent at {:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year, month, day, hour, minute, second, millis
    )
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// SHA-256 preimage identical to the retired TS writer:
/// `JSON.stringify({formId, formVersion, body})` with zod field order
/// (contactName, contactDetail, brief, consentAccepted, source,
/// campaignId?, formVersion?). Assembled manually so key order never
/// depends on the serde_json map feature.
pub fn hash_preimage(form: &Form, body: &Body) -> String {
    let mut out = format!(
        "{{\"formId\":{},\"formVersion\":{},\"body\":{{\"contactName\":{},\"contactDetail\":{},\"brief\":{},\"consentAccepted\":true,\"source\":{}",
        quoted(&form.id),
        form.version,
        quoted(&body.contact_name),
        quoted(&body.contact_detail),
        quoted(&body.brief),
        quoted(&body.source),
    );
    if let Some(campaign) = &body.campaign_id {
        out += &format!(",\"campaignId\":{}", quoted(campaign));
    }
    if let Some(version) = body.form_version {
        out += &format!(",\"formVersion\":{}", version);
    }
    out += "}}";
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body() -> Body {
        Body {
            contact_name: "Test guest".into(),
            contact_detail: "guest@example.invalid".into(),
            brief: "Room inquiry".into(),
            consent_accepted: true,
            source: "hotel site".into(),
            campaign_id: Some("campaign-1".into()),
            form_version: Some(2),
        }
    }

    fn form() -> Form {
        Form {
            id: "form-1".into(),
            company_id: "co-1".into(),
            version: 2,
            status: "active".into(),
            configuration_json: "{\"consentRequired\":true}".into(),
        }
    }

    #[test]
    fn hash_preimage_matches_retired_ts_shape() {
        assert_eq!(
            hash_preimage(&form(), &body()),
            "{\"formId\":\"form-1\",\"formVersion\":2,\"body\":{\"contactName\":\"Test guest\",\"contactDetail\":\"guest@example.invalid\",\"brief\":\"Room inquiry\",\"consentAccepted\":true,\"source\":\"hotel site\",\"campaignId\":\"campaign-1\",\"formVersion\":2}}"
        );
        let mut bare = body();
        bare.campaign_id = None;
        bare.form_version = None;
        assert!(hash_preimage(&form(), &bare).ends_with("\"source\":\"hotel site\"}}"));
    }

    #[test]
    fn consent_evidence_is_iso_utc() {
        assert_eq!(
            consent_evidence(0),
            "Explicit form consent at 1970-01-01T00:00:00.000Z"
        );
        assert_eq!(
            consent_evidence(1_700_000_000_123),
            "Explicit form consent at 2023-11-14T22:13:20.123Z"
        );
    }

    #[test]
    fn wire_parse_trims_and_bounds() {
        let wire = parse_wire(&json!({
            "versioned": true, "contactName": "  Test guest ", "contactDetail": "guest@example.invalid",
            "brief": "Room inquiry", "consentAccepted": true, "source": "hotel site", "formVersion": 2
        }))
        .unwrap();
        assert!(wire.versioned);
        assert_eq!(wire.body.contact_name, "Test guest");
        assert_eq!(wire.body.form_version, Some(2));
        for bad in [
            json!({"versioned":true,"contactName":"x","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site"}),
            json!({"versioned":true,"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":false,"source":"hotel site"}),
            json!({"versioned":true,"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","extra":1}),
            json!({"versioned":true,"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","formVersion":0}),
            json!({"versioned":true,"contactName":"Test\tguest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site"}),
        ] {
            assert_eq!(
                parse_wire(&bad).unwrap_err().code,
                "MARKETING_PUBLIC_SUBMISSION_INVALID"
            );
        }
    }

    #[test]
    fn refs_pairing_rules() {
        let ok = refs("{\"consentRequired\":true,\"contentAssetId\":\"c1\",\"contentVersion\":3,\"mediaPublicationId\":\"m1\"}").unwrap();
        assert!(ok.consent_required);
        assert_eq!(ok.content, Some(("c1".into(), 3)));
        assert_eq!(
            refs("{\"contentAssetId\":\"c1\"}").unwrap_err().code,
            "MARKETING_PRESENTATION_INVALID"
        );
        assert_eq!(
            refs("{\"mediaPublicationId\":\"m1\"}").unwrap_err().code,
            "MARKETING_PRESENTATION_INVALID"
        );
        assert_eq!(
            refs("not-json").unwrap_err().code,
            "MARKETING_PRESENTATION_INVALID"
        );
        assert!(
            !refs("{\"consentRequired\":false}")
                .unwrap()
                .consent_required
        );
    }

    #[test]
    fn text_bounds_count_unicode_scalars() {
        let wire = parse_wire(&json!({
            "versioned": true,
            "contactName": "ก".repeat(160),
            "contactDetail": "😀😀😀",
            "brief": "ééé",
            "consentAccepted": true,
            "source": "hotel site"
        }))
        .unwrap();
        assert_eq!(wire.body.contact_name.chars().count(), 160);
        assert_eq!(wire.body.contact_detail, "😀😀😀");
        for bad_name in ["ก".repeat(161), "😀".repeat(161)] {
            assert_eq!(
                parse_wire(&json!({
                    "versioned": true,
                    "contactName": bad_name,
                    "contactDetail": "guest@example.invalid",
                    "brief": "Room inquiry",
                    "consentAccepted": true,
                    "source": "hotel site"
                }))
                .unwrap_err()
                .code,
                "MARKETING_PUBLIC_SUBMISSION_INVALID"
            );
        }
        assert_eq!(
            parse_wire(&json!({
                "versioned": true,
                "contactName": "Test guest",
                "contactDetail": "éé",
                "brief": "Room inquiry",
                "consentAccepted": true,
                "source": "hotel site"
            }))
            .unwrap_err()
            .code,
            "MARKETING_PUBLIC_SUBMISSION_INVALID"
        );
    }
}
