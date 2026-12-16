//! Pure types and validation for the bounded native media-publication slice.
//!
//! The wire names mirror the retired TypeScript Zod schema and the raw row
//! names of `attachment_publications`. Publication rows are deliberately
//! snake_case: the Next route returned `SELECT *` rows unchanged, so the
//! native payload must match those bytes rather than remap them at the edge.

use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Target types whose attachment policy registers `publication: true`. This is
/// the same closed set as `attachmentPolicyRegistry` in the Files owner.
pub const PUBLISHABLE_TARGETS: [&str; 9] = [
    "holding_brand",
    "branch_brand",
    "company_storefront_brand",
    "product",
    "marketing_campaign",
    "marketing_asset",
    "ecommerce_listing",
    "pms_property",
    "pms_room_type",
];

/// Purposes that may back a public media publication.
pub const PUBLISHABLE_PURPOSES: [&str; 7] = [
    "primary",
    "inverse",
    "logo",
    "product_image",
    "creative",
    "listing_media",
    "booking_media",
];

pub fn is_publishable_target(value: &str) -> bool {
    PUBLISHABLE_TARGETS.contains(&value)
}

pub fn is_publishable_purpose(value: &str) -> bool {
    PUBLISHABLE_PURPOSES.contains(&value)
}

/// Exact `(target_type, purpose_key, component_kind)` registry triples whose
/// policy registers `publication: true`. The TS create flow resolves the
/// policy by this triple, so cross-pair set membership alone is not enough.
pub const PUBLISHABLE_SOURCES: [(&str, &str, &str); 11] = [
    ("holding_brand", "primary", "publication"),
    ("holding_brand", "inverse", "publication"),
    ("branch_brand", "primary", "publication"),
    ("branch_brand", "inverse", "publication"),
    ("company_storefront_brand", "logo", "publication"),
    ("product", "product_image", "record"),
    ("marketing_campaign", "creative", "record"),
    ("marketing_asset", "creative", "record"),
    ("ecommerce_listing", "listing_media", "record"),
    ("pms_property", "booking_media", "record"),
    ("pms_room_type", "booking_media", "record"),
];

/// Registered triples of publishable targets whose policy does not publish.
/// The TS flow answers `PUBLICATION_NOT_ALLOWED` for these while an
/// unregistered triple answers `ATTACHMENT_POLICY_UNKNOWN`.
pub const KNOWN_NONPUBLISHABLE_SOURCES: [(&str, &str, &str); 8] = [
    ("pms_property", "ota_reconciliation", "action"),
    ("product", "specification", "record"),
    ("marketing_campaign", "source", "record"),
    ("marketing_campaign", "consent", "record"),
    ("ecommerce_listing", "channel_document", "record"),
    ("ecommerce_listing", "compliance_document", "record"),
    ("marketing_asset", "source", "record"),
    ("marketing_asset", "consent", "record"),
];

pub fn is_publishable_source(target_type: &str, purpose_key: &str, component_kind: &str) -> bool {
    PUBLISHABLE_SOURCES.contains(&(target_type, purpose_key, component_kind))
}

pub fn is_known_nonpublishable_source(
    target_type: &str,
    purpose_key: &str,
    component_kind: &str,
) -> bool {
    KNOWN_NONPUBLISHABLE_SOURCES.contains(&(target_type, purpose_key, component_kind))
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// JS string length (UTF-16 code units), matching Zod `.max()` and the TS
/// service `.length` checks; astral characters count twice.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn text<'a>(
    object: &'a serde_json::Map<String, Value>,
    key: &str,
    max: usize,
) -> Result<&'a str, BusinessError> {
    let value = object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("Invalid publication."))?;
    if value.is_empty() || js_len(value) > max {
        return Err(invalid("Invalid publication."));
    }
    Ok(value)
}

/// Bounded create input, parsed exactly like the retired Zod schema:
/// `{sourceLinkId,targetType,targetId,altText,ordinal?}`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CreatePublicationInput {
    pub source_link_id: String,
    pub target_type: String,
    pub target_id: String,
    pub alt_text: String,
    pub ordinal: i64,
}

