//! Pure types and bounds for the native legal-portal quick-access slice.
//!
//! The retired portal route accepted one strict
//! `{pinnedIds, expectedVersion}` body (4096 raw bytes, at most six pins of
//! 1..=240 UTF-16 units, duplicate-free) plus a command key on POST. The
//! verified session, the Holding binding id and the share list stay
//! composition facts; no SQL and no I/O belong in this file. Slug and key
//! validation stay with the established native Legal portal domain so the
//! two slices cannot drift.

use serde::{Deserialize, Serialize};

pub use crate::adapters::native_r3_legal_portal::domain::{valid_key, valid_slug};

pub const QUICK_ACCESS_SURFACE: &str = "legal_portal";
pub const BODY_LIMIT: usize = 4096;
pub const MAX_PIN_ID_UNITS: usize = 240;
pub const MAX_PINS: usize = 6;
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// Exact retired quick-access wire shape.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickAccessPreferenceWire {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

/// Strict retired `{pinnedIds, expectedVersion}` body. Unknown fields, a
/// negative version, more than six pins, empty or overlong pins and duplicate
/// pins are all rejected before any store runs.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuickAccessBody {
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
}

pub fn valid_body(body: &QuickAccessBody) -> bool {
    if body.expected_version < 0 {
        return false;
    }
    match &body.pinned_ids {
        None => true,
        Some(ids) => {
            let mut seen = std::collections::BTreeSet::new();
            ids.len() <= MAX_PINS
                && ids.iter().all(|id| {
                    !id.is_empty()
                        && id.encode_utf16().count() <= MAX_PIN_ID_UNITS
                        && seen.insert(id.as_str())
                })
        }
    }
}

/// The reply re-validation the retired TS bridge applied to the preference
/// owner response (`preference()` in `native-portal.ts`): null pins, or at
/// most six unique non-empty pins of at most 240 UTF-16 units and a
/// non-negative safe-integer version.
pub fn valid_reply(wire: &QuickAccessPreferenceWire) -> bool {
    if wire.version < 0 || wire.version > MAX_SAFE_INTEGER {
        return false;
    }
    match &wire.pinned_ids {
        None => true,
        Some(ids) => {
            let mut seen = std::collections::BTreeSet::new();
            ids.len() <= MAX_PINS
                && ids.iter().all(|id| {
                    !id.is_empty()
                        && id.encode_utf16().count() <= MAX_PIN_ID_UNITS
                        && seen.insert(id.as_str())
                })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(json: &str) -> QuickAccessBody {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn body_accepts_null_and_unique_bounded_pins() {
        assert!(valid_body(&body(
            r#"{"pinnedIds":null,"expectedVersion":0}"#
        )));
        assert!(valid_body(&body(
            r#"{"pinnedIds":["share:a","share:b"],"expectedVersion":3}"#
        )));
    }

    #[test]
    fn body_rejects_duplicates_overflow_negatives_and_empty_pins() {
        for json in [
            r#"{"pinnedIds":["share:a","share:a"],"expectedVersion":0}"#,
            r#"{"pinnedIds":["share:a","share:b","share:c","share:d","share:e","share:f","share:g"],"expectedVersion":0}"#,
            r#"{"pinnedIds":[""],"expectedVersion":0}"#,
            r#"{"pinnedIds":null,"expectedVersion":-1}"#,
        ] {
            assert!(!valid_body(&body(json)), "{json}");
        }
        let long = format!(
            r#"{{"pinnedIds":["{}"],"expectedVersion":0}}"#,
            "x".repeat(241)
        );
        assert!(!valid_body(&body(&long)));
    }

    #[test]
    fn reply_requires_unique_bounded_pins_and_a_safe_version() {
        let wire = |pinned_ids: Option<Vec<String>>, version: i64| QuickAccessPreferenceWire {
            pinned_ids,
            version,
        };
        assert!(valid_reply(&wire(None, 0)));
        assert!(valid_reply(&wire(Some(vec!["share:a".into()]), 2)));
        assert!(valid_reply(&wire(Some(vec!["x".repeat(240)]), 0)));
        assert!(!valid_reply(&wire(Some(vec!["x".repeat(241)]), 0)));
        assert!(!valid_reply(&wire(
            Some(vec!["share:a".into(), "share:a".into()]),
            0
        )));
        assert!(!valid_reply(&wire(None, -1)));
        assert!(!valid_reply(&wire(None, MAX_SAFE_INTEGER + 1)));
    }

    #[test]
    fn slug_and_key_validation_match_the_native_portal_domain() {
        assert!(valid_slug("acme-1"));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug(""));
        assert!(valid_key("cmd-1"));
        assert!(!valid_key(""));
        assert_eq!(QUICK_ACCESS_SURFACE, "legal_portal");
    }
}
