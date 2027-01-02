//! Pure domain for the native public Marketing form source read.
//!
//! The axum owner owns the SQL, the projection and the response shape. This
//! module contains no I/O: it validates the bounded form id, pins the exact
//! retired `PublicMarketingForm` field set and fails closed on a malformed row.
//! TypeScript is a transport only; no SQL or business rule remains there for
//! this operation.

use crate::public_forms::adapters::native_public_submission::domain::refs_value;
use crate::lead_candidates::domain::lead_candidate::{canonical_preview, credential_url};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

pub const MAX_ID_LEN: usize = 200;

pub const MAX_NAME_LEN: usize = 512;
pub const MAX_TEXT_LEN: usize = 1_048_576;

/// Largest version the TypeScript consumer accepts (`Number.isSafeInteger`):
/// a larger i64 would lose precision through the JSON number transport.
pub const MAX_SAFE_VERSION: i64 = 9_007_199_254_740_991;

/// Exact field set returned by the retired `active-form-public` source read.
pub const SOURCE_KEYS: [&str; 6] = [
    "id",
    "company_id",
    "name",
    "version",
    "preview_json",
    "configuration_json",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormQuery {
    pub form_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormRow {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub version: i64,
    pub preview_json: String,
    pub configuration_json: String,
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

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_PUBLIC_FORM_UNAVAILABLE",
        "The native Marketing form service is unavailable.",
    )
}

fn bounded(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= MAX_ID_LEN
}

/// Public asset ids are plain owner identifiers, not typed `RecordId`s.
pub fn valid_id(value: &str) -> bool {
    bounded(value)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

pub fn validate(query: &FormQuery) -> Result<(), BusinessError> {
    if valid_id(&query.form_id) {
        Ok(())
    } else {
        Err(invalid())
    }
}

fn bounded_text(value: &str, max: usize) -> bool {
    (1..=max).contains(&value.chars().count())
}

fn has_credential_url(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, item)| credential_url(key) || has_credential_url(item)),
        Value::Array(items) => items.iter().any(has_credential_url),
        Value::String(text) => credential_url(text),
        _ => false,
    }
}

fn public_configuration(text: &str) -> Option<String> {
    if !bounded_text(text, MAX_TEXT_LEN) {
        return None;
    }
    let value = serde_json::from_str::<Value>(text).ok()?;
    let refs = refs_value(&value).ok()?;
    if has_credential_url(&value) {
        return None;
    }
    let mut public = json!({ "consentRequired": refs.consent_required });
    if let Some((id, version)) = refs.content {
        public["contentAssetId"] = Value::String(id);
        public["contentVersion"] = Value::from(version);
    }
    if let Some(id) = refs.media {
        public["mediaPublicationId"] = Value::String(id);
    }
    Some(public.to_string())
}

/// Fail closed on a malformed native row. The active/status predicates stay in
/// SQL; here the owner only checks the shape it is willing to expose publicly.
pub fn valid_row(row: &FormRow) -> bool {
    valid_id(&row.id)
        && valid_id(&row.company_id)
        && bounded_text(&row.name, MAX_NAME_LEN)
        && (0..=MAX_SAFE_VERSION).contains(&row.version)
        && canonical_preview(&row.preview_json, MAX_TEXT_LEN).is_some()
        && public_configuration(&row.configuration_json).is_some()
}