impl CreatePublicationInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw
            .as_object()
            .ok_or_else(|| invalid("Invalid publication."))?;
        let source_link_id = text(object, "sourceLinkId", 180)?.to_owned();
        let target_type = text(object, "targetType", 80)?.to_owned();
        let target_id = text(object, "targetId", 180)?.to_owned();
        let alt_raw = object
            .get("altText")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("Invalid publication."))?;
        let alt_text = alt_raw.trim().to_owned();
        if alt_text.is_empty() {
            return Err(invalid("Provide concise alt text."));
        }
        if js_len(&alt_text) > 500 {
            return Err(invalid("Invalid publication."));
        }
        // Zod `z.number().int()` accepts integral JSON numbers spelled
        // `1.0`/`1e2`; serde_json stores those as f64, so accept an
        // integral float within range alongside plain integers.
        let ordinal = match object.get("ordinal") {
            None => 0,
            Some(Value::Number(number)) => {
                let integral = number.as_i64().or_else(|| {
                    number
                        .as_f64()
                        .filter(|value| value.fract() == 0.0 && (0.0..=10_000.0).contains(value))
                        .map(|value| value as i64)
                });
                integral
                    .filter(|value| (0..=10_000).contains(value))
                    .ok_or_else(|| invalid("Provide a valid display order."))?
            }
            Some(_) => return Err(invalid("Provide a valid display order.")),
        };
        Ok(Self {
            source_link_id,
            target_type,
            target_id,
            alt_text,
            ordinal,
        })
    }
}

/// One row of the `attachment_publications` projection. Field names are the
/// exact SQL column names; the retired TS list/create paths returned the same
/// rows without presentation remapping.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PublicationRow {
    pub id: String,
    /// Only the create path (`SELECT *`) returns this column; the list SELECT
    /// omits it, so it stays absent from that payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub company_id: Option<String>,
    pub source_link_id: String,
    pub target_type: String,
    pub target_id: String,
    /// Only the create path (`SELECT *`) returns this column; the list SELECT
    /// omits it, so the empty list projection stays absent from that payload.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub derivative_object_key: String,
    pub derivative_media_type: String,
    pub derivative_checksum_sha256: String,
    pub derivative_bytes: i64,
    pub alt_text: String,
    pub ordinal: i64,
    pub revision: i64,
    pub state: String,
    pub created_by: String,
    pub created_at: i64,
    pub approved_by: Option<String>,
    pub approved_at: Option<i64>,
    pub revoked_by: Option<String>,
    pub revoked_at: Option<i64>,
    pub revocation_reason: Option<String>,
}

/// Complete native read payload; serializes to
/// `{targetType,targetId,orderVersion,items}`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicationList {
    pub target_type: String,
    pub target_id: String,
    pub order_version: i64,
    pub items: Vec<PublicationRow>,
}

