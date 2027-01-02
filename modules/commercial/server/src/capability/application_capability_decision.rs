//! Native entitlement decision application services.
//!
//! The retained TS boundary loaded Company purchase facts once, evaluated the
//! three capability purposes and either observed (shadow) or refused (enforced)
//! the result. Disabled mode has no purchase snapshot at all: it returns the
//! explicit disabled contract instead of manufacturing a hash.

use crate::application::purchases::CompanyPurchaseFacts;
use crate::domain::capability_decision::{
    CapabilityGate, DelegatedInput, DelegationGate, EffectiveCapabilityDecision,
    EffectiveCapabilityInput, capability_revision, decision_revision, delegated_decision_revision,
    effective_capability_decision, effective_capability_decision_delegated,
};
use crate::domain::packages::{
    CapabilityPurpose, CommercialCatalogue, PackageDecision, PackageDecisionCode,
    PackageEnforcementMode,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, TimestampMillis,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

pub const MAX_CAPABILITIES: usize = 256;
pub const MAX_CAPABILITY_CHARS: usize = 128;
pub const MAX_GRANTS: usize = 1024;
pub const MAX_HISTORY_RIGHTS: usize = 4096;
const MAX_SAFE: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityScope {
    pub company_id: String,
    pub capability: String,
    pub purpose: CapabilityPurpose,
}

/// A purchase-only command observation. Disabled mode deliberately has no
/// decision because the retained boundary returns before reading facts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
pub struct CapabilityCheck {
    pub mode: PackageEnforcementMode,
    pub decision: Option<PackageDecision>,
    pub allowed_by_mode: bool,
    pub revision: Option<String>,
}

/// Effective capability presentation. The two revisions are deliberately
/// separate: `source_revision` is the SHA-256 of the retained canonical
/// purchase source, while `revision` additionally binds the capability,
/// purpose and owner gates.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
pub struct CapabilityDecisionObservation {
    pub company_id: String,
    pub capability: String,
    pub purpose: CapabilityPurpose,
    pub decision: EffectiveCapabilityDecision,
    pub source_revision: String,
    pub revision: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
pub struct PurchasedAccessCodes {
    pub new_work: PackageDecisionCode,
    pub settle_existing: PackageDecisionCode,
    pub history: PackageDecisionCode,
}

/// One request-local presentation observation. Owner release, personal
/// authority and record policy must still intersect these flags.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
pub struct PurchasedAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
    pub codes: PurchasedAccessCodes,
}

/// Native entitlement port. Implementations read over the caller's existing
/// owner connection and never open another transaction or mint authority.
pub trait CapabilityDecisionPort {
    type Error: From<BusinessError> + Send;

    fn decide(
        &mut self,
        capability: &str,
        purpose: CapabilityPurpose,
        now: TimestampMillis,
        release: &CapabilityGate,
        authority: &CapabilityGate,
        record: &CapabilityGate,
    ) -> impl Future<Output = Result<CapabilityDecisionObservation, Self::Error>> + Send;

    #[allow(clippy::too_many_arguments)]
    fn decide_delegated(
        &mut self,
        actor_company_id: &CompanyId,
        capability: &str,
        purpose: CapabilityPurpose,
        mode: PackageEnforcementMode,
        now: TimestampMillis,
        release: &CapabilityGate,
        authority: &CapabilityGate,
        record: &CapabilityGate,
        delegation: &DelegationGate,
    ) -> impl Future<Output = Result<CapabilityDecisionObservation, Self::Error>> + Send;

    fn check(
        &mut self,
        capability: &str,
        purpose: CapabilityPurpose,
        mode: PackageEnforcementMode,
        now: TimestampMillis,
    ) -> impl Future<Output = Result<CapabilityCheck, Self::Error>> + Send;

    fn require(
        &mut self,
        capability: &str,
        purpose: CapabilityPurpose,
        mode: PackageEnforcementMode,
        now: TimestampMillis,
    ) -> impl Future<Output = Result<CapabilityCheck, Self::Error>> + Send;

    fn access(
        &mut self,
        capability: &str,
        mode: PackageEnforcementMode,
        now: TimestampMillis,
    ) -> impl Future<Output = Result<PurchasedAccess, Self::Error>> + Send;

    fn accesses(
        &mut self,
        capabilities: &[String],
        mode: PackageEnforcementMode,
        now: TimestampMillis,
    ) -> impl Future<Output = Result<BTreeMap<String, PurchasedAccess>, Self::Error>> + Send;
}

impl CapabilityCheck {
    pub fn decision(&self) -> Option<&PackageDecision> {
        self.decision.as_ref()
    }

    pub fn allowed_by_mode(&self) -> bool {
        self.allowed_by_mode
    }
}

pub fn validate_capability(capability: &str) -> Result<(), BusinessError> {
    if capability.is_empty() || capability.chars().count() > MAX_CAPABILITY_CHARS {
        return Err(BusinessError::invalid(
            "COMMERCIAL_CAPABILITY_REQUIRED",
            "Choose one bounded owner capability.",
        ));
    }
    Ok(())
}

/// Validate the exact facts a decision may consume. Unknown package versions
/// remain a retained denial rather than an error; malformed persisted facts are
/// an error so a caller can never treat partial data as entitlement.
pub fn validate_purchase_facts(
    company_id: &str,
    facts: &CompanyPurchaseFacts,
) -> Result<(), BusinessError> {
    if facts.grants.len() > MAX_GRANTS || facts.history.len() > MAX_HISTORY_RIGHTS {
        return Err(invalid_facts());
    }
    let mut packages = BTreeSet::new();
    for grant in &facts.grants {
        if grant.company_id != company_id
            || grant.package_id.is_empty()
            || grant.package_id.chars().count() > 200
            || !(1..=MAX_SAFE).contains(&grant.package_version)
            || !(1..=MAX_SAFE).contains(&grant.version)
            || !matches!(grant.state.as_str(), "active" | "draining" | "inactive")
            || !(0..=MAX_SAFE).contains(&grant.starts_at)
            || grant
                .ends_at
                .is_some_and(|end| end <= grant.starts_at || end > MAX_SAFE)
            || !packages.insert(grant.package_id.as_str())
        {
            return Err(invalid_facts());
        }
    }
    let mut retained = BTreeSet::new();
    for right in &facts.history {
        if right.company_id != company_id
            || right.package_id.is_empty()
            || right.package_id.chars().count() > 200
            || !(1..=MAX_SAFE).contains(&right.package_version)
            || !(1..=MAX_SAFE).contains(&right.source_grant_version)
            || right.source_event_id.is_empty()
            || right.source_event_id.chars().count() > 200
            || !(0..=MAX_SAFE).contains(&right.retained_at)
            || !retained.insert((right.package_id.as_str(), right.package_version))
        {
            return Err(invalid_facts());
        }
    }
    Ok(())
}

pub fn check_purchased_capability(
    catalogue: &CommercialCatalogue,
    facts: &CompanyPurchaseFacts,
    scope: &CapabilityScope,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<CapabilityCheck, BusinessError> {
    validate_capability(&scope.capability)?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(CapabilityCheck {
            mode,
            decision: None,
            allowed_by_mode: true,
            revision: None,
        });
    }
    validate_purchase_facts(&scope.company_id, facts)?;
    let decision = catalogue.purchased_capability(
        &facts.grants,
        &scope.company_id,
        &scope.capability,
        scope.purpose,
        now.get(),
        &facts.history,
    );
    let revision = capability_revision(&scope.company_id, &facts.grants, &facts.history, now)?;
    Ok(CapabilityCheck {
        mode,
        decision: Some(decision),
        allowed_by_mode: mode.permits(decision),
        revision: Some(revision),
    })
}

/// Enforced mode refuses with the retained package code. Shadow mode observes
/// the same code and never blocks. Disabled mode has no purchase decision.
pub fn require_purchased_capability(
    catalogue: &CommercialCatalogue,
    facts: &CompanyPurchaseFacts,
    scope: &CapabilityScope,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<CapabilityCheck, BusinessError> {
    let check = check_purchased_capability(catalogue, facts, scope, mode, now)?;
    if mode == PackageEnforcementMode::Enforced
        && let Some(decision) = check.decision.as_ref().filter(|decision| !decision.allowed)
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            decision.code.as_code(),
            "This package does not permit the requested work.",
        ));
    }
    Ok(check)
}

