//! Pure domain for the native anonymous Marketing public-form presentation.
//!
//! Mirrors the retired TypeScript pair (`application/public-form.ts`
//! `load`/`readiness` plus the Forms route normalization): an active,
//! consented form whose exact content revision and approved creative are
//! present, projected as `{ready,blockers,content,media}` with the route's
//! bounded nested shapes. No I/O lives here.
use crate::public_forms::adapters::native_public_form::domain::{
    valid_id, FormRow, MAX_NAME_LEN, MAX_SAFE_VERSION, MAX_TEXT_LEN,
};
use crate::public_forms::adapters::native_public_submission::domain::Refs;
use crate::lead_candidates::domain::lead_candidate::credential_url;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{json, Value};

pub const MAX_REF_ID_LEN: usize = 180;
pub const MAX_ALT_LEN: usize = 500;
pub const MAX_MEDIA_TYPE_LEN: usize = 200;
pub const MAX_PROVIDER_NAME_LEN: usize = 160;
pub const MAX_PROVIDER_CONFIG_LEN: usize = 65_536;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContentRow {
    pub id: String,
    pub version: i64,
    pub preview_json: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderRow {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub configuration_json: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaRow {
    pub id: String,
    pub alt_text: String,
    pub revision: i64,
    pub derivative_media_type: String,
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_PUBLIC_FORM_INVALID",
        "Use a bounded public form id.",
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
        "FORM_READ_CHANGED",
        "The approved form presentation changed. Reload the form.",
    )
}
pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_PUBLIC_FORM_UNAVAILABLE",
        "The native Marketing form service is unavailable.",
    )
}

fn scalar_len(value: &str) -> usize {
    value.chars().count()
}

fn valid_ref_id(value: &str) -> bool {
    !value.is_empty() && scalar_len(value) <= MAX_REF_ID_LEN && valid_id(value)
}

