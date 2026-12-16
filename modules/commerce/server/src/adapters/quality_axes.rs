//! Revision-carrying purchased axes for the Quality per-hold
//! purchase-source preload (`quality_hold_rows`).
//!
//! Verdict on the revision source (census 2026-12-10): the retained
//! revision is **not** commerce-owned and cannot be recomputed
//! here. TS `readPurchasedAccesses`
//! (`modules/commercial/server/src/adapters/purchase-command-boundary.ts:62`)
//! computes one revision per call —
//! `sha256(capabilityRevisionSource(companyId, grants, now, history))`
//! — and stamps it on every capability entry (disabled mode stamps
//! `"disabled"`). The Rust mirror already exists in the commercial
//! crate: `capability_revision` (`domain/capability_decision.rs:163`)
//! used by `purchased_access` / `purchased_accesses`
//! (`application/capability_decision.rs:284,307`, public re-export
//! `erpx_commercial_server::public::capability_decision::purchased_accesses`),
//! over `CompanyPurchaseFacts` from `PgCompanyPurchaseReader`
//! (commercial-owned grants/history tables). The commerce crate's
//! [`CommercePurchaseAccessPort`](super::order_flow::CommercePurchaseAccessPort)
//! deliberately drops revision/codes because its commerce-internal
//! consumers never stamp a witness with it.
//!
//! Duplicating the grant/history reads or the revision hashing in
//! this crate would invent a second authority surface, so this
//! module carries the revision opaquely instead: composition
//! pre-resolves the commercial `purchased_accesses` once per unit
//! and fills [`CommerceQualityAxes`] verbatim (1:1 field mapping
//! `PurchasedAccess{new_work, settle_existing, history, revision}`
//! -> [`CommercePurchasedAccessWithRevision`]), then adapts the
//! inherent `purchased` / `quality_revision` pair onto the quality
//! crate's sync `PurchaseAxesResolver` trait. This module executes
//! no SQL and grants nothing.
use crate::adapters::order_flow::CommercePurchasedAccess;
use std::collections::BTreeMap;

/// Retained quality preload union (`purchases.ts:16`): every
/// capability any quality source can require, plus the no-source
/// default. Composition preloads exactly this set per unit.
pub const QUALITY_PURCHASE_CAPABILITIES: [&str; 5] = [
    "supply.quality",
    "supply.receiving",
    "supply.stock",
    "sales.orders",
    "inventory.stock-core",
];

/// The capability whose revision the retained aggregation stamps
/// (`access["supply.quality"].revision`).
pub const QUALITY_REVISION_CAPABILITY: &str = "supply.quality";

/// One capability's purchased axes plus the shared snapshot
/// revision carried from the commercial catalogue read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommercePurchasedAccessWithRevision {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

impl CommercePurchasedAccessWithRevision {
    /// Lift the existing revision-less commerce access, attaching
    /// the snapshot revision composition read alongside it.
    pub fn from_access(access: &CommercePurchasedAccess, revision: String) -> Self {
        Self {
            new_work: access.new_work,
            settle_existing: access.settle_existing,
            history: access.history,
            revision,
        }
    }
}

/// Mirror of the quality crate's `CapabilityAxes` (1:1 fields).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommerceQualityCapabilityAxes {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

impl CommerceQualityCapabilityAxes {
    /// Fail-closed axes for a capability absent from the preload.
    /// (Retained TS would dereference `undefined` and throw; the
    /// Rust quality aggregation contract treats missing as denied
    /// on every axis, and correct wiring preloads the full union
    /// so this arm is unreachable.)
    pub const DENIED: Self = Self {
        new_work: false,
        settle_existing: false,
        history: false,
    };
}

/// Preloaded purchased axes for one company snapshot, ready to
/// adapt onto the quality `PurchaseAxesResolver` trait.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceQualityAxes {
    by_capability: BTreeMap<String, CommercePurchasedAccessWithRevision>,
    revision: String,
}

impl CommerceQualityAxes {
    /// Build from pre-resolved accesses. The stamped revision is
    /// the `supply.quality` entry's revision when present (retained
    /// aggregation), otherwise the first entry's — equivalent under
    /// correct wiring because one `purchased_accesses` call stamps
    /// a single revision on every entry. An empty preload stamps
    /// `""` and denies every capability; composition must not
    /// preload empty for a live unit.
    pub fn new(by_capability: BTreeMap<String, CommercePurchasedAccessWithRevision>) -> Self {
        let revision = by_capability
            .get(QUALITY_REVISION_CAPABILITY)
            .or_else(|| by_capability.values().next())
            .map(|access| access.revision.clone())
            .unwrap_or_default();
        Self {
            by_capability,
            revision,
        }
    }

