//! Pure types and bounds for the native customer-portal quick-access slice.
//!
//! The retired portal route accepted one strict
//! `{pinnedIds, expectedVersion}` body (4096 raw bytes, at most six pins of
//! 1..=240 UTF-16 units, duplicate-free) plus a command key on POST. The
//! verified session, the Holding binding id and the portal items stay
//! composition facts; no SQL and no I/O belong in this file.

use serde::{Deserialize, Serialize};

pub const QUICK_ACCESS_SURFACE: &str = "customer_portal";
pub const BODY_LIMIT: usize = 4096;
pub const MAX_SLUG: usize = 128;
pub const MAX_PIN_ID_UNITS: usize = 240;
pub const MAX_PINS: usize = 6;
pub const MAX_KEY_UNITS: usize = 200;
/// The retired TS transport re-validated the preference reply with the
/// tighter 200-unit pin bound (`pinned()` in portal-quick-access-request.ts).
pub const MAX_REPLY_PIN_ID_UNITS: usize = 200;
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// Exact retired quick-access wire shape.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickAccessPreferenceWire {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

/// One portal document fact the pin set is derived from; only `binding_id`
/// crosses into the preference owner (`order:{binding_id}`).
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PortalItemWire {
    #[serde(default)]
    pub binding_id: String,
    #[serde(default)]
    pub number: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub due_date: String,
}

impl PortalItemWire {
    /// `customerPortalQuickAccess` derives the available pin set with an
    /// `order:` prefix scoped to the current portal grant.
    pub fn pin_id(&self) -> String {
        format!("order:{}", self.binding_id)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct QuickAccessHeaders(pub Vec<(String, Vec<u8>)>);

impl QuickAccessHeaders {
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.0
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_slice())
    }

    pub fn get_all(&self, name: &str) -> Vec<&[u8]> {
        self.0
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_slice())
            .collect()
    }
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
    if body.expected_version < 0 || body.expected_version > MAX_SAFE_INTEGER {
        return false;
    }
    match &body.pinned_ids {
        None => true,
        Some(ids) => {
            let mut seen = std::collections::BTreeSet::new();
            ids.len() <= MAX_PINS
                && ids.iter().all(|id| {
                    !id.is_empty()
                        && id.chars().count() <= MAX_PIN_ID_UNITS
                        && seen.insert(id.as_str())
                })
        }
    }
}

/// The reply re-validation the retired TS applied to the preference owner
/// response: null pins, or at most six unique non-empty pins of at most 200
/// UTF-16 units and a non-negative safe-integer version.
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
                        && id.chars().count() <= MAX_REPLY_PIN_ID_UNITS
                        && seen.insert(id.as_str())
                })
        }
    }
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_SLUG
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn valid_key(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= MAX_KEY_UNITS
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
            r#"{"pinnedIds":["order:a","order:b"],"expectedVersion":3}"#
        )));
    }

    #[test]
    fn body_rejects_duplicates_overflow_negatives_and_empty_pins() {
        for json in [
            r#"{"pinnedIds":["order:a","order:a"],"expectedVersion":0}"#,
            r#"{"pinnedIds":["order:a","order:b","order:c","order:d","order:e","order:f","order:g"],"expectedVersion":0}"#,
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
    fn reply_uses_the_tighter_retired_transport_bound() {
        let wire = |pinned_ids: Option<Vec<String>>, version: i64| QuickAccessPreferenceWire {
            pinned_ids,
            version,
        };
        assert!(valid_reply(&wire(None, 0)));
        assert!(valid_reply(&wire(Some(vec!["order:a".into()]), 2)));
        assert!(!valid_reply(&wire(Some(vec!["x".repeat(201)]), 0)));
        assert!(!valid_reply(&wire(
            Some(vec!["order:a".into(), "order:a".into()]),
            0
        )));
        assert!(!valid_reply(&wire(None, -1)));
    }

    #[test]
    fn pin_bounds_count_unicode_scalars() {
        let body_with = |pin: String| QuickAccessBody {
            pinned_ids: Some(vec![pin]),
            expected_version: 0,
        };
        assert!(valid_body(&body_with("😀".repeat(240))));
        assert!(!valid_body(&body_with("😀".repeat(241))));
        let wire = |pin: String| QuickAccessPreferenceWire {
            pinned_ids: Some(vec![pin]),
            version: 0,
        };
        assert!(valid_reply(&wire("😀".repeat(200))));
        assert!(!valid_reply(&wire("😀".repeat(201))));
        assert!(valid_reply(&wire("é".repeat(200))));
        assert!(!valid_reply(&wire("é".repeat(201))));
    }

    #[test]
    fn pin_id_is_the_order_scoped_binding() {
        let item = PortalItemWire {
            binding_id: "b-1".into(),
            ..PortalItemWire::default()
        };
        assert_eq!(item.pin_id(), "order:b-1");
        assert_eq!(QUICK_ACCESS_SURFACE, "customer_portal");
    }

    #[test]
    fn headers_snapshot_preserves_duplicates_and_non_utf8_values() {
        let headers = QuickAccessHeaders(vec![
            ("X-Test".into(), vec![0xff, 0xfe]),
            ("x-test".into(), b"second".to_vec()),
        ]);
        assert_eq!(headers.get("X-TEST"), Some(&[0xff, 0xfe][..]));
        assert_eq!(
            headers.get_all("x-test"),
            vec![&[0xff, 0xfe][..], &b"second"[..]]
        );
        assert_eq!(headers.get("missing"), None);
    }
}
