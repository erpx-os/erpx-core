//! Learning purchase controls carried by the workspace/detail root reads.
//!
//! Byte port of the retained TypeScript `domain/purchase-controls.ts` wire
//! shape: one `{newWork,settleExisting,history,revision}` entry per
//! capability. The whole map is absent in disabled mode, which is the
//! projection's pass-through contract; the per-capability flags are the
//! commercial `purchased_accesses` result reduced to presentation form.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// Capabilities admitted on the root reads, in retained TS order.
pub const LEARNING_CAPABILITIES: [&str; 5] = [
    "learn.courses",
    "learn.assignments",
    "learn.results",
    "learn.certificates",
    "people.learner-reference",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LearningPurchaseControl {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

/// Partial per-capability controls exactly as the retained TS type states:
/// a capability absent from the map never grants history.
pub type LearningPurchaseControls = BTreeMap<String, LearningPurchaseControl>;

pub trait LearningPurchaseHistory {
    fn history(&self, capability: &str) -> bool;
}

impl LearningPurchaseHistory for LearningPurchaseControls {
    fn history(&self, capability: &str) -> bool {
        self.get(capability).is_some_and(|control| control.history)
    }
}

/// Retained TS write-side `requirePurchase` purposes, plus `history` for
/// symmetry with the read gate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LearningPurchasePurpose {
    NewWork,
    SettleExisting,
    History,
}

impl LearningPurchasePurpose {
    pub fn granted(self, control: &LearningPurchaseControl) -> bool {
        match self {
            Self::NewWork => control.new_work,
            Self::SettleExisting => control.settle_existing,
            Self::History => control.history,
        }
    }
}

/// Byte port of the retained TS bridge `requirePurchase`: disabled mode
/// (`None` controls) admits everything; a present map refuses unless the
/// capability flag for the purpose is exactly granted. Absent capabilities
/// never grant.
pub fn require_learning_purchase(
    controls: &Option<LearningPurchaseControls>,
    capability: &str,
    purpose: LearningPurchasePurpose,
) -> Result<(), BusinessError> {
    match controls {
        Some(controls)
            if !controls
                .get(capability)
                .is_some_and(|control| purpose.granted(control)) =>
        {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "LEARNING_PURCHASE_REQUIRED",
                "Your current Company package does not include this Learning command.",
            ))
        }
        _ => Ok(()),
    }
}

pub trait LearningPurchaseWire {
    fn to_value(&self) -> Value;
}

impl LearningPurchaseWire for LearningPurchaseControls {
    fn to_value(&self) -> Value {
        let mut object = Map::new();
        for capability in LEARNING_CAPABILITIES {
            if let Some(control) = self.get(capability) {
                object.insert(capability.to_owned(), control_value(control));
            }
        }
        for (capability, control) in self {
            if !LEARNING_CAPABILITIES.contains(&capability.as_str()) {
                object.insert(capability.clone(), control_value(control));
            }
        }
        Value::Object(object)
    }
}

fn control_value(control: &LearningPurchaseControl) -> Value {
    json!({
        "newWork": control.new_work,
        "settleExisting": control.settle_existing,
        "history": control.history,
        "revision": control.revision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls() -> LearningPurchaseControls {
        LEARNING_CAPABILITIES
            .iter()
            .enumerate()
            .map(|(index, code)| {
                (
                    (*code).to_owned(),
                    LearningPurchaseControl {
                        new_work: index % 2 == 0,
                        settle_existing: true,
                        history: index != 2,
                        revision: format!("rev-{index}"),
                    },
                )
            })
            .collect()
    }

    #[test]
    fn wire_shape_matches_retained_ts_projection() {
        let value = controls().to_value();
        assert_eq!(
            value,
            json!({
                "learn.courses": {"newWork": true, "settleExisting": true, "history": true, "revision": "rev-0"},
                "learn.assignments": {"newWork": false, "settleExisting": true, "history": true, "revision": "rev-1"},
                "learn.results": {"newWork": true, "settleExisting": true, "history": false, "revision": "rev-2"},
                "learn.certificates": {"newWork": false, "settleExisting": true, "history": true, "revision": "rev-3"},
                "people.learner-reference": {"newWork": true, "settleExisting": true, "history": true, "revision": "rev-4"},
            })
        );
        // serde_json maps sort keys; wire parity is the key set, not order.
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        let mut expected = LEARNING_CAPABILITIES.to_vec();
        expected.sort_unstable();
        assert_eq!(keys, expected);
    }

    #[test]
    fn require_purchase_mirrors_ts_bridge_gate() {
        use erpx_platform_shared_server::public::FailureKind;
        // Disabled mode admits every command.
        assert!(
            require_learning_purchase(
                &None,
                "learn.courses",
                LearningPurchasePurpose::NewWork
            )
            .is_ok()
        );
        let map = controls();
        // learn.courses: index 0 -> newWork true, settleExisting true.
        assert!(require_learning_purchase(
            &Some(map.clone()),
            "learn.courses",
            LearningPurchasePurpose::NewWork
        )
        .is_ok());
        // learn.assignments: index 1 -> newWork false.
        let error = require_learning_purchase(
            &Some(map.clone()),
            "learn.assignments",
            LearningPurchasePurpose::NewWork,
        )
        .unwrap_err();
        assert_eq!(error.code, "LEARNING_PURCHASE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            error.message,
            "Your current Company package does not include this Learning command."
        );
        // Absent capability never grants, even for settleExisting/history.
        assert!(
            require_learning_purchase(
                &Some(map),
                "learn.unknown",
                LearningPurchasePurpose::SettleExisting
            )
            .is_err()
        );
        // Empty present map refuses (shadow/enforced with no access).
        assert!(require_learning_purchase(
            &Some(LearningPurchaseControls::new()),
            "learn.courses",
            LearningPurchasePurpose::History
        )
        .is_err());
    }

    #[test]
    fn absent_capability_never_grants_history() {
        let mut map = controls();
        assert!(!map.history("learn.results"));
        assert!(map.history("learn.unknown") == false);
        map.remove("learn.courses");
        assert!(!map.history("learn.courses"));
        assert!(!LearningPurchaseControls::new().history("learn.assignments"));
        assert_eq!(LearningPurchaseControls::new().to_value(), json!({}));
    }
}