/// Effective decision with owner-supplied release, authority and record gates.
/// The Commercial owner never fabricates those gates.
#[allow(clippy::too_many_arguments)]
pub fn decide_effective_capability(
    catalogue: &CommercialCatalogue,
    facts: &CompanyPurchaseFacts,
    company_id: &str,
    capability: &str,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
    release: &CapabilityGate,
    authority: &CapabilityGate,
    record: &CapabilityGate,
) -> Result<CapabilityDecisionObservation, BusinessError> {
    validate_capability(capability)?;
    validate_purchase_facts(company_id, facts)?;
    let decision = effective_capability_decision(
        catalogue,
        EffectiveCapabilityInput {
            company_id,
            capability,
            purpose,
            grants: &facts.grants,
            history: &facts.history,
            now,
            release,
            authority,
            record,
        },
    );
    let source_revision = capability_revision(company_id, &facts.grants, &facts.history, now)?;
    let revision = decision_revision(&source_revision, capability, purpose, &decision)?;
    Ok(CapabilityDecisionObservation {
        company_id: company_id.to_owned(),
        capability: capability.to_owned(),
        purpose,
        decision,
        source_revision,
        revision,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn decide_delegated_capability(
    catalogue: &CommercialCatalogue,
    facts: &CompanyPurchaseFacts,
    actor_company_id: &CompanyId,
    actor_facts: &CompanyPurchaseFacts,
    company_id: &str,
    capability: &str,
    purpose: CapabilityPurpose,
    _mode: PackageEnforcementMode,
    now: TimestampMillis,
    release: &CapabilityGate,
    authority: &CapabilityGate,
    record: &CapabilityGate,
    delegation: &DelegationGate,
) -> Result<CapabilityDecisionObservation, BusinessError> {
    validate_capability(capability)?;
    if company_id.is_empty() || actor_company_id.as_str().is_empty() {
        return Err(BusinessError::invalid(
            "COMMERCIAL_COMPANY_REQUIRED",
            "Choose the company for this decision.",
        ));
    }
    validate_purchase_facts(company_id, facts)?;
    if actor_company_id.as_str() != company_id {
        validate_purchase_facts(actor_company_id.as_str(), actor_facts)?;
    }
    let decision = effective_capability_decision_delegated(
        catalogue,
        DelegatedInput {
            base: EffectiveCapabilityInput {
                company_id,
                capability,
                purpose,
                grants: &facts.grants,
                history: &facts.history,
                now,
                release,
                authority,
                record,
            },
            actor_company_id,
            actor_grants: &actor_facts.grants,
            actor_history: &actor_facts.history,
            delegation,
        },
    );
    let source_revision = capability_revision(company_id, &facts.grants, &facts.history, now)?;
    let revision = if actor_company_id.as_str() == company_id {
        decision_revision(&source_revision, capability, purpose, &decision)?
    } else {
        delegated_decision_revision(
            &source_revision,
            capability,
            purpose,
            &decision,
            actor_company_id,
            delegation,
        )?
    };
    Ok(CapabilityDecisionObservation {
        company_id: company_id.to_owned(),
        capability: capability.to_owned(),
        purpose,
        decision,
        source_revision,
        revision,
    })
}

pub fn purchased_access(
    catalogue: &CommercialCatalogue,
    facts: &CompanyPurchaseFacts,
    company_id: &str,
    capability: &str,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<PurchasedAccess, BusinessError> {
    validate_capability(capability)?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(disabled_access());
    }
    validate_purchase_facts(company_id, facts)?;
    let revision = capability_revision(company_id, &facts.grants, &facts.history, now)?;
    let decision = |purpose| {
        catalogue.purchased_capability(
            &facts.grants,
            company_id,
            capability,
            purpose,
            now.get(),
            &facts.history,
        )
    };
    let new_work = decision(CapabilityPurpose::NewWork);
    let settle_existing = decision(CapabilityPurpose::SettleExisting);
    let history = decision(CapabilityPurpose::History);
    let allowed =
        |decision: PackageDecision| mode == PackageEnforcementMode::Shadow || decision.allowed;
    Ok(PurchasedAccess {
        new_work: allowed(new_work),
        settle_existing: allowed(settle_existing),
        history: allowed(history),
        revision,
        codes: PurchasedAccessCodes {
            new_work: new_work.code,
            settle_existing: settle_existing.code,
            history: history.code,
        },
    })
}

/// Related owner controls share one Company purchase/history snapshot.
pub fn purchased_accesses(
    catalogue: &CommercialCatalogue,
    facts: &CompanyPurchaseFacts,
    company_id: &str,
    capabilities: &[String],
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<BTreeMap<String, PurchasedAccess>, BusinessError> {
    if capabilities.is_empty() || capabilities.len() > MAX_CAPABILITIES {
        return Err(BusinessError::invalid(
            "COMMERCIAL_CAPABILITIES_REQUIRED",
            "Choose a bounded set of owner capabilities.",
        ));
    }
    let unique = capabilities.iter().collect::<BTreeSet<_>>();
    for capability in &unique {
        validate_capability(capability)?;
    }
    if mode == PackageEnforcementMode::Disabled {
        return Ok(unique
            .into_iter()
            .map(|capability| (capability.clone(), disabled_access()))
            .collect());
    }
    validate_purchase_facts(company_id, facts)?;
    let revision = capability_revision(company_id, &facts.grants, &facts.history, now)?;
    Ok(unique
        .into_iter()
        .map(|capability| {
            let decisions = [
                CapabilityPurpose::NewWork,
                CapabilityPurpose::SettleExisting,
                CapabilityPurpose::History,
            ]
            .map(|purpose| {
                catalogue.purchased_capability(
                    &facts.grants,
                    company_id,
                    capability,
                    purpose,
                    now.get(),
                    &facts.history,
                )
            });
            let allowed =
                |index: usize| mode == PackageEnforcementMode::Shadow || decisions[index].allowed;
            (
                capability.clone(),
                PurchasedAccess {
                    new_work: allowed(0),
                    settle_existing: allowed(1),
                    history: allowed(2),
                    revision: revision.clone(),
                    codes: PurchasedAccessCodes {
                        new_work: decisions[0].code,
                        settle_existing: decisions[1].code,
                        history: decisions[2].code,
                    },
                },
            )
        })
        .collect())
}

/// The retained Disabled contract. It is an explicit bypass, never a
/// fabricated purchase decision or hash.
fn disabled_access() -> PurchasedAccess {
    PurchasedAccess {
        new_work: true,
        settle_existing: true,
        history: true,
        revision: "disabled".to_owned(),
        codes: PurchasedAccessCodes {
            new_work: PackageDecisionCode::Granted,
            settle_existing: PackageDecisionCode::Granted,
            history: PackageDecisionCode::Granted,
        },
    }
}

fn invalid_facts() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCIAL_PURCHASE_FACTS_INVALID",
        "The current Commercial purchase facts are invalid.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_bound_counts_unicode_scalars() {
        assert!(validate_capability(&"ก".repeat(128)).is_ok());
        assert!(validate_capability(&"😀".repeat(128)).is_ok());
        assert!(validate_capability(&"ก".repeat(129)).is_err());
    }

    #[test]
    fn invalid_purchase_facts_are_unavailable() {
        let facts = CompanyPurchaseFacts {
            grants: vec![crate::domain::packages::CompanyPackageGrant {
                company_id: "company-2".into(),
                package_id: "legal".into(),
                package_version: 1,
                state: "active".into(),
                starts_at: 0,
                ends_at: None,
                version: 1,
                reason: "r".into(),
                evidence: "e".into(),
            }],
            history: Vec::new(),
        };
        let error = validate_purchase_facts("company-1", &facts).unwrap_err();
        assert_eq!(error.code, "COMMERCIAL_PURCHASE_FACTS_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn purchase_fact_id_bounds_count_unicode_scalars() {
        let grant = crate::domain::packages::CompanyPackageGrant {
            company_id: "company-1".into(),
            package_id: "ก".repeat(200),
            package_version: 1,
            state: "active".into(),
            starts_at: 0,
            ends_at: None,
            version: 1,
            reason: "r".into(),
            evidence: "e".into(),
        };
        let facts = CompanyPurchaseFacts {
            grants: vec![grant.clone()],
            history: Vec::new(),
        };
        assert!(validate_purchase_facts("company-1", &facts).is_ok());
        let mut over = grant;
        over.package_id = "ก".repeat(201);
        let facts = CompanyPurchaseFacts {
            grants: vec![over],
            history: Vec::new(),
        };
        assert!(validate_purchase_facts("company-1", &facts).is_err());
    }

    fn grant_for(company_id: &str) -> crate::domain::packages::CompanyPackageGrant {
        crate::domain::packages::CompanyPackageGrant {
            company_id: company_id.into(),
            package_id: "legal".into(),
            package_version: 1,
            state: "active".into(),
            starts_at: 0,
            ends_at: None,
            version: 1,
            reason: "r".into(),
            evidence: "e".into(),
        }
    }

    fn ready_gate(revision: &str) -> CapabilityGate {
        CapabilityGate {
            allowed: true,
            revision: revision.into(),
        }
    }

    fn company(id: &str) -> CompanyId {
        CompanyId::new(id).unwrap()
    }

    fn verified(actor: &str, target: &str) -> DelegationGate {
        DelegationGate::verified(company(actor), target, "delegation-1".into()).unwrap()
    }

    #[test]
    fn delegated_cross_company_requires_gate_and_actor_entitlement() {
        let catalogue = crate::adapters::package_catalogue::current_package_catalogue().unwrap();
        let target = CompanyPurchaseFacts {
            grants: vec![grant_for("company-b")],
            history: Vec::new(),
        };
        let actor_entitled = CompanyPurchaseFacts {
            grants: vec![grant_for("company-a")],
            history: Vec::new(),
        };
        let actor_empty = CompanyPurchaseFacts {
            grants: Vec::new(),
            history: Vec::new(),
        };
        let release = ready_gate("release-1");
        let authority = ready_gate("authority-1");
        let record = ready_gate("record-1");
        let delegation = verified("company-a", "company-b");
        let withheld = DelegationGate::withheld(company("company-a"), "company-b");
        assert!(
            DelegationGate::verified(company("company-a"), "company-b", String::new()).is_none()
        );
        assert!(
            DelegationGate::verified(company("company-b"), "company-b", "delegation-1".into())
                .is_none()
        );
        assert!(DelegationGate::verified(company("company-a"), "company-b", " ".into()).is_none());
        assert!(
            DelegationGate::verified(company("company-a"), "", "delegation-1".into()).is_none()
        );
        assert!(
            DelegationGate::verified(company("company-a"), " ", "delegation-1".into()).is_none()
        );
        assert_eq!(delegation.actor_company_id().as_str(), "company-a");
        assert_eq!(delegation.target_company_id(), "company-b");
        assert_eq!(delegation.revision(), "delegation-1");
        assert!(withheld.revision().is_empty());
        assert_eq!(withheld.target_company_id(), "company-b");
        let decide = |actor_company_id: &CompanyId,
                      actor_facts: &CompanyPurchaseFacts,
                      delegation: &DelegationGate,
                      authority: &CapabilityGate,
                      facts: &CompanyPurchaseFacts| {
            decide_delegated_capability(
                &catalogue,
                facts,
                actor_company_id,
                actor_facts,
                "company-b",
                "legal.contracts",
                CapabilityPurpose::NewWork,
                PackageEnforcementMode::Enforced,
                TimestampMillis::new(1000),
                &release,
                authority,
                &record,
                delegation,
            )
            .unwrap()
        };

        let same_company =
            decide(&company("company-b"), &actor_empty, &withheld, &authority, &target);
        let plain = decide_effective_capability(
            &catalogue,
            &target,
            "company-b",
            "legal.contracts",
            CapabilityPurpose::NewWork,
            TimestampMillis::new(1000),
            &release,
            &authority,
            &record,
        )
        .unwrap();
        assert!(same_company.decision.allowed);
        assert_eq!(same_company.decision.code.as_code(), "GRANTED");
        assert_eq!(same_company.revision, plain.revision);
        assert_eq!(same_company.source_revision, plain.source_revision);

        let denied =
            decide(&company("company-a"), &actor_entitled, &withheld, &authority, &target);
        assert!(!denied.decision.allowed);
        assert_eq!(denied.decision.code.as_code(), "DELEGATION_REQUIRED");

        let mismatched = verified("company-a", "company-c");
        let denied = decide(
            &company("company-a"),
            &actor_entitled,
            &mismatched,
            &authority,
            &target,
        );
        assert!(!denied.decision.allowed);
        assert_eq!(denied.decision.code.as_code(), "DELEGATION_REQUIRED");

        let denied =
            decide(&company("company-a"), &actor_empty, &delegation, &authority, &target);
        assert!(!denied.decision.allowed);
        assert_eq!(denied.decision.code.as_code(), "PACKAGE_REQUIRED");

        let granted = decide(
            &company("company-a"),
            &actor_entitled,
            &delegation,
            &authority,
            &target,
        );
        assert!(granted.decision.allowed);
        assert_eq!(granted.decision.code.as_code(), "GRANTED");
        assert_ne!(granted.revision, plain.revision);

        let no_authority = CapabilityGate {
            allowed: false,
            revision: "authority-1".into(),
        };
        let denied = decide(
            &company("company-a"),
            &actor_entitled,
            &delegation,
            &no_authority,
            &target,
        );
        assert!(!denied.decision.allowed);
        assert_eq!(denied.decision.code.as_code(), "AUTHORITY_REQUIRED");

        let empty_target = CompanyPurchaseFacts {
            grants: Vec::new(),
            history: Vec::new(),
        };
        let denied = decide(
            &company("company-a"),
            &actor_empty,
            &withheld,
            &authority,
            &empty_target,
        );
        assert!(!denied.decision.allowed);
        assert_eq!(denied.decision.code.as_code(), "DELEGATION_REQUIRED");

        let denied = decide(
            &company("company-a"),
            &actor_entitled,
            &delegation,
            &authority,
            &empty_target,
        );
        assert!(!denied.decision.allowed);
        assert_eq!(denied.decision.code.as_code(), "PACKAGE_REQUIRED");

        let foreign_actor = CompanyPurchaseFacts {
            grants: vec![grant_for("company-z")],
            history: Vec::new(),
        };
        let error = decide_delegated_capability(
            &catalogue,
            &target,
            &company("company-a"),
            &foreign_actor,
            "company-b",
            "legal.contracts",
            CapabilityPurpose::NewWork,
            PackageEnforcementMode::Enforced,
            TimestampMillis::new(1000),
            &release,
            &authority,
            &record,
            &delegation,
        )
        .unwrap_err();
        assert_eq!(error.code, "COMMERCIAL_PURCHASE_FACTS_INVALID");

        let error = decide_delegated_capability(
            &catalogue,
            &target,
            &company("company-a"),
            &actor_entitled,
            "",
            "legal.contracts",
            CapabilityPurpose::NewWork,
            PackageEnforcementMode::Enforced,
            TimestampMillis::new(1000),
            &release,
            &authority,
            &record,
            &delegation,
        )
        .unwrap_err();
        assert_eq!(error.code, "COMMERCIAL_COMPANY_REQUIRED");

        let error = decide_delegated_capability(
            &catalogue,
            &foreign_actor,
            &company("company-a"),
            &foreign_actor,
            "company-b",
            "legal.contracts",
            CapabilityPurpose::NewWork,
            PackageEnforcementMode::Disabled,
            TimestampMillis::new(1000),
            &release,
            &authority,
            &record,
            &delegation,
        )
        .unwrap_err();
        assert_eq!(error.code, "COMMERCIAL_PURCHASE_FACTS_INVALID");
    }

    #[test]
    fn rollout_modes_never_widen_delegated_decision() {
        let catalogue = crate::adapters::package_catalogue::current_package_catalogue().unwrap();
        let target = CompanyPurchaseFacts {
            grants: vec![grant_for("company-b")],
            history: Vec::new(),
        };
        let entitled = CompanyPurchaseFacts {
            grants: vec![grant_for("company-a")],
            history: Vec::new(),
        };
        let empty = CompanyPurchaseFacts {
            grants: Vec::new(),
            history: Vec::new(),
        };
        let release = ready_gate("release-1");
        let authority = ready_gate("authority-1");
        let record = ready_gate("record-1");
        let delegation = verified("company-a", "company-b");
        let withheld = DelegationGate::withheld(company("company-a"), "company-b");
        let decide = |mode: PackageEnforcementMode,
                      actor: &CompanyId,
                      actor_facts: &CompanyPurchaseFacts,
                      gate: &DelegationGate,
                      release: &CapabilityGate,
                      authority: &CapabilityGate|
         -> CapabilityDecisionObservation {
            decide_delegated_capability(
                &catalogue,
                &target,
                actor,
                actor_facts,
                "company-b",
                "legal.contracts",
                CapabilityPurpose::NewWork,
                mode,
                TimestampMillis::new(1000),
                release,
                authority,
                &record,
                gate,
            )
            .unwrap()
        };
        let modes = [
            PackageEnforcementMode::Disabled,
            PackageEnforcementMode::Shadow,
            PackageEnforcementMode::Enforced,
        ];
        for mode in modes {
            let refused = decide(
                mode,
                &company("company-a"),
                &entitled,
                &withheld,
                &release,
                &authority,
            );
            assert!(!refused.decision.allowed);
            assert_eq!(refused.decision.code.as_code(), "DELEGATION_REQUIRED");
            let refused = decide(
                mode,
                &company("company-a"),
                &empty,
                &delegation,
                &release,
                &authority,
            );
            assert!(!refused.decision.allowed);
            assert_eq!(refused.decision.code.as_code(), "PACKAGE_REQUIRED");
            let no_authority = CapabilityGate {
                allowed: false,
                revision: "authority-1".into(),
            };
            let refused = decide(
                mode,
                &company("company-a"),
                &entitled,
                &delegation,
                &release,
                &no_authority,
            );
            assert!(!refused.decision.allowed);
            assert_eq!(refused.decision.code.as_code(), "AUTHORITY_REQUIRED");
            let no_release = CapabilityGate {
                allowed: true,
                revision: String::new(),
            };
            let refused = decide(
                mode,
                &company("company-a"),
                &entitled,
                &delegation,
                &no_release,
                &authority,
            );
            assert!(!refused.decision.allowed);
            assert_eq!(refused.decision.code.as_code(), "RELEASE_NOT_READY");
            let granted = decide(
                mode,
                &company("company-a"),
                &entitled,
                &delegation,
                &release,
                &authority,
            );
            assert!(granted.decision.allowed);
            assert_eq!(granted.decision.code.as_code(), "GRANTED");
            assert_ne!(granted.revision, "disabled");
            assert_ne!(granted.source_revision, "disabled");
        }
        let granted = modes.map(|mode| {
            decide(
                mode,
                &company("company-a"),
                &entitled,
                &delegation,
                &release,
                &authority,
            )
        });
        assert_eq!(granted[0], granted[1]);
        assert_eq!(granted[1], granted[2]);
        let same = decide(
            PackageEnforcementMode::Disabled,
            &company("company-b"),
            &empty,
            &withheld,
            &release,
            &authority,
        );
        assert!(same.decision.allowed);
        assert_eq!(same.decision.code.as_code(), "GRANTED");
        let error = decide_delegated_capability(
            &catalogue,
            &target,
            &company("company-a"),
            &entitled,
            "",
            "legal.contracts",
            CapabilityPurpose::NewWork,
            PackageEnforcementMode::Disabled,
            TimestampMillis::new(1000),
            &release,
            &authority,
            &record,
            &delegation,
        )
        .unwrap_err();
        assert_eq!(error.code, "COMMERCIAL_COMPANY_REQUIRED");
    }
}