/// Stable publication identity: the same prefix, hash and truncation as the
/// retired `stableId("media-publication", actor, idempotencyKey)` helper.
pub fn stable_id(company: &str, user: &str, key: &str) -> String {
    let mut input = String::with_capacity(company.len() + user.len() + key.len() + 2);
    input.push_str(company);
    input.push('\0');
    input.push_str(user);
    input.push('\0');
    input.push_str(key);
    let digest = hex::encode(Sha256::digest(input.as_bytes()));
    format!("media-publication-{}", &digest[..32])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_accepts_defaults_and_trims_alt_text() {
        let raw = serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "acme",
            "altText": "  Acme mark  ",
        });
        let parsed = CreatePublicationInput::parse(&raw).expect("valid input");
        assert_eq!(parsed.source_link_id, "link-1");
        assert_eq!(parsed.alt_text, "Acme mark");
        assert_eq!(parsed.ordinal, 0);
    }

    #[test]
    fn parse_rejects_out_of_bounds_fields() {
        let base = serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "acme",
            "altText": "Acme mark",
        });
        for value in [
            serde_json::json!({"ordinal": -1}),
            serde_json::json!({"ordinal": 10_001}),
            serde_json::json!({"ordinal": "1"}),
            serde_json::json!({"altText": "   "}),
        ] {
            let mut raw = base.clone();
            let object = raw.as_object_mut().expect("object");
            for (key, item) in value.as_object().expect("object") {
                object.insert(key.clone(), item.clone());
            }
            assert_eq!(
                CreatePublicationInput::parse(&raw).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        }
    }

    #[test]
    fn parse_rejects_null_ordinal_like_zod() {
        let raw = serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "acme",
            "altText": "Acme mark",
            "ordinal": null,
        });
        let error = CreatePublicationInput::parse(&raw).unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert_eq!(error.message, "Provide a valid display order.");
    }

    #[test]
    fn parse_accepts_integral_float_ordinal_like_zod() {
        for (raw_ordinal, expected) in
            [(serde_json::json!(1.0), 1), (serde_json::json!(100.0), 100)]
        {
            let raw = serde_json::json!({
                "sourceLinkId": "link-1",
                "targetType": "holding_brand",
                "targetId": "acme",
                "altText": "Acme mark",
                "ordinal": raw_ordinal,
            });
            let parsed = CreatePublicationInput::parse(&raw).expect("integral float ordinal");
            assert_eq!(parsed.ordinal, expected);
        }
        let fractional = serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "acme",
            "altText": "Acme mark",
            "ordinal": 1.5,
        });
        assert_eq!(
            CreatePublicationInput::parse(&fractional).unwrap_err().code,
            "VALIDATION_FAILED"
        );
    }

    #[test]
    fn parse_counts_js_utf16_length_for_alt_text() {
        // 251 astral characters are 251 Rust chars but 502 JS UTF-16 units,
        // over the Zod/TS 500 limit.
        let alt = "\u{1f600}".repeat(251);
        let raw = serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "acme",
            "altText": alt,
        });
        assert_eq!(
            CreatePublicationInput::parse(&raw).unwrap_err().code,
            "VALIDATION_FAILED"
        );
    }

    #[test]
    fn parse_trims_alt_text_before_length_check() {
        let padded = format!("  {}  ", "a".repeat(500));
        let raw = serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "acme",
            "altText": padded,
        });
        let parsed = CreatePublicationInput::parse(&raw).expect("trimmed alt fits");
        assert_eq!(parsed.alt_text.len(), 500);
    }

    #[test]
    fn publishable_sources_are_exact_triples() {
        assert!(is_publishable_source(
            "holding_brand",
            "primary",
            "publication"
        ));
        assert!(is_publishable_source("product", "product_image", "record"));
        assert!(!is_publishable_source(
            "holding_brand",
            "product_image",
            "publication"
        ));
        assert!(!is_publishable_source("holding_brand", "primary", "record"));
        assert!(is_known_nonpublishable_source(
            "product",
            "specification",
            "record"
        ));
        assert!(!is_known_nonpublishable_source(
            "holding_brand",
            "primary",
            "publication"
        ));
    }

    #[test]
    fn list_projection_omits_company_and_derivative_key() {
        let mut row = PublicationRow {
            id: "pub-1".into(),
            company_id: None,
            source_link_id: "link-1".into(),
            target_type: "holding_brand".into(),
            target_id: "acme".into(),
            derivative_object_key: String::new(),
            derivative_media_type: "image/webp".into(),
            derivative_checksum_sha256: "abc123".into(),
            derivative_bytes: 8,
            alt_text: "Acme mark".into(),
            ordinal: 0,
            revision: 1,
            state: "approved".into(),
            created_by: "user-1".into(),
            created_at: 1_760_000_000_000,
            approved_by: None,
            approved_at: None,
            revoked_by: None,
            revoked_at: None,
            revocation_reason: None,
        };
        let list = PublicationList {
            target_type: "holding_brand".into(),
            target_id: "acme".into(),
            order_version: 1,
            items: vec![row.clone()],
        };
        let text = serde_json::to_string(&list).expect("serializes");
        assert!(!text.contains("company_id"), "{text}");
        assert!(!text.contains("derivative_object_key"), "{text}");
        row.company_id = Some("company-1".into());
        row.derivative_object_key = "holding-1/published/pub-1/r1".into();
        let text = serde_json::to_string(&row).expect("serializes");
        assert!(text.contains("\"company_id\":\"company-1\""), "{text}");
        assert!(
            text.contains("\"derivative_object_key\":\"holding-1/published/pub-1/r1\""),
            "{text}"
        );
    }

    #[test]
    fn publishable_sets_are_closed() {
        assert!(is_publishable_target("holding_brand"));
        assert!(is_publishable_target("pms_room_type"));
        assert!(!is_publishable_target("leave_request"));
        assert!(is_publishable_purpose("product_image"));
        assert!(!is_publishable_purpose("medical_certificate"));
    }

    #[test]
    fn stable_id_is_deterministic_and_key_scoped() {
        let a = stable_id("company-1", "user-1", "key-00000001");
        let b = stable_id("company-1", "user-1", "key-00000001");
        let c = stable_id("company-1", "user-1", "key-00000002");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with("media-publication-"));
        assert_eq!(a.len(), "media-publication-".len() + 32);
    }
}
