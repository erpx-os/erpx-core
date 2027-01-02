//! Native Customer Portal invitation use cases.
//!
//! Ports supply the owning transaction, current binding/identity/invitation
//! facts, replay and the committed readback. This layer never opens a
//! transaction, reads HTTP or mints authority.
use crate::domain::access::AccessActor;
use crate::domain::portal_invitations::{
    ActiveInvitation, InvitationBinding, InvitationCommand, InvitationHistory, InvitationPlan,
    InvitationReceipt, idempotency_conflict, issue_plan, not_found, source_changed,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type InvitationFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct InvitationReceiptSnapshot {
    pub request_hash: String,
    pub result_json: Option<String>,
    pub operation: String,
    pub actor_id: String,
    pub record_id: String,
}

pub trait InvitationRepository: Send {
    type Error: From<BusinessError> + Send;

    fn binding<'a>(
        &'a mut self,
        actor: &'a AccessActor,
        binding_id: &'a str,
    ) -> InvitationFuture<'a, Option<InvitationBinding>, Self::Error>;

    fn active<'a>(
        &'a mut self,
        binding_id: &'a str,
    ) -> InvitationFuture<'a, Option<ActiveInvitation>, Self::Error>;

    fn digest<'a>(&'a mut self, value: &'a str) -> InvitationFuture<'a, String, Self::Error>;

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> InvitationFuture<'a, Option<InvitationReceiptSnapshot>, Self::Error>;

    #[allow(clippy::too_many_arguments)]
    fn create<'a>(
        &'a mut self,
        actor: &'a AccessActor,
        key: &'a str,
        operation: &'a str,
        request_hash: &'a str,
        plan: &'a InvitationPlan,
        binding_id: &'a str,
        expected_version: i64,
    ) -> InvitationFuture<'a, InvitationReceipt, Self::Error>;

    fn history<'a>(
        &'a mut self,
        binding_id: &'a str,
    ) -> InvitationFuture<'a, InvitationHistory, Self::Error>;
}

/// Exact request digest payload; kept in the retained TypeScript field order.
fn command_digest_input(command: &InvitationCommand) -> String {
    serde_json::json!({
        "action": command.action.as_str(),
        "expectedVersion": command.expected_version,
        "reason": command.reason,
    })
    .to_string()
}

fn replay(
    snapshot: InvitationReceiptSnapshot,
    actor: &AccessActor,
    operation: &str,
    binding_id: &str,
    request_hash: &str,
) -> Result<Value, BusinessError> {
    if snapshot.request_hash != request_hash
        || snapshot.operation != operation
        || snapshot.actor_id != actor.user_id.as_str()
        || snapshot.record_id != binding_id
    {
        return Err(idempotency_conflict());
    }
    let result_json = snapshot.result_json.ok_or_else(source_changed)?;
    serde_json::from_str(&result_json).map_err(|_| source_changed())
}

/// Issue or resend one invitation for an approved binding.
#[allow(clippy::too_many_arguments)]
pub async fn issue_invitation<R: InvitationRepository>(
    repository: &mut R,
    actor: &AccessActor,
    binding_id: &str,
    key: &str,
    command: InvitationCommand,
    secret: &str,
    holding_slug: &str,
    now: i64,
) -> Result<Value, R::Error> {
    CommandKey::new(key.to_owned())?;
    actor.require_sales(now)?;
    actor.require_read(now)?;
    let operation = command.action.operation();
    let digest = repository.digest(&command_digest_input(&command)).await?;
    if let Some(snapshot) = repository.receipt(key).await? {
        return Ok(replay(snapshot, actor, &operation, binding_id, &digest)?);
    }
    let binding = repository
        .binding(actor, binding_id)
        .await?
        .ok_or_else(not_found)?;
    let active = repository.active(binding_id).await?;
    let plan = issue_plan(
        actor,
        &binding,
        active.as_ref(),
        &command,
        secret,
        holding_slug,
        now,
    )?;
    let receipt = repository
        .create(
            actor,
            key,
            &operation,
            &digest,
            &plan,
            binding_id,
            command.expected_version,
        )
        .await?;
    Ok(serde_json::to_value(receipt).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "CUSTOMER_ACCESS_READBACK_INVALID",
            "The customer invitation was not persisted as submitted.",
        )
    })?)
}

pub async fn invitation_history<R: InvitationRepository>(
    repository: &mut R,
    binding_id: &str,
) -> Result<InvitationHistory, R::Error> {
    repository.history(binding_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::portal_invitations::{InvitationAction, receipt};
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };

    struct Fake {
        calls: usize,
    }

    impl InvitationRepository for Fake {
        type Error = BusinessError;

        fn binding<'a>(
            &'a mut self,
            _actor: &'a AccessActor,
            _binding_id: &'a str,
        ) -> InvitationFuture<'a, Option<InvitationBinding>, Self::Error> {
            self.calls += 1;
            Box::pin(async move { Ok(None) })
        }

        fn active<'a>(
            &'a mut self,
            _binding_id: &'a str,
        ) -> InvitationFuture<'a, Option<ActiveInvitation>, Self::Error> {
            self.calls += 1;
            Box::pin(async move { Ok(None) })
        }

        fn digest<'a>(&'a mut self, _value: &'a str) -> InvitationFuture<'a, String, Self::Error> {
            self.calls += 1;
            Box::pin(async move { Ok("0".repeat(64)) })
        }

        fn receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> InvitationFuture<'a, Option<InvitationReceiptSnapshot>, Self::Error> {
            self.calls += 1;
            Box::pin(async move { Ok(None) })
        }

        #[allow(clippy::too_many_arguments)]
        fn create<'a>(
            &'a mut self,
            _actor: &'a AccessActor,
            _key: &'a str,
            _operation: &'a str,
            _request_hash: &'a str,
            plan: &'a InvitationPlan,
            binding_id: &'a str,
            expected_version: i64,
        ) -> InvitationFuture<'a, InvitationReceipt, Self::Error> {
            self.calls += 1;
            Box::pin(async move { Ok(receipt(plan, binding_id, expected_version)) })
        }

        fn history<'a>(
            &'a mut self,
            _binding_id: &'a str,
        ) -> InvitationFuture<'a, InvitationHistory, Self::Error> {
            self.calls += 1;
            Box::pin(async move { Ok(InvitationHistory::default()) })
        }
    }

    #[tokio::test]
    async fn issue_requires_sales_authority_before_any_repository_call() {
        let actor = AccessActor {
            user_id: UserId::new("manager").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some(RecordId::new("branch").unwrap()),
            department_id: None,
            assignment_id: AssignmentId::new("assignment").unwrap(),
            role: Some("sales_manager".into()),
            authority_revision: Some(7),
            assignment_version: Some(3),
            permissions: vec!["commerce.read".into(), "commerce.approve".into()],
            expires_at: 1_800_000_060_000,
        };
        let command = InvitationCommand {
            action: InvitationAction::Invite,
            expected_version: 2,
            reason: "Issue the approved customer invitation.".into(),
        };
        let mut fake = Fake { calls: 0 };
        let error = issue_invitation(
            &mut fake,
            &actor,
            "binding-1",
            "invite-key-1",
            command,
            "vector-secret-2026",
            "acme",
            1_800_000_000_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_ACCESS_PERMISSION_REQUIRED");
        assert_eq!(fake.calls, 0);
    }
}
