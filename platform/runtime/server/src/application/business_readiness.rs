//! Business-readiness aggregation use case.
//!
//! Mirrors the retained TypeScript `createBusinessReadinessApplication`:
//! prepare the Holding unit, require an active Company organization-manager
//! (branch/department scopes fail before any acceptance read), then read the
//! Company setup acceptance and the release status as separate signs-off.
//! Each cross-owner read is a facts-port method; composition binds the
//! operations, organization and platform-administration owners to it.
use crate::domain::business_readiness::{
    CapabilityView, ReadinessActor, SCOPE, ScenarioView, access_required, capabilities, scenarios,
    snapshot,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type ReadinessFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Company setup acceptance: lifecycle status plus the owner payload verbatim.
#[derive(Clone, Debug)]
pub struct CompanyAcceptanceFact {
    pub status: String,
    pub value: Value,
}

/// Release acceptance: effective state plus the owner payload verbatim.
#[derive(Clone, Debug)]
pub struct ReleaseAcceptanceFact {
    pub state: String,
    pub value: Value,
}

/// The aggregated owner reads. Implementations stay in their owning modules;
/// this port never accepts SQL or a caller-chosen Company.
pub trait BusinessReadinessFacts: Send + Sync {
    fn prepare<'a>(&'a self, holding_id: &'a str) -> ReadinessFuture<'a, ()>;
    fn company_authority<'a>(&'a self, actor: &'a ReadinessActor) -> ReadinessFuture<'a, bool>;
    fn company_acceptance<'a>(
        &'a self,
        actor: &'a ReadinessActor,
    ) -> ReadinessFuture<'a, CompanyAcceptanceFact>;
    fn release_acceptance<'a>(
        &'a self,
        company_id: &'a str,
    ) -> ReadinessFuture<'a, ReleaseAcceptanceFact>;
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BusinessReadiness {
    pub scope: &'static str,
    pub company_sign_off: bool,
    pub setup_sign_off: bool,
    pub release_sign_off: bool,
    pub release_acceptance: Value,
    pub company_acceptance: Value,
    pub evidence_ledger_sha256: String,
    pub capabilities: Vec<CapabilityView>,
    pub scenarios: Vec<ScenarioView>,
}

