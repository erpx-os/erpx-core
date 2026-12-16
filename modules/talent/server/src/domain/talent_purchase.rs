//! Portable Talent purchased-capability policy.
//!
//! Native successor of the purchase vocabulary behind the retained
//! `withTalentPurchasedRead` list gate and `talentPurchaseControls`
//! (`adapters/purchases.ts`): the four `recruit.*` capabilities, the
//! Talent package enforcement mode behind
//! `talentPackageEnforcementMode`, and the per-capability control
//! presentation `readPurchasedAccesses` produced for them. Nothing
//! here reaches a database, the environment or a clock; mode
//! resolution takes both inputs explicitly so the binding keeps
//! ownership of configuration, and the purchase facts themselves
//! stay with the Commercial owner port (see the application module).

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// One retained Talent capability (`TalentCapability` in
/// `adapters/purchases.ts`). The workspace list gate requires all
/// four at purpose `history`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TalentCapability {
    Positions,
    Candidates,
    Applications,
    Offers,
}

impl TalentCapability {
    /// Every workspace-gated capability, in the retained
    /// `capabilities` order (`recruit.positions`,
    /// `recruit.candidates`, `recruit.applications`,
    /// `recruit.offers`).
    pub const ALL: [TalentCapability; 4] = [
        TalentCapability::Positions,
        TalentCapability::Candidates,
        TalentCapability::Applications,
        TalentCapability::Offers,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Positions => "recruit.positions",
            Self::Candidates => "recruit.candidates",
            Self::Applications => "recruit.applications",
            Self::Offers => "recruit.offers",
        }
    }
}

/// Retained Talent package enforcement modes (`PackageEnforcementMode`
/// as selected by `talentPackageEnforcementMode` over
/// `ERPX_TALENT_PACKAGE_ENFORCEMENT`). The Commercial owner port
/// carries the same three modes; composition maps between them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TalentEnforcementMode {
    Disabled,
    Shadow,
    Enforced,
}

impl TalentEnforcementMode {
    /// Mirrors `developmentPackageEnforcementMode`: an unset value
    /// is `disabled`; any other value outside the three modes is a
    /// configuration error; a non-disabled mode outside the local
    /// environment is an environment error. `value` is the raw
    /// environment value and `environment_is_local` the binding's
    /// runtime-environment witness.
    pub fn resolve(
        value: Option<&str>,
        environment_is_local: bool,
    ) -> Result<Self, BusinessError> {
        match value.unwrap_or("disabled") {
            "disabled" => Ok(Self::Disabled),
            "shadow" | "enforced" => {
                if !environment_is_local {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PACKAGE_ENFORCEMENT_ENVIRONMENT",
                        "Package enforcement is unavailable in this environment.",
                    ));
                }
                Ok(if value == Some("shadow") {
                    Self::Shadow
                } else {
                    Self::Enforced
                })
            }
            _ => Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            )),
        }
    }
}

/// One capability's purchase control presentation: exactly the
/// `{ newWork, settleExisting, history, revision }` object
/// `talentPurchaseControls` mapped out of `readPurchasedAccesses`
/// (the decision codes stay inside the Commercial port that
/// produced the flags).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalentPurchaseControl {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_pin_the_retained_history_gate_set() {
        assert_eq!(
            TalentCapability::ALL.map(|capability| capability.as_str()),
            [
                "recruit.positions",
                "recruit.candidates",
                "recruit.applications",
                "recruit.offers"
            ]
        );
    }

    #[test]
    fn mode_resolution_mirrors_the_retained_rollout() {
        // Unset and explicit disabled never consult the environment.
        assert_eq!(
            TalentEnforcementMode::resolve(None, false),
            Ok(TalentEnforcementMode::Disabled)
        );
        assert_eq!(
            TalentEnforcementMode::resolve(Some("disabled"), false),
            Ok(TalentEnforcementMode::Disabled)
        );
        assert_eq!(
            TalentEnforcementMode::resolve(Some("shadow"), true),
            Ok(TalentEnforcementMode::Shadow)
        );
        assert_eq!(
            TalentEnforcementMode::resolve(Some("enforced"), true),
            Ok(TalentEnforcementMode::Enforced)
        );

        let error = TalentEnforcementMode::resolve(Some("enforced"), false).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT");

        let error = TalentEnforcementMode::resolve(Some("bogus"), true).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PACKAGE_ENFORCEMENT_CONFIGURATION");
    }
}