fn content_value(row: &ContentRow) -> Result<Value, BusinessError> {
    if !valid_ref_id(&row.id) || !(1..=MAX_SAFE_VERSION).contains(&row.version) {
        return Err(unavailable());
    }
    let preview: Value = serde_json::from_str(&row.preview_json).map_err(|_| unavailable())?;
    let clean = |key: &str| {
        preview
            .get(key)
            .filter(|v| v.is_string())
            .filter(|v| !v.as_str().is_some_and(credential_url))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let headline = clean("headline");
    let summary = clean("summary");
    Ok(json!({
        "id": row.id,
        "version": row.version,
        "headline": headline,
        "summary": summary,
    }))
}

fn media_value(row: &MediaRow) -> Result<Value, BusinessError> {
    if !valid_ref_id(&row.id) || !(1..=MAX_ALT_LEN).contains(&scalar_len(&row.alt_text)) {
        return Err(unavailable());
    }
    let mut object = serde_json::Map::new();
    object.insert("id".into(), json!(row.id));
    object.insert("altText".into(), json!(row.alt_text));
    if (1..=MAX_SAFE_VERSION).contains(&row.revision) {
        object.insert("revision".into(), json!(row.revision));
    }
    if !row.derivative_media_type.is_empty()
        && scalar_len(&row.derivative_media_type) <= MAX_MEDIA_TYPE_LEN
        && !row.derivative_media_type.chars().any(|c| c.is_control())
    {
        object.insert("mediaType".into(), json!(row.derivative_media_type));
    }
    Ok(Value::Object(object))
}

/// Build the exact presentation projection (`readiness` + route rules).
/// Every blocker keeps only its retired code, in content-then-media order.
pub fn presentation_value(
    refs: &Refs,
    content: Option<&ContentRow>,
    media: Option<&MediaRow>,
) -> Result<Value, BusinessError> {
    let mut blockers = Vec::new();
    if refs.content.is_some() && content.is_none() {
        blockers.push("reviewed_content_unavailable");
    }
    if refs.media.is_some() && media.is_none() {
        blockers.push("approved_creative_unavailable");
    }
    Ok(json!({
        "ready": blockers.is_empty(),
        "blockers": blockers,
        "content": match content {
            Some(row) => content_value(row)?,
            None => Value::Null,
        },
        "media": match media {
            Some(row) => media_value(row)?,
            None => Value::Null,
        },
    }))
}

fn provider_object(row: &ProviderRow) -> Result<Value, BusinessError> {
    if !valid_ref_id(&row.id)
        || !(2..=MAX_PROVIDER_NAME_LEN).contains(&scalar_len(&row.name))
        || !(1..=MAX_SAFE_VERSION).contains(&row.version)
        || !(1..=MAX_PROVIDER_CONFIG_LEN).contains(&scalar_len(&row.configuration_json))
    {
        return Err(unavailable());
    }
    let configuration: Value =
        serde_json::from_str(&row.configuration_json).map_err(|_| unavailable())?;
    if !configuration.is_object() {
        return Err(unavailable());
    }
    Ok(json!({
        "id": row.id,
        "name": row.name,
        "version": row.version,
    }))
}

pub fn provider_value(provider: Option<&ProviderRow>) -> Result<Value, BusinessError> {
    let blockers: Vec<&str> = if provider.is_none() {
        vec!["approved_provider_unavailable"]
    } else {
        Vec::new()
    };
    Ok(json!({
        "ready": blockers.is_empty(),
        "blockers": blockers,
        "provider": match provider {
            Some(row) => provider_object(row)?,
            None => Value::Null,
        },
    }))
}

/// Build the inner `data` object of the public GET response. The emitted
/// identity fields take the Forms route's own row gate (bounded id, name
/// parse as a non-array object; any malformed row fails closed as
/// unavailable, exactly as the route rejected it. The application layer
/// applies the stricter source-row gate (company/configuration) upstream.
pub fn form_value(form: &FormRow, presentation: Value) -> Result<Value, BusinessError> {
    if !valid_id(&form.id)
        || !(1..=MAX_NAME_LEN).contains(&scalar_len(&form.name))
        || !(0..=MAX_SAFE_VERSION).contains(&form.version)
        || !(1..=MAX_TEXT_LEN).contains(&scalar_len(&form.preview_json))
    {
        return Err(unavailable());
    }
    let preview: Value = serde_json::from_str(&form.preview_json).map_err(|_| unavailable())?;
    if !preview.is_object() {
        return Err(unavailable());
    }
    let mut preview_value = serde_json::Map::new();
    for key in ["headline", "summary"] {
        if let Some(item) = preview
            .get(key)
            .filter(|item| item.is_string())
            .filter(|item| !item.as_str().is_some_and(credential_url))
        {
            preview_value.insert(key.to_owned(), item.clone());
        }
    }
    Ok(json!({
        "id": form.id,
        "name": form.name,
        "version": form.version,
        "preview": preview_value,
        "presentation": presentation,
        "consentRequired": true,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs() -> Refs {
        Refs {
            consent_required: true,
            content: Some(("content-1".into(), 2)),
            media: Some("publication-1".into()),
        }
    }

    #[test]
    fn pins_ready_presentation_and_route_nested_shapes() {
        let content = ContentRow {
            id: "content-1".into(),
            version: 2,
            preview_json: "{\"headline\":\"Hi\",\"summary\":7}".into(),
        };
        let media = MediaRow {
            id: "publication-1".into(),
            alt_text: "Acme mark".into(),
            revision: 3,
            derivative_media_type: "image/webp".into(),
        };
        let value = presentation_value(&refs(), Some(&content), Some(&media)).unwrap();
        assert_eq!(value["ready"], true);
        assert_eq!(value["blockers"], json!([]));
        assert_eq!(value["content"]["headline"], "Hi");
        assert_eq!(value["content"]["summary"], Value::Null);
        assert_eq!(value["media"]["altText"], "Acme mark");
        assert_eq!(value["media"]["revision"], 3);
        assert_eq!(value["media"]["mediaType"], "image/webp");
    }

    #[test]
    fn blockers_keep_retired_codes_and_drop_unsafe_media_fields() {
        let media = MediaRow {
            id: "publication-1".into(),
            alt_text: "Mark".into(),
            revision: 0,
            derivative_media_type: "bad\u{0001}type".into(),
        };
        let value = presentation_value(&refs(), None, Some(&media)).unwrap();
        assert_eq!(value["ready"], false);
        assert_eq!(value["blockers"], json!(["reviewed_content_unavailable"]));
        assert_eq!(value["content"], Value::Null);
        assert!(value["media"].get("revision").is_none());
        assert!(value["media"].get("mediaType").is_none());
        let both = presentation_value(&refs(), None, None).unwrap();
        assert_eq!(
            both["blockers"],
            json!([
                "reviewed_content_unavailable",
                "approved_creative_unavailable"
            ])
        );
    }

    #[test]
    fn malformed_nested_rows_fail_closed() {
        let bad_content = ContentRow {
            id: "content-1".into(),
            version: 2,
            preview_json: "not-json".into(),
        };
        assert_eq!(
            presentation_value(&refs(), Some(&bad_content), None)
                .unwrap_err()
                .code,
            "MARKETING_PUBLIC_FORM_UNAVAILABLE"
        );
        let bad_media = MediaRow {
            id: "publication-1".into(),
            alt_text: String::new(),
            revision: 1,
            derivative_media_type: "image/webp".into(),
        };
        assert_eq!(
            presentation_value(&refs(), None, Some(&bad_media))
                .unwrap_err()
                .code,
            "MARKETING_PUBLIC_FORM_UNAVAILABLE"
        );
    }

    #[test]
    fn provider_readiness_requires_an_approved_exact_row() {
        let row = ProviderRow {
            id: "provider-1".into(),
            name: "Ad provider".into(),
            version: 2,
            configuration_json: "{\"channel\":\"search\"}".into(),
        };
        assert_eq!(
            provider_value(Some(&row)).unwrap(),
            json!({
                "ready": true,
                "blockers": [],
                "provider": {
                    "id": "provider-1",
                    "name": "Ad provider",
                    "version": 2,
                },
            })
        );
        assert_eq!(
            provider_value(None).unwrap(),
            json!({
                "ready": false,
                "blockers": ["approved_provider_unavailable"],
                "provider": Value::Null,
            })
        );
        for bad in [
            ProviderRow {
                name: "A".into(),
                ..row.clone()
            },
            ProviderRow {
                name: "N".repeat(MAX_PROVIDER_NAME_LEN + 1),
                ..row.clone()
            },
            ProviderRow {
                version: 0,
                ..row.clone()
            },
            ProviderRow {
                configuration_json: "[1]".into(),
                ..row.clone()
            },
            ProviderRow {
                configuration_json: "not-json".into(),
                ..row.clone()
            },
            ProviderRow {
                id: "bad id".into(),
                ..row.clone()
            },
        ] {
            assert_eq!(
                provider_value(Some(&bad)).unwrap_err().code,
                "MARKETING_PUBLIC_FORM_UNAVAILABLE"
            );
        }
        let max_name = ProviderRow {
            name: "😀".repeat(MAX_PROVIDER_NAME_LEN),
            ..row
        };
        assert_eq!(provider_value(Some(&max_name)).unwrap()["ready"], true);
    }

    #[test]
    fn provider_readiness_never_exposes_configuration_secrets() {
        let row = ProviderRow {
            id: "provider-1".into(),
            name: "Ad provider".into(),
            version: 2,
            configuration_json: "{\"channel\":\"search\",\"apiKey\":\"sk-secret-marker\",\"nested\":{\"password\":\"pw-secret-marker\",\"endpoint\":\"https://internal.example.invalid\"}}".into(),
        };
        let value = provider_value(Some(&row)).unwrap();
        assert_eq!(value["ready"], true);
        assert_eq!(value["blockers"], json!([]));
        assert_eq!(
            value["provider"],
            json!({"id": "provider-1", "name": "Ad provider", "version": 2})
        );
        let rendered = value.to_string();
        for secret in [
            "configuration",
            "apiKey",
            "sk-secret-marker",
            "password",
            "pw-secret-marker",
            "internal.example.invalid",
            "search",
        ] {
            assert!(!rendered.contains(secret), "readiness leaked {secret}");
        }
    }

    #[test]
    fn form_preview_never_exposes_preview_secrets() {
        let form = FormRow {
            id: "form-1".into(),
            company_id: "co-1".into(),
            name: "Contact".into(),
            version: 2,
            preview_json: "{\"headline\":\"Hi\",\"summary\":\"Hello\",\"apiKey\":\"[REDACTED]\",\"nested\":{\"password\":\"pw-secret-marker\",\"endpoint\":\"https://internal.example.invalid\"}}".into(),
            configuration_json: "{\"consentRequired\":true}".into(),
        };
        let value = form_value(&form, json!({"ready": true})).unwrap();
        assert_eq!(
            value["preview"],
            json!({"headline": "Hi", "summary": "Hello"})
        );
        let rendered = value.to_string();
        for secret in [
            "preview_json",
            "apiKey",
            "[REDACTED]",
            "password",
            "pw-secret-marker",
            "internal.example.invalid",
        ] {
            assert!(!rendered.contains(secret), "form preview leaked {secret}");
        }
    }

    #[test]
    fn content_preview_never_exposes_preview_secrets() {
        let content = ContentRow {
            id: "content-1".into(),
            version: 2,
            preview_json: "{\"headline\":\"Hi\",\"summary\":\"Hello\",\"apiKey\":\"[REDACTED]\",\"nested\":{\"password\":\"pw-secret-marker\",\"endpoint\":\"https://internal.example.invalid\"}}".into(),
        };
        let value = presentation_value(&refs(), Some(&content), None).unwrap();
        assert_eq!(
            value["content"],
            json!({"id": "content-1", "version": 2, "headline": "Hi", "summary": "Hello"})
        );
        let rendered = value.to_string();
        for secret in [
            "preview_json",
            "apiKey",
            "[REDACTED]",
            "password",
            "pw-secret-marker",
            "internal.example.invalid",
        ] {
            assert!(
                !rendered.contains(secret),
                "content preview leaked {secret}"
            );
        }
    }

    #[test]
    fn credential_urls_under_benign_preview_keys_are_not_disclosed() {
        let leaked = "https://user:pw-secret-marker@host.example/x";
        let form = FormRow {
            id: "form-1".into(),
            company_id: "co-1".into(),
            name: "Contact".into(),
            version: 2,
            preview_json: format!("{{\"headline\":\"{leaked}\",\"summary\":\"https://example.com/@user\"}}"),
            configuration_json: "{\"consentRequired\":true}".into(),
        };
        let value = form_value(&form, json!({"ready": true})).unwrap();
        assert_eq!(value["preview"], json!({"summary": "https://example.com/@user"}));
        assert!(!value.to_string().contains("pw-secret-marker"));
        let content = ContentRow {
            id: "content-1".into(),
            version: 2,
            preview_json: format!("{{\"headline\":\"see {leaked}\",\"summary\":\"Hello\"}}"),
        };
        let value = presentation_value(&refs(), Some(&content), None).unwrap();
        assert_eq!(value["content"]["headline"], Value::Null);
        assert_eq!(value["content"]["summary"], "Hello");
        assert!(!value.to_string().contains("pw-secret-marker"));
    }

    #[test]
    fn text_bounds_count_unicode_scalars() {
        let media = MediaRow {
            id: "publication-1".into(),
            alt_text: "😀".repeat(MAX_ALT_LEN),
            revision: 1,
            derivative_media_type: "image/webp".into(),
        };
        let value = presentation_value(&refs(), None, Some(&media)).unwrap();
        assert_eq!(value["media"]["altText"], "😀".repeat(MAX_ALT_LEN));
        let over = MediaRow {
            alt_text: "😀".repeat(MAX_ALT_LEN + 1),
            ..media
        };
        assert_eq!(
            presentation_value(&refs(), None, Some(&over))
                .unwrap_err()
                .code,
            "MARKETING_PUBLIC_FORM_UNAVAILABLE"
        );
    }
}