/// The Company readiness read. `companySignOff` keeps its setup-only meaning
/// for compatibility; `setupSignOff` and `releaseSignOff` stay independent.
pub async fn business_readiness(
    facts: &dyn BusinessReadinessFacts,
    actor: &ReadinessActor,
) -> Result<BusinessReadiness, BusinessError> {
    facts.prepare(&actor.holding_id).await?;
    // Short-circuit like the retained read: a branch/department actor never
    // reaches the authority or acceptance reads.
    if !actor.company_scope() || !facts.company_authority(actor).await? {
        return Err(access_required());
    }
    let company = facts.company_acceptance(actor).await?;
    let release = facts.release_acceptance(&actor.company_id).await?;
    let snap = snapshot()?;
    let accepted = company.status == "accepted";
    Ok(BusinessReadiness {
        scope: SCOPE,
        company_sign_off: accepted,
        setup_sign_off: accepted,
        release_sign_off: release.state == "passed",
        release_acceptance: release.value,
        company_acceptance: company.value,
        evidence_ledger_sha256: snap.evidence_ledger_sha256.clone(),
        capabilities: capabilities(snap),
        scenarios: scenarios(snap),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
        authority: bool,
        status: String,
        state: String,
    }

    impl Fake {
        fn new(authority: bool, status: &str, state: &str) -> Self {
            Self {
                authority,
                status: status.into(),
                state: state.into(),
                ..Self::default()
            }
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls").clone()
        }
        fn log(&self, call: String) {
            self.calls.lock().expect("calls").push(call);
        }
    }

    impl BusinessReadinessFacts for Fake {
        fn prepare<'a>(&'a self, holding_id: &'a str) -> ReadinessFuture<'a, ()> {
            Box::pin(async move {
                self.log(format!("prepare:{holding_id}"));
                Ok(())
            })
        }
        fn company_authority<'a>(&'a self, actor: &'a ReadinessActor) -> ReadinessFuture<'a, bool> {
            Box::pin(async move {
                self.log(format!("authority:{}", actor.company_id));
                Ok(self.authority)
            })
        }
        fn company_acceptance<'a>(
            &'a self,
            _actor: &'a ReadinessActor,
        ) -> ReadinessFuture<'a, CompanyAcceptanceFact> {
            Box::pin(async move {
                self.log("company".into());
                Ok(CompanyAcceptanceFact {
                    status: self.status.clone(),
                    value: json!({ "status": self.status, "reference": "company-input" }),
                })
            })
        }
        fn release_acceptance<'a>(
            &'a self,
            company_id: &'a str,
        ) -> ReadinessFuture<'a, ReleaseAcceptanceFact> {
            Box::pin(async move {
                self.log(format!("release:{company_id}"));
                Ok(ReleaseAcceptanceFact {
                    state: self.state.clone(),
                    value: json!({ "state": self.state, "reference": "release-input" }),
                })
            })
        }
    }

    fn actor() -> ReadinessActor {
        ReadinessActor {
            holding_id: "holding".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn branch_scope_fails_before_authority_or_acceptance_reads() {
        let fake = Fake::new(true, "accepted", "passed");
        let mut scoped = actor();
        scoped.branch_id = Some("branch".into());
        let err = business_readiness(&fake, &scoped)
            .await
            .expect_err("denied");
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert_eq!(err.code, "COMPANY_READINESS_ACCESS_REQUIRED");
        assert_eq!(
            err.message,
            "Use an active Company organization-management assignment to review readiness."
        );
        assert_eq!(fake.calls(), ["prepare:holding"]);
    }

    #[tokio::test]
    async fn department_scope_and_missing_authority_fail_closed() {
        let fake = Fake::new(true, "accepted", "passed");
        let mut scoped = actor();
        scoped.department_id = Some("dept".into());
        assert!(business_readiness(&fake, &scoped).await.is_err());
        assert_eq!(fake.calls(), ["prepare:holding"]);

        let fake = Fake::new(false, "accepted", "passed");
        let err = business_readiness(&fake, &actor())
            .await
            .expect_err("denied");
        assert_eq!(err.code, "COMPANY_READINESS_ACCESS_REQUIRED");
        assert_eq!(fake.calls(), ["prepare:holding", "authority:company"]);
    }

    #[tokio::test]
    async fn setup_and_release_sign_off_stay_independent() {
        let fake = Fake::new(true, "pending", "passed");
        let data = business_readiness(&fake, &actor())
            .await
            .expect("readiness");
        assert_eq!(data.scope, "workspace_simulation");
        assert!(!data.company_sign_off);
        assert!(!data.setup_sign_off);
        assert!(data.release_sign_off);
        assert_eq!(data.company_acceptance["reference"], "company-input");
        assert_eq!(data.release_acceptance["reference"], "release-input");
        assert_eq!(data.capabilities.len(), 187);
        assert_eq!(data.scenarios.len(), 21);
        assert_eq!(
            fake.calls(),
            [
                "prepare:holding",
                "authority:company",
                "company",
                "release:company"
            ]
        );
        let body = serde_json::to_value(&data).expect("json");
        assert_eq!(body["companySignOff"], false);
        assert_eq!(body["setupSignOff"], false);
        assert_eq!(body["releaseSignOff"], true);
        assert_eq!(body["scope"], "workspace_simulation");
        assert!(body["capabilities"][0]["package"].is_string());
        assert!(body["capabilities"][0]["observations"].is_array());
    }

    #[tokio::test]
    async fn accepted_setup_marks_both_setup_fields() {
        let fake = Fake::new(true, "accepted", "pending");
        let data = business_readiness(&fake, &actor())
            .await
            .expect("readiness");
        assert!(data.company_sign_off);
        assert!(data.setup_sign_off);
        assert!(!data.release_sign_off);
    }
}
