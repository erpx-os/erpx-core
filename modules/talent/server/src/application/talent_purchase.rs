//! Talent purchased-history gate use cases.
//!
//! Native successors of `withTalentPurchasedRead` and
//! `talentPurchaseControls` (`adapters/purchases.ts`). The retained
//! list gate ran, in order: the Talent enforcement mode (disabled
//! short-circuits the whole gate, authority included), the current
//! Recruitment authority witness, then one
//! `checkPurchasedCapability(..., purpose: "history")` per required
//! capability, then the workspace read. Denial in enforced mode
//! threw the package error before any row was read; shadow observed
//! and never blocked. These use cases preserve that purchase half
//! exactly: disabled returns without touching the port, every
//! required capability is checked in order at the given mode, and
//! the first denial propagates as an error — never as rows. The
//! authority witness remains a binding concern that must precede
//! [`require_talent_history`] in non-disabled modes, exactly as
//! `requireTalentCurrentAuthority` preceded the purchase loop in
//! TS; [`talent_workspace`] keeps its own reviewer authorization
//! either way.
//!
//! The port is the Commercial purchase resolution bound by
//! composition: the native `CapabilityDecisionPort`
//! (`require` at purpose `history` for the check, `accesses` for
//! the controls) over the same Company facts, with this crate
//! carrying no Commercial dependency — the same binding shape the
//! Commerce owner uses for its purchase reads. `now_ms` is passed
//! through untouched; grant/database times stay Commercial facts.

use crate::domain::talent_purchase::{
    TalentCapability, TalentEnforcementMode, TalentPurchaseControl,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type TalentPurchaseFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Commercial purchase resolution for one Company. Implementations
/// evaluate the retained decisions over the caller's existing unit:
/// `check_history` admits in disabled/shadow modes and refuses in
/// enforced mode with the retained package error (Forbidden, the
/// decision code, "This package does not permit the requested
/// work."); `accesses` returns one control per distinct requested
/// capability, in request order, from one purchase/history
/// snapshot (shadow admits every purpose while the codes stay
/// Commercial-side).
pub trait TalentPurchaseRead: Send + Sync {
    fn check_history<'a>(
        &'a mut self,
        company_id: &'a str,
        capability: TalentCapability,
        mode: TalentEnforcementMode,
        now_ms: i64,
    ) -> TalentPurchaseFuture<'a, ()>;
    fn accesses<'a>(
        &'a mut self,
        company_id: &'a str,
        capabilities: &'a [TalentCapability],
        mode: TalentEnforcementMode,
        now_ms: i64,
    ) -> TalentPurchaseFuture<'a, Vec<TalentPurchaseControl>>;
}

/// The retained `withTalentPurchasedRead` purchase loop: disabled
/// mode admits without touching the port; otherwise each required
/// capability is checked at purpose `history`, in order, and the
/// first refusal propagates so the binding surfaces an error and
/// never invokes the workspace read.
pub async fn require_talent_history<P: TalentPurchaseRead>(
    port: &mut P,
    company_id: &str,
    required: &[TalentCapability],
    mode: TalentEnforcementMode,
    now_ms: i64,
) -> Result<(), BusinessError> {
    if mode == TalentEnforcementMode::Disabled {
        return Ok(());
    }
    for capability in required {
        port.check_history(company_id, *capability, mode, now_ms)
            .await?;
    }
    Ok(())
}

