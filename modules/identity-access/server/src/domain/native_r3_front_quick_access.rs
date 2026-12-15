//! Pure scope and reply rules for `GET|POST /api/v1/front-access/quick-access`.
//!
//! Ported from the retired TypeScript Front request
//! (`work-projection/server/src/adapters/front-quick-access-request.ts`
//! `frontQuickAccessRequest`) and the `preference(data, false)` reply pin in
//! `adapters/native-account-entry.ts`:
//! - scope is always `surface = "front-picker"`, `contextKey = <app>`
//!   (`pos` or `pms`, derived by the ingress from the registered Host);
//! - a save with a non-empty pin list validates pins against the Front
//!   company catalogue ids; an empty or null pin list carries no catalogue
//!   scope (`availableIds = []`), exactly as the retired
//!   `input.pinnedIds && input.pinnedIds.length ? ... : []` expression;
//! - the reply pin allows duplicate pins (unlike account quick-access):
//!   exact `pinnedIds`/`version` keys, a safe non-negative version, and
//!   null or at most six pins of 1..200 UTF-16 units.
//!
//! Session resolution, the company catalogue and the preference transaction
//! stay with composition ports; this module owns no IO and no SQL.
use crate::adapters::account_entry_http::FrontQuickAccessApp;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// Largest `Number.isSafeInteger` magnitude in the TypeScript reply pin.
const MAX_SAFE_VERSION: i64 = 9_007_199_254_740_991;

/// The validated preference reply shared by the Front read and save
/// (`{pinnedIds, version}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontPreference {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

impl FrontPreference {
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "pinnedIds": self.pinned_ids,
            "version": self.version,
        })
    }
}

/// One validated save change (the retired route's strict body plus the
/// `Idempotency-Key` the ingress guard extracted).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontQuickAccessChange {
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
    pub request_key: String,
}

/// Verified preference scope for one Front app: the `surface` and
/// `contextKey` the retired request derived, plus the catalogue ids a
/// non-empty save is validated against (`availableIds`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontPreferenceScope {
    pub surface: String,
    pub context_key: String,
    pub available_ids: Vec<String>,
}

/// Exact scope derivation of the retired Front request: the surface is
/// always `front-picker` and the context key is the Front app string.
pub fn derive_front_scope(
    app: FrontQuickAccessApp,
    available_ids: Vec<String>,
) -> FrontPreferenceScope {
    FrontPreferenceScope {
        surface: "front-picker".to_owned(),
        context_key: app.as_str().to_owned(),
        available_ids,
    }
}

/// The retired `availableIds` expression: only a non-empty pin list is
/// validated against the Front company catalogue; null or empty pins carry
/// an empty scope and never consult the catalogue.
pub fn available_ids_for_change(
    pinned_ids: &Option<Vec<String>>,
    catalogue_ids: Vec<String>,
) -> Vec<String> {
    match pinned_ids {
        Some(ids) if !ids.is_empty() => catalogue_ids,
        _ => Vec::new(),
    }
}

fn invalid_reply() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID",
        "The native Account entry reply was invalid.",
    )
}

/// Exact port of the `preference(data, false)` reply pin from
/// `native-account-entry.ts`: an object with exactly the `pinnedIds` and
/// `version` keys, a safe non-negative integer version, and pinned ids that
/// are null or at most six strings of 1..200 UTF-16 units. Duplicates are
/// allowed — the Front schema never required uniqueness. Any drift fails
/// closed with the exact 503 reply error.
pub fn pin_front_preference(value: &Value) -> Result<FrontPreference, BusinessError> {
    let Value::Object(map) = value else {
        return Err(invalid_reply());
    };
    if map.len() != 2 || !map.contains_key("pinnedIds") || !map.contains_key("version") {
        return Err(invalid_reply());
    }
    let version = pin_version(map.get("version").unwrap())?;
    let pinned_ids = pin_ids(map.get("pinnedIds").unwrap())?;
    Ok(FrontPreference {
        pinned_ids,
        version,
    })
}

