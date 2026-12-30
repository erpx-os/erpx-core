//! Billing `revise-plan` use case: validate, replay-or-lock the latest
//! plan revision, insert the next revision effective next month, then the
//! shared version bump, audit and receipt in the caller's serializable
//! Control transaction. Never calls Stripe.
use crate::application::admin_command::{
    BillingAdminCommandRepository, FinishFacts, finish, prelude,
};
use crate::domain::actor::BillingActor;
use crate::domain::command::{CommandReceipt, js_trim};
use crate::domain::forecast_read::billing_month;
use crate::domain::target_pricing::month_bounds;
use crate::plans::model::{RevisePlan, plan_version_conflict};
use erpx_platform_shared_server::public::{HoldingId, TimestampMillis};

#[derive(Clone, Debug)]
pub struct LatestPlanRevision {
    pub revision: i64,
    pub name: String,
}

pub async fn execute_revise_plan<R: BillingAdminCommandRepository>(
    actor: &BillingActor,
    target: &HoldingId,
    command: &RevisePlan,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<CommandReceipt, R::Error> {
    actor.require_cost_command(target, now)?;
    let validated = command.validate()?;
    let mut request_hash = String::new();
    if let Some(receipt) = prelude(
        repository,
        command.key.as_str(),
        &command.identity(actor, target),
        target,
        command.expected_version,
        &mut request_hash,
    )
    .await?
    {
        return Ok(receipt);
    }
    repository.lock_plan_revision().await?;
    let old = repository
        .latest_plan_revision(&validated.plan_id)
        .await?
        .ok_or_else(plan_version_conflict)?;
    if old.revision != validated.plan_revision {
        return Err(plan_version_conflict().into());
    }
    let effective_month = billing_month(month_bounds(&billing_month(now.get())?)?.1)?;
    if !repository
        .insert_plan_revision(
            &validated.plan_id,
            old.revision + 1,
            &old.name,
            validated.support_satang,
            &effective_month,
            now,
        )
        .await?
    {
        return Err(plan_version_conflict().into());
    }
    finish(
        repository,
        FinishFacts {
            actor,
            target,
            key: command.key.as_str(),
            expected_version: command.expected_version,
            action: "revise-plan",
            reason: js_trim(&command.reason),
            details: &command.details(),
            request_hash: &request_hash,
            now,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    #[test]
    fn version_conflict_keeps_its_conflict_contract() {
        let conflict = plan_version_conflict();
        assert_eq!(conflict.code, "PLAN_VERSION_CONFLICT");
        assert_eq!(conflict.kind, FailureKind::Conflict);
    }

    use crate::application::BillingFuture;
    use crate::application::admin_command::PriceAssign;
    use crate::application::cost::{AccountSnapshot, AuditEntry, ReceiptSnapshot};
    use erpx_platform_shared_server::public::{AssignmentId, BusinessError, CommandKey, UserId};

    struct FakeRepo {
        latest: Option<LatestPlanRevision>,
        inserted: bool,
    }

    impl BillingAdminCommandRepository for FakeRepo {
        type Error = BusinessError;

        fn digest<'a>(&'a mut self, _value: &'a str) -> BillingFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok("0".repeat(64)) })
        }
        fn lock_holding<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }
        fn lock_command<'a>(&'a mut self, _key: &'a str) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }
        fn lock_plan_revision<'a>(&'a mut self) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }
        fn receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn holding_exists<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn account_for_update<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, Option<AccountSnapshot>, Self::Error> {
            Box::pin(async move { Ok(Some(AccountSnapshot { version: 0 })) })
        }
        fn latest_plan_revision<'a>(
            &'a mut self,
            _plan_id: &'a str,
        ) -> BillingFuture<'a, Option<LatestPlanRevision>, Self::Error> {
            Box::pin(async move { Ok(self.latest.clone()) })
        }
        fn insert_plan_revision<'a>(
            &'a mut self,
            _plan_id: &'a str,
            _revision: i64,
            _name: &'a str,
            _support_satang: i64,
            _effective_month: &'a str,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.inserted = true;
                Ok(true)
            })
        }
        fn selected_target_price<'a>(
            &'a mut self,
            _price_id: &'a str,
            _month: &'a str,
        ) -> BillingFuture<'a, Option<String>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn current_target_price<'a>(
            &'a mut self,
            _month: &'a str,
        ) -> BillingFuture<'a, Option<String>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn sandbox_holding<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(false) })
        }
        fn approved_rollout<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            _month: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(false) })
        }
        fn assign_target_price<'a>(
            &'a mut self,
            _assign: PriceAssign<'a>,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(false) })
        }
        fn increment_account_version<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            _expected_version: i64,
        ) -> BillingFuture<'a, Option<i64>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn insert_audit<'a>(
            &'a mut self,
            _entry: &'a AuditEntry<'a>,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(false) })
        }
        fn insert_receipt<'a>(
            &'a mut self,
            _key: &'a str,
            _digest: &'a str,
            _result_json: &'a str,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(false) })
        }
        fn serialized_receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    #[test]
    fn stale_or_missing_latest_revision_conflicts_without_insert() {
        let actor = BillingActor {
            user_id: UserId::new("u001").unwrap(),
            assignment_id: AssignmentId::new("a001").unwrap(),
            holding_id: Some(HoldingId::new("h001").unwrap()),
            platform: true,
            role: "platform_admin".into(),
            expires_at: None,
        };
        let command = RevisePlan {
            key: CommandKey::new("billing:revise-plan:1").unwrap(),
            expected_version: 0,
            reason: "Revised support price".into(),
            plan_id: Some("standard".into()),
            support_satang: Some(1_000),
            plan_revision: Some(1),
        };
        let target = HoldingId::new("h001").unwrap();
        let now = TimestampMillis::new(1_791_216_000_000);
        for latest in [
            Some(LatestPlanRevision {
                revision: 2,
                name: "Standard".into(),
            }),
            None,
        ] {
            let mut repo = FakeRepo {
                latest,
                inserted: false,
            };
            let result = block_on(execute_revise_plan(
                &actor, &target, &command, &mut repo, now,
            ));
            let err = result.err().expect("stale revision must conflict");
            assert_eq!(err.code, "PLAN_VERSION_CONFLICT");
            assert_eq!(err.kind, FailureKind::Conflict);
            assert!(!repo.inserted);
        }
    }
}