/// The retained `talentPurchaseControls` resolution: disabled mode
/// has no controls (`None`, as TS returned `undefined`) and never
/// touches the port; otherwise one control per capability of
/// [`TalentCapability::ALL`], in that order.
pub async fn talent_purchase_controls<P: TalentPurchaseRead>(
    port: &mut P,
    company_id: &str,
    mode: TalentEnforcementMode,
    now_ms: i64,
) -> Result<Option<Vec<TalentPurchaseControl>>, BusinessError> {
    if mode == TalentEnforcementMode::Disabled {
        return Ok(None);
    }
    Ok(Some(
        port.accesses(company_id, &TalentCapability::ALL, mode, now_ms)
            .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::talent_workspace::source_invalid;
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::Mutex;

    const NOW: i64 = 1_800_000_000_000;

    fn control(history: bool) -> TalentPurchaseControl {
        TalentPurchaseControl {
            new_work: true,
            settle_existing: true,
            history,
            revision: "revision-1".into(),
        }
    }

    /// Records every port call; `fail_on` names the capability whose
    /// history check refuses, `fail` fails every call.
    struct Fake {
        calls: Mutex<Vec<(TalentCapability, TalentEnforcementMode, i64)>>,
        fail_on: Option<TalentCapability>,
        fail: Option<BusinessError>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                fail_on: None,
                fail: None,
            }
        }
        fn refusing(capability: TalentCapability) -> Self {
            Self {
                fail_on: Some(capability),
                ..Self::new()
            }
        }
        fn failing(error: BusinessError) -> Self {
            Self {
                fail: Some(error),
                ..Self::new()
            }
        }
        fn note(
            &self,
            capability: TalentCapability,
            mode: TalentEnforcementMode,
            now_ms: i64,
        ) -> Result<(), BusinessError> {
            self.calls.lock().unwrap().push((capability, mode, now_ms));
            if let Some(error) = &self.fail {
                return Err(BusinessError::new(
                    error.kind,
                    error.code,
                    error.message.clone(),
                ));
            }
            if self.fail_on == Some(capability) {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED",
                    "This package does not permit the requested work.",
                ));
            }
            Ok(())
        }
    }

    impl TalentPurchaseRead for Fake {
        fn check_history<'a>(
            &'a mut self,
            _company_id: &'a str,
            capability: TalentCapability,
            mode: TalentEnforcementMode,
            now_ms: i64,
        ) -> TalentPurchaseFuture<'a, ()> {
            let result = self.note(capability, mode, now_ms);
            Box::pin(async move { result })
        }
        fn accesses<'a>(
            &'a mut self,
            _company_id: &'a str,
            capabilities: &'a [TalentCapability],
            mode: TalentEnforcementMode,
            now_ms: i64,
        ) -> TalentPurchaseFuture<'a, Vec<TalentPurchaseControl>> {
            let noted = capabilities
                .iter()
                .map(|capability| self.note(*capability, mode, now_ms))
                .collect::<Result<Vec<_>, _>>();
            let capabilities = capabilities.to_vec();
            Box::pin(async move {
                noted?;
                Ok(capabilities
                    .iter()
                    .map(|capability| control(*capability != TalentCapability::Offers))
                    .collect())
            })
        }
    }

    #[tokio::test]
    async fn disabled_mode_admits_without_touching_the_port() {
        let mut fake = Fake::refusing(TalentCapability::Positions);
        require_talent_history(
            &mut fake,
            "company",
            &TalentCapability::ALL,
            TalentEnforcementMode::Disabled,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(
            talent_purchase_controls(
                &mut fake,
                "company",
                TalentEnforcementMode::Disabled,
                NOW
            )
            .await
            .unwrap(),
            None
        );
        assert!(fake.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn enforced_mode_checks_each_capability_in_order() {
        let mut fake = Fake::new();
        require_talent_history(
            &mut fake,
            "company",
            &TalentCapability::ALL,
            TalentEnforcementMode::Enforced,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(
            *fake.calls.lock().unwrap(),
            TalentCapability::ALL
                .iter()
                .map(|capability| {
                    (*capability, TalentEnforcementMode::Enforced, NOW)
                })
                .collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn enforced_denial_propagates_and_stops_the_loop() {
        let mut fake = Fake::refusing(TalentCapability::Candidates);
        let error = require_talent_history(
            &mut fake,
            "company",
            &TalentCapability::ALL,
            TalentEnforcementMode::Enforced,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert_eq!(
            error.message,
            "This package does not permit the requested work."
        );
        // Positions was checked, candidates refused, nothing after ran.
        assert_eq!(fake.calls.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn shadow_mode_passes_the_mode_through_untouched() {
        let mut fake = Fake::new();
        require_talent_history(
            &mut fake,
            "company",
            &[TalentCapability::Offers],
            TalentEnforcementMode::Shadow,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(
            *fake.calls.lock().unwrap(),
            vec![(TalentCapability::Offers, TalentEnforcementMode::Shadow, NOW)]
        );
    }

    #[tokio::test]
    async fn empty_requirement_needs_no_check() {
        let mut fake = Fake::new();
        require_talent_history(
            &mut fake,
            "company",
            &[],
            TalentEnforcementMode::Enforced,
            NOW,
        )
        .await
        .unwrap();
        assert!(fake.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn controls_return_one_entry_per_workspace_capability() {
        let mut fake = Fake::new();
        let controls = talent_purchase_controls(
            &mut fake,
            "company",
            TalentEnforcementMode::Enforced,
            NOW,
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(
            controls,
            vec![
                control(true),
                control(true),
                control(true),
                control(false)
            ]
        );
        assert_eq!(
            fake.calls
                .lock()
                .unwrap()
                .iter()
                .map(|(capability, _, _)| *capability)
                .collect::<Vec<_>>(),
            TalentCapability::ALL.to_vec()
        );
    }

    #[tokio::test]
    async fn port_failures_propagate_from_both_use_cases() {
        let failure = source_invalid();
        let mut fake = Fake::failing(failure.clone());
        assert_eq!(
            require_talent_history(
                &mut fake,
                "company",
                &TalentCapability::ALL,
                TalentEnforcementMode::Enforced,
                NOW
            )
            .await,
            Err(failure.clone())
        );

        let mut fake = Fake::failing(failure.clone());
        assert_eq!(
            talent_purchase_controls(
                &mut fake,
                "company",
                TalentEnforcementMode::Shadow,
                NOW
            )
            .await,
            Err(failure)
        );
    }
}