fn pin_version(value: &Value) -> Result<i64, BusinessError> {
    let Some(number) = value.as_number() else {
        return Err(invalid_reply());
    };
    let Some(version) = number.as_i64() else {
        return Err(invalid_reply());
    };
    if !(0..=MAX_SAFE_VERSION).contains(&version) {
        return Err(invalid_reply());
    }
    Ok(version)
}

fn pin_ids(value: &Value) -> Result<Option<Vec<String>>, BusinessError> {
    if value.is_null() {
        return Ok(None);
    }
    let Value::Array(items) = value else {
        return Err(invalid_reply());
    };
    if items.len() > 6 {
        return Err(invalid_reply());
    }
    let mut ids: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        let Value::String(text) = item else {
            return Err(invalid_reply());
        };
        let length = text.encode_utf16().count();
        if length == 0 || length > 200 {
            return Err(invalid_reply());
        }
        ids.push(text.clone());
    }
    Ok(Some(ids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scope_is_front_picker_with_app_context() {
        assert_eq!(
            derive_front_scope(FrontQuickAccessApp::Pos, vec!["co-1".into()]),
            FrontPreferenceScope {
                surface: "front-picker".into(),
                context_key: "pos".into(),
                available_ids: vec!["co-1".into()],
            }
        );
        assert_eq!(
            derive_front_scope(FrontQuickAccessApp::Pms, vec![]).context_key,
            "pms"
        );
    }

    #[test]
    fn available_ids_only_for_non_empty_pins() {
        let catalogue = vec!["co-1".to_owned(), "co-2".to_owned()];
        assert_eq!(
            available_ids_for_change(&Some(vec!["co-1".into()]), catalogue.clone()),
            catalogue
        );
        assert_eq!(
            available_ids_for_change(&Some(vec![]), catalogue.clone()),
            Vec::<String>::new()
        );
        assert_eq!(
            available_ids_for_change(&None, catalogue),
            Vec::<String>::new()
        );
    }

    #[test]
    fn pin_front_preference_accepts_duplicates() {
        assert_eq!(
            pin_front_preference(&json!({"pinnedIds": ["a", "a"], "version": 3})).unwrap(),
            FrontPreference {
                pinned_ids: Some(vec!["a".into(), "a".into()]),
                version: 3,
            }
        );
        assert_eq!(
            pin_front_preference(&json!({"pinnedIds": null, "version": 0})).unwrap(),
            FrontPreference {
                pinned_ids: None,
                version: 0,
            }
        );
        let pinned =
            pin_front_preference(&json!({"pinnedIds": ["co-1"], "version": 9007199254740991_i64}))
                .unwrap();
        assert_eq!(
            pinned.into_value(),
            json!({"pinnedIds": ["co-1"], "version": 9007199254740991_i64})
        );
    }

    #[test]
    fn pin_front_preference_rejects_every_drift() {
        let long = "x".repeat(201);
        for value in [
            json!({"pinnedIds": ["a"], "version": 1, "extra": true}),
            json!({"pinnedIds": ["a"]}),
            json!({"version": 1}),
            json!({"pinnedIds": ["a"], "version": -1}),
            json!({"pinnedIds": ["a"], "version": 1.5}),
            json!({"pinnedIds": ["a"], "version": 9007199254740992_i64}),
            json!({"pinnedIds": ["a"], "version": "1"}),
            json!({"pinnedIds": [""], "version": 1}),
            json!({"pinnedIds": [long.as_str()], "version": 1}),
            json!({"pinnedIds": ["1", "2", "3", "4", "5", "6", "7"], "version": 1}),
            json!({"pinnedIds": [1], "version": 1}),
            json!({"pinnedIds": "co-1", "version": 1}),
            json!(["pinnedIds", 1]),
            json!(null),
        ] {
            let error = pin_front_preference(&value).unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable, "value={value}");
            assert_eq!(
                error.code, "NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID",
                "value={value}"
            );
            assert_eq!(
                error.message, "The native Account entry reply was invalid.",
                "value={value}"
            );
        }
    }
}
