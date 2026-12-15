//! Retained leave-administration gate (Option A + A2, spec r13r29 §4):
//! TS execution order is purchase-outside, authority-inside —
//! `withWorkforcePurchasedRead` (`people.workforce`/`history` capability,
//! then current People authority) wraps the application read whose first
//! gate is `leave.policy.manage` company authority. Error precedence when
//! several legs fail: package code, then `PEOPLE_ACCESS_CHANGED`, then
//! `COMPANY_AUTHORITY_REQUIRED`.
//!
//! Composition supplies the two cross-owner ports and mounts
//! [`gated_administration`] behind `LeaveAdministrationPort` (the mount
//! flip itself is the lead's composition step); [`PgPurchase`] is the
//! owner-local A2 implementation of the purchase legs over
//! already-public Commercial facts. No new owner fact is needed.

use crate::domain::leave_gate::{
    GateActor, WORKFORCE_CAPABILITY, access_changed, authority_required, plan, unavailable,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::people_purchase_controls::{
    SQL_PEOPLE_CURRENT_ALLOWED_PG, people_enforcement_mode,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use serde_json::Value;
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

pub type GateFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Legs 1–2 as one unit (TS `withWorkforcePurchasedRead`): the
/// `people.workforce`/`history` capability require, then the
/// role-bound current-authority read. Only called when enforcement is
/// not `disabled`; shadow observes without denying on leg 1.
pub trait PurchasePort: Send + Sync {
    fn require_history(&self, actor: &GateActor) -> GateFuture<'_, ()>;
}

/// Leg 3 (operations-owned): `leave.policy.manage` company authority for
/// one assignment. Composition binds
/// `PgPeopleCorePorts::require_company_authority_at(..,
/// AuthorityRoles::Permission(LEAVE_POLICY_PERMISSION), now)`; a missing
/// assignment never reaches this port (see [`gated_administration`]).
pub trait AuthorityPort: Send + Sync {
    fn require_leave_policy(&self, assignment_id: &str, company_id: &str) -> GateFuture<'_, ()>;
}

/// Leg 4: the ungated retained read (`PgLeaveAdministration`).
pub trait InnerPort: Send + Sync {
    fn administration(&self, actor: &GateActor) -> GateFuture<'_, Value>;
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

/// Run legs 1–4 in TS order and return the inner read unchanged.
///
/// - `disabled` (`plan`): the purchase port is not called at all; the
///   authority leg still runs and still denies a missing assignment.
/// - Enforced workforce denial and a current-authority miss throw from
///   leg 1/2 before the authority port or the inner read run.
/// - `assignment_id: None` short-circuits to
///   `authority_required()` without calling the authority port.
pub async fn gated_administration(
    mode: PackageEnforcementMode,
    actor: &GateActor,
    purchase: &dyn PurchasePort,
    authority: &dyn AuthorityPort,
    inner: &dyn InnerPort,
) -> Result<Value, BusinessError> {
    let plan = plan(mode == PackageEnforcementMode::Disabled);
    if plan.purchase {
        purchase.require_history(actor).await?;
    }
    if plan.authority {
        let Some(assignment_id) = actor.assignment_id.as_deref() else {
            return Err(authority_required());
        };
        authority
            .require_leave_policy(assignment_id, &actor.company_id)
            .await?;
    }
    inner.administration(actor).await
}

/// Owner-local A2 purchase legs over one acquired holding connection
/// (TS single `database` handle; no transaction is opened — both
/// readers are observation-only). The catalogue is hoisted per holding
/// at the mount as `Arc<CommercialCatalogue>`; the enforcement mode is
/// resolved per call exactly as composition resolves it for the
/// summary router (`people_enforcement_mode`).
pub struct PgPurchase {
    pool: DatabasePool,
    catalogue: Arc<CommercialCatalogue>,
}

impl PgPurchase {
    pub fn new(pool: DatabasePool, catalogue: Arc<CommercialCatalogue>) -> Self {
        Self { pool, catalogue }
    }
}

impl PurchasePort for PgPurchase {
    fn require_history(&self, actor: &GateActor) -> GateFuture<'_, ()> {
        let actor = actor.clone();
        let pool = self.pool.clone();
        let catalogue = self.catalogue.clone();
        Box::pin(async move {
            let mode = people_enforcement_mode()?;
            if mode == PackageEnforcementMode::Disabled {
                return Ok(());
            }
            let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
            // Leg 1: `people.workforce` at purpose `history`. Enforced
            // denial is the byte-exact 403 package code; shadow never
            // blocks; business errors pass through.
            let company = CompanyId::new(actor.company_id.as_str()).map_err(|_| unavailable())?;
            PgCapabilityDecisionReader::new(company, &mut *connection, &catalogue)
                .require(
                    WORKFORCE_CAPABILITY,
                    CapabilityPurpose::History,
                    mode,
                    TimestampMillis::new(now_ms()),
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })?;
            // Leg 2: current People authority, role-bound (commercial
            // `$n` renumbering of the TS native plan; binds assignment,
            // user, role, company, branch, department). Guard writes
            // are read-equivalent-skipped, as on the purchase-controls
            // read path.
            let allowed: bool = sqlx::query_scalar(SQL_PEOPLE_CURRENT_ALLOWED_PG)
                .bind(actor.assignment_id.as_deref())
                .bind(&actor.user_id)
                .bind(actor.role.as_deref())
                .bind(&actor.company_id)
                .bind(actor.branch_id.as_deref())
                .bind(actor.department_id.as_deref())
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?
                .unwrap_or(false);
            if !allowed {
                return Err(access_changed());
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        calls: Mutex<Vec<&'static str>>,
    }

    impl Recorder {
        fn log(&self, call: &'static str) {
            self.calls.lock().expect("log").push(call);
        }
        fn calls(&self) -> Vec<&'static str> {
            self.calls.lock().expect("log").clone()
        }
    }

    struct FakePurchase {
        log: Arc<Recorder>,
        result: Result<(), BusinessError>,
    }
    impl PurchasePort for FakePurchase {
        fn require_history(&self, _actor: &GateActor) -> GateFuture<'_, ()> {
            self.log.log("purchase");
            let result = self.result.clone().map_err(|e| e);
            Box::pin(async move { result })
        }
    }

    struct FakeAuthority {
        log: Arc<Recorder>,
        result: Result<(), BusinessError>,
        seen: Arc<Mutex<Vec<(String, String)>>>,
    }
    impl AuthorityPort for FakeAuthority {
        fn require_leave_policy(
            &self,
            assignment_id: &str,
            company_id: &str,
        ) -> GateFuture<'_, ()> {
            self.log.log("authority");
            self.seen
                .lock()
                .expect("seen")
                .push((assignment_id.to_owned(), company_id.to_owned()));
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    struct FakeInner {
        log: Arc<Recorder>,
        result: Result<Value, BusinessError>,
    }
    impl InnerPort for FakeInner {
        fn administration(&self, _actor: &GateActor) -> GateFuture<'_, Value> {
            self.log.log("inner");
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    fn actor() -> GateActor {
        GateActor {
            assignment_id: Some("asg-1".into()),
            user_id: "user-1".into(),
            role: Some("hr-admin".into()),
            company_id: "co-1".into(),
            branch_id: None,
            department_id: None,
        }
    }

    fn forbidden(code: &'static str) -> BusinessError {
        BusinessError::new(FailureKind::Forbidden, code, "test.")
    }

    struct Fakes {
        log: Arc<Recorder>,
        purchase: FakePurchase,
        authority: FakeAuthority,
        inner: FakeInner,
        seen: Arc<Mutex<Vec<(String, String)>>>,
    }

    fn fakes(
        purchase_result: Result<(), BusinessError>,
        authority_result: Result<(), BusinessError>,
        inner_result: Result<Value, BusinessError>,
    ) -> Fakes {
        let log = Arc::new(Recorder::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        Fakes {
            purchase: FakePurchase {
                log: log.clone(),
                result: purchase_result,
            },
            authority: FakeAuthority {
                log: log.clone(),
                result: authority_result,
                seen: seen.clone(),
            },
            inner: FakeInner {
                log: log.clone(),
                result: inner_result,
            },
            log,
            seen,
        }
    }

    #[tokio::test]
    async fn people_leave_gate_disabled_skips_purchase_but_runs_authority_and_inner() {
        let f = fakes(Ok(()), Ok(()), Ok(json!({"ok": true})));
        let out = gated_administration(
            PackageEnforcementMode::Disabled,
            &actor(),
            &f.purchase,
            &f.authority,
            &f.inner,
        )
        .await
        .expect("disabled passes");
        assert_eq!(out, json!({"ok": true}));
        assert_eq!(f.log.calls(), ["authority", "inner"]);
        assert_eq!(
            *f.seen.lock().expect("seen"),
            [("asg-1".to_owned(), "co-1".to_owned())]
        );
    }

    #[tokio::test]
    async fn people_leave_gate_enforced_happy_path_runs_legs_in_ts_order() {
        let f = fakes(Ok(()), Ok(()), Ok(json!({"types": []})));
        let out = gated_administration(
            PackageEnforcementMode::Enforced,
            &actor(),
            &f.purchase,
            &f.authority,
            &f.inner,
        )
        .await
        .expect("enforced passes");
        assert_eq!(out, json!({"types": []}));
        assert_eq!(f.log.calls(), ["purchase", "authority", "inner"]);
    }

    #[tokio::test]
    async fn people_leave_gate_package_denial_skips_authority_and_inner() {
        let f = fakes(Err(forbidden("TEST_PACKAGE_DENIED")), Ok(()), Ok(json!({})));
        let error = gated_administration(
            PackageEnforcementMode::Enforced,
            &actor(),
            &f.purchase,
            &f.authority,
            &f.inner,
        )
        .await
        .expect_err("denied");
        assert_eq!(error.code, "TEST_PACKAGE_DENIED");
        assert_eq!(f.log.calls(), ["purchase"]);
    }

    #[tokio::test]
    async fn people_leave_gate_access_changed_skips_authority_and_inner() {
        let f = fakes(Err(access_changed()), Ok(()), Ok(json!({})));
        let error = gated_administration(
            PackageEnforcementMode::Shadow,
            &actor(),
            &f.purchase,
            &f.authority,
            &f.inner,
        )
        .await
        .expect_err("access changed");
        assert_eq!(error.code, "PEOPLE_ACCESS_CHANGED");
        assert_eq!(f.log.calls(), ["purchase"]);
    }

    #[tokio::test]
    async fn people_leave_gate_missing_assignment_denies_without_authority_call() {
        let f = fakes(Ok(()), Ok(()), Ok(json!({})));
        let mut actor = actor();
        actor.assignment_id = None;
        let error = gated_administration(
            PackageEnforcementMode::Enforced,
            &actor,
            &f.purchase,
            &f.authority,
            &f.inner,
        )
        .await
        .expect_err("denied");
        assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(f.log.calls(), ["purchase"]);
        assert!(f.seen.lock().expect("seen").is_empty());
    }

    #[tokio::test]
    async fn people_leave_gate_disabled_still_denies_missing_assignment() {
        let f = fakes(Ok(()), Ok(()), Ok(json!({})));
        let mut actor = actor();
        actor.assignment_id = None;
        let error = gated_administration(
            PackageEnforcementMode::Disabled,
            &actor,
            &f.purchase,
            &f.authority,
            &f.inner,
        )
        .await
        .expect_err("denied");
        assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
        assert!(f.log.calls().is_empty());
    }

    #[tokio::test]
    async fn people_leave_gate_authority_denial_skips_inner() {
        let f = fakes(Ok(()), Err(authority_required()), Ok(json!({})));
        let error = gated_administration(
            PackageEnforcementMode::Enforced,
            &actor(),
            &f.purchase,
            &f.authority,
            &f.inner,
        )
        .await
        .expect_err("denied");
        assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
        assert_eq!(f.log.calls(), ["purchase", "authority"]);
    }

    #[tokio::test]
    async fn people_leave_gate_inner_error_propagates() {
        let f = fakes(
            Ok(()),
            Ok(()),
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PEOPLE_PAYROLL_R3_CORE_READ_UNAVAILABLE",
                "The native People core service is unavailable.",
            )),
        );
        let error = gated_administration(
            PackageEnforcementMode::Enforced,
            &actor(),
            &f.purchase,
            &f.authority,
            &f.inner,
        )
        .await
        .expect_err("inner fails");
        assert_eq!(error.code, "PEOPLE_PAYROLL_R3_CORE_READ_UNAVAILABLE");
        assert_eq!(f.log.calls(), ["purchase", "authority", "inner"]);
    }
}