    /// Retained entry for one capability, when preloaded.
    pub fn get(&self, capability: &str) -> Option<&CommercePurchasedAccessWithRevision> {
        self.by_capability.get(capability)
    }

    /// Axes for one capability; missing preload entry -> all denied.
    pub fn purchased(&self, capability: &str) -> CommerceQualityCapabilityAxes {
        self.by_capability
            .get(capability)
            .map(|access| CommerceQualityCapabilityAxes {
                new_work: access.new_work,
                settle_existing: access.settle_existing,
                history: access.history,
            })
            .unwrap_or(CommerceQualityCapabilityAxes::DENIED)
    }

    /// The snapshot revision the quality aggregation stamps.
    pub fn quality_revision(&self) -> &str {
        &self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn access(new_work: bool, settle_existing: bool, history: bool, revision: &str) -> CommercePurchasedAccessWithRevision {
        CommercePurchasedAccessWithRevision {
            new_work,
            settle_existing,
            history,
            revision: revision.to_owned(),
        }
    }

    fn preloaded() -> CommerceQualityAxes {
        CommerceQualityAxes::new(BTreeMap::from([
            ("supply.quality".into(), access(true, true, true, "rev-1")),
            ("supply.receiving".into(), access(true, false, true, "rev-1")),
            ("supply.stock".into(), access(false, true, true, "rev-1")),
            ("sales.orders".into(), access(true, true, false, "rev-1")),
            ("inventory.stock-core".into(), access(true, true, true, "rev-1")),
        ]))
    }

    #[test]
    fn multi_capability_preload_stamps_the_shared_revision() {
        let axes = preloaded();
        assert_eq!(axes.quality_revision(), "rev-1");
        assert_eq!(
            axes.purchased("supply.receiving"),
            CommerceQualityCapabilityAxes { new_work: true, settle_existing: false, history: true }
        );
        assert_eq!(
            axes.purchased("sales.orders"),
            CommerceQualityCapabilityAxes { new_work: true, settle_existing: true, history: false }
        );
        // Every retained-union capability resolves from the preload.
        for capability in QUALITY_PURCHASE_CAPABILITIES {
            assert!(axes.get(capability).is_some(), "{capability}");
        }
    }

    #[test]
    fn quality_revision_prefers_supply_quality_then_first_entry() {
        // Divergent synthetic revisions: retained aggregation reads
        // supply.quality specifically.
        let axes = CommerceQualityAxes::new(BTreeMap::from([
            ("supply.quality".into(), access(true, true, true, "rev-quality")),
            ("sales.orders".into(), access(true, true, true, "rev-other")),
        ]));
        assert_eq!(axes.quality_revision(), "rev-quality");

        // Without supply.quality, first entry (BTree order) stands in;
        // unreachable under correct wiring (union always preloads it).
        let axes = CommerceQualityAxes::new(BTreeMap::from([
            ("supply.stock".into(), access(true, true, true, "rev-b")),
            ("sales.orders".into(), access(true, true, true, "rev-a")),
        ]));
        assert_eq!(axes.quality_revision(), "rev-a");
    }

    #[test]
    fn missing_capability_is_denied_on_every_axis() {
        let axes = preloaded();
        assert_eq!(axes.get("unknown.capability"), None);
        assert_eq!(
            axes.purchased("unknown.capability"),
            CommerceQualityCapabilityAxes::DENIED
        );

        let empty = CommerceQualityAxes::new(BTreeMap::new());
        assert_eq!(empty.quality_revision(), "");
        assert_eq!(empty.purchased("supply.quality"), CommerceQualityCapabilityAxes::DENIED);
    }

    #[test]
    fn disabled_mode_shape_carries_through_verbatim() {
        // Commercial disabled_access(): all granted, revision "disabled".
        let axes = CommerceQualityAxes::new(BTreeMap::from([
            (
                "supply.quality".into(),
                access(true, true, true, "disabled"),
            ),
            (
                "supply.stock".into(),
                access(true, true, true, "disabled"),
            ),
        ]));
        assert_eq!(axes.quality_revision(), "disabled");
        assert_eq!(
            axes.purchased("supply.stock"),
            CommerceQualityCapabilityAxes { new_work: true, settle_existing: true, history: true }
        );
    }

    #[test]
    fn from_access_lifts_existing_commerce_access() {
        let lifted = CommercePurchasedAccessWithRevision::from_access(
            &CommercePurchasedAccess {
                new_work: true,
                settle_existing: false,
                history: true,
                history_denial: None,
            },
            "rev-9".into(),
        );
        assert_eq!(lifted, access(true, false, true, "rev-9"));
    }
}