impl FormRow {
    /// Build the exact retired source payload. A row has exactly `SOURCE_KEYS`:
    /// no additions and no omissions. Presentation/consent rules remain with
    /// the caller that consumes this source.
    pub fn value(self) -> Value {
        json!({
            "id": self.id,
            "company_id": self.company_id,
            "name": self.name,
            "version": self.version,
            "preview_json": canonical_preview(&self.preview_json, MAX_TEXT_LEN).unwrap_or_default(),
            "configuration_json": public_configuration(&self.configuration_json).unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> FormRow {
        FormRow {
            id: "form-1".into(),
            company_id: "co-1".into(),
            name: "Contact".into(),
            version: 3,
            preview_json: "{\"headline\":\"Hi\"}".into(),
            configuration_json: "{\"consentRequired\":true}".into(),
        }
    }

    #[test]
    fn pins_exact_source_field_set_and_types() {
        let value = row().value();
        let object = value.as_object().unwrap();
        assert_eq!(object.len(), SOURCE_KEYS.len());
        for key in SOURCE_KEYS {
            assert!(object.contains_key(key), "missing field: {key}");
        }
        assert_eq!(value["version"], 3);
        assert_eq!(value["name"], "Contact");
        assert_eq!(value["preview_json"], "{\"headline\":\"Hi\"}");
    }

    #[test]
    fn public_preview_forwards_only_validated_object_members() {
        let clean = FormRow {
            preview_json: r#"{"nested":{"url":"?token=marker","url":"safe"}}"#.into(),
            ..row()
        };
        assert!(valid_row(&clean));
        let value = clean.value();
        assert_eq!(value["preview_json"], r#"{"nested":{"url":"safe"}}"#);
        assert!(!value.to_string().contains("marker"));
        for text in [
            r#"{"url":"safe","url":"?to\tken=marker"}"#,
            r#"{"nested":["https%253A%252F%252Fuser%253Amarker%2540host.invalid"]}"#,
            "[]",
            "broken",
        ] {
            let unsafe_row = FormRow {
                preview_json: text.into(),
                ..row()
            };
            assert!(!valid_row(&unsafe_row));
            assert_eq!(unsafe_row.value()["preview_json"], "");
        }
    }

    #[test]
    fn public_configuration_exposes_only_consent_and_validated_references() {
        let source = FormRow {
            configuration_json: r#"{"consentRequired":true,"contentAssetId":"content-1","contentVersion":2,"mediaPublicationId":"media-1","password":"marker","private":{"label":"marker"}}"#.into(),
            ..row()
        };
        assert!(valid_row(&source));
        let response = source.value();
        assert!(!response.to_string().contains("marker"));
        let config = serde_json::from_str::<Value>(response["configuration_json"].as_str().unwrap()).unwrap();
        assert_eq!(config, json!({
            "consentRequired": true, "contentAssetId": "content-1",
            "contentVersion": 2, "mediaPublicationId": "media-1"
        }));
        for text in [
            r#"{"contentAssetId":"https:\/\/user:marker\u0040host.invalid","contentVersion":2}"#,
            r#"{"contentAssetId":"content-1","contentVersion":2,"mediaPublicationId":"?to\u0009ken=marker"}"#,
            r#"{"callback":"https:\/\/user:marker\u0040host.invalid"}"#,
            r#"{"contentAssetId":"content-1"}"#,
            "[]",
            "broken",
        ] {
            let unsafe_row = FormRow {
                configuration_json: text.into(),
                ..row()
            };
            assert!(!valid_row(&unsafe_row));
            assert_eq!(unsafe_row.value()["configuration_json"], "");
        }
    }

    #[test]
    fn validates_bound_form_ids_and_rows() {
        let query = FormQuery {
            form_id: "form-1".into(),
        };
        assert!(validate(&query).is_ok());
        assert!(validate(&FormQuery {
            form_id: "bad id".into()
        })
        .is_err());
        assert!(validate(&FormQuery {
            form_id: String::new()
        })
        .is_err());
        assert!(valid_row(&row()));
        assert!(!valid_row(&FormRow {
            version: -1,
            ..row()
        }));
        // closed as unavailable, exactly as `sourceRow` rejected it.
        assert!(!valid_row(&FormRow {
            name: String::new(),
            ..row()
        }));
        assert!(!valid_row(&FormRow {
            name: "a".repeat(MAX_NAME_LEN + 1),
            ..row()
        }));
        assert!(valid_row(&FormRow {
            name: "a".repeat(MAX_NAME_LEN),
            ..row()
        }));
        assert!(!valid_row(&FormRow {
            preview_json: String::new(),
            ..row()
        }));
        assert!(!valid_row(&FormRow {
            preview_json: "x".repeat(MAX_TEXT_LEN + 1),
            ..row()
        }));
        assert!(!valid_row(&FormRow {
            configuration_json: String::new(),
            ..row()
        }));
        assert!(!valid_row(&FormRow {
            configuration_json: "x".repeat(MAX_TEXT_LEN + 1),
            ..row()
        }));
        assert!(!valid_row(&FormRow {
            version: MAX_SAFE_VERSION + 1,
            ..row()
        }));
        assert!(valid_row(&FormRow {
            version: MAX_SAFE_VERSION,
            ..row()
        }));
        assert!(valid_row(&FormRow {
            name: "\u{1F600}".repeat(MAX_NAME_LEN),
            ..row()
        }));
        assert!(!valid_row(&FormRow {
            name: "\u{1F600}".repeat(MAX_NAME_LEN + 1),
            ..row()
        }));
        assert!(!valid_row(&FormRow {
            preview_json: "{\"headline\":\"https://user:pw-secret-marker@host.example/x\"}".into(),
            ..row()
        }));
        assert!(!valid_row(&FormRow {
            configuration_json: "{\"callback\":\"https://user:pw-secret-marker@host.example/x\"}".into(),
            ..row()
        }));
        assert!(valid_row(&FormRow {
            configuration_json: "{\"domain\":\"example.com\",\"url\":\"https://example.com/@team\",\"contact\":\"admin@example.com\"}".into(),
            ..row()
        }));
        assert!(valid_row(&FormRow {
            name: "ก".repeat(MAX_NAME_LEN),
            ..row()
        }));
    }
}
