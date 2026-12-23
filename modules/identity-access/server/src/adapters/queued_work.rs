use super::account_holding_bindings::{ConfiguredHoldingRegistry, lock_holding_binding_sources};
use crate::{
    adapters::{
        authorized_work::same_authority,
        permission_catalog::permission_catalog,
        postgres_effective_authority::{current_authority_facts, lock_effective_authority_sources},
        work_admission::work_module_catalog,
    },
    application::effective_authority::authorize_effective_work,
    domain::{
        effective_authority::{AuthorizedWorkContext, WorkAuthorizationRequest},
        queued_authority::{QueuedWorkBinding, changed},
    },
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgRequestLease, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, HoldingId};
use sqlx::PgConnection;
use std::sync::Arc;

/// Trusted composition implements this adapter port using the owner's opaque
/// current source witness. JSON or a public lease data struct is not a source.
/// No default implementation or permission-bearing actor is accepted.
pub trait PgQueuedWorkSourcePort: Clone + Send + Sync + 'static {
    type Source: Send;
    fn load_source<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        now: i64,
    ) -> PgWorkFuture<'c, Self::Source, BusinessError>;
    fn binding(&self, source: &Self::Source) -> Result<QueuedWorkBinding, BusinessError>;
    /// Prove the same database/backend/transaction and owner row/source/lease.
    /// The owner's completion-aware policy must allow only its actual transition.
    fn require_current<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        source: &'c Self::Source,
        now: i64,
    ) -> PgWorkFuture<'c, (), BusinessError>;
}
fn require_binding_current(
    binding: &QueuedWorkBinding,
    current: &AuthorizedWorkContext,
    now: i64,
) -> Result<(), BusinessError> {
    binding.require_reconnect_fresh(current, now)
}
fn divert_final(
    error: PgTransactionError<BusinessError>,
) -> PgTransactionError<BusinessError> {
    match error {
        PgTransactionError::Business(error) if error.kind != FailureKind::Unavailable => {
            PgTransactionError::Business(changed())
        }
        other => other,
    }
}
pub struct PgQueuedWorkAuthorizer {
    control: PgRequestLease,
    holdings: Arc<ConfiguredHoldingRegistry>,
    holding: PgUnitOfWork,
    holding_id: HoldingId,
    clock: Arc<dyn Clock + Send + Sync>,
}
impl PgQueuedWorkAuthorizer {
    pub fn new(
        control: DatabasePool,
        holding: DatabasePool,
        holding_id: HoldingId,
        clock: Arc<dyn Clock + Send + Sync>,
        holdings: Arc<ConfiguredHoldingRegistry>,
    ) -> Self {
        Self {
            control: PgRequestLease::new(control),
            holdings,
            holding: PgUnitOfWork::new(holding),
            holding_id,
            clock,
        }
    }
    /// Owns a fresh Holding transaction. Original durable source and live IAM
    /// are both mandatory; this does not authenticate an Account browser/device.
    /// Only the inner callback may replay and all effects remain transactional.
    pub async fn execute<P, T, F>(
        &self,
        source: P,
        access: WorkAuthorizationRequest,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        P: PgQueuedWorkSourcePort,
        T: Send + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
                &'c P::Source,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let holding_id = self.holding_id.clone();
        let clock = self.clock.clone();
        let holding = self.holding.clone();
        let holdings = self.holdings.clone();
        let audience = holdings.audience_for_holding(&holding_id)?;
        self.control
            .run(move |control| {
                Box::pin(async move {
                    lock_holding_binding_sources(control).await?;
                    let binding = holdings.read_current(control, &audience).await?;
                    let result = holding
                        .run(TransactionOptions::default(), move |connection| {
                            let source = source.clone();
                            let access = access.clone();
                            let action = action.clone();
                            let holding_id = holding_id.clone();
                            let clock = clock.clone();
                            Box::pin(async move {
                                lock_effective_authority_sources(&mut *connection).await?;
                                let owned = source
                                    .load_source(&mut *connection, clock.now().get())
                                    .await?;
                                let binding = source.binding(&owned)?;
                                let request = binding.request(&holding_id, clock.now().get())?;
                                source
                                    .require_current(&mut *connection, &owned, clock.now().get())
                                    .await?;
                                let catalog = permission_catalog()?;
                                let modules = work_module_catalog()?;
                                let facts = current_authority_facts(
                                    &mut *connection,
                                    &request,
                                    clock.now().get(),
                                )
                                .await?;
                                let current = authorize_effective_work(
                                    &request,
                                    &access,
                                    facts,
                                    catalog,
                                    modules,
                                    clock.now().get(),
                                )?;
                                require_binding_current(
                                    &binding,
                                    &current,
                                    clock.now().get(),
                                )?;
                                let result = action(&mut *connection, &current, &owned).await?;
                                current
                                    .require_current_time(clock.now().get())
                                    .map_err(|error| divert_final(error.into()))?;
                                source
                                    .require_current(&mut *connection, &owned, clock.now().get())
                                    .await?;
                                let facts = current_authority_facts(
                                    &mut *connection,
                                    &request,
                                    clock.now().get(),
                                )
                                .await
                                .map_err(divert_final)?;
                                let final_context = authorize_effective_work(
                                    &request,
                                    &access,
                                    facts,
                                    catalog,
                                    modules,
                                    clock.now().get(),
                                )
                                .map_err(|error| divert_final(error.into()))?;
                                require_binding_current(
                                    &binding,
                                    &final_context,
                                    clock.now().get(),
                                )?;
                                if !same_authority(&current, &final_context) {
                                    return Err(changed().into());
                                }
                                Ok(result)
                            })
                        })
                        .await?;
                    binding.require_current(control).await?;
                    Ok(result)
                })
            })
            .await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        effective_authority::{
            CommandIamMetadata, WorkPermissionRequirement,
        },
        permission_catalog::PermissionEdition,
        work_context::{
            CurrentWorkSelection, WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact,
        },
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, RecordId, UserId};
    use std::collections::BTreeSet;

    const NOW: i64 = 1_800_000_000_000;

    fn ctx() -> AuthorizedWorkContext {
        let user = UserId::new("user-1").unwrap();
        AuthorizedWorkContext {
            prepared_holding_token: None,
            admitted_access: WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::Exact("inventory.read".into()),
                module: Some("inventory".into()),
                destination: "/inventory".into(),
                api: true,
            },
            selected_unit: None,
            selected_request: None,
            #[cfg(feature = "directory-ldaps")]
            directory_administration: None,
            holding_id: HoldingId::new("holding-1").unwrap(),
            user_id: user.clone(),
            session_id: RecordId::new("session-1").unwrap(),
            selection: CurrentWorkSelection {
                workspace: WorkspaceLineageFact {
                    company_id: CompanyId::new("company-1").unwrap(),
                    branch_id: None,
                    department_id: None,
                    branch_slug: None,
                    department_slug: None,
                },
                assignment: WorkAssignmentFact {
                    id: AssignmentId::new("assignment-1").unwrap(),
                    user_id: user.clone(),
                    company_id: CompanyId::new("company-1").unwrap(),
                    role: "counter".into(),
                    modules: vec!["inventory".into()],
                    scope_kind: WorkScopeKind::Holding,
                    scope_node_id: None,
                    version: 2,
                    valid_from: NOW - 1_000,
                    valid_until: NOW + 3_600_000,
                    revoked: false,
                },
                revision: 5,
                role_revision: 2,
                expires_at: NOW + 60_000,
            },
            beta: false,
            edition: PermissionEdition::Community,
            permissions: BTreeSet::from(["inventory.read".to_owned()]),
            grantable_permissions: vec![],
            modules: vec!["inventory".to_owned()],
            person_user_ids: BTreeSet::from([user]),
            person_id: None,
            principal_id: "principal-1".into(),
            identity_version: 3,
            hr_appointment_version: Some(2),
            emergency_until: None,
            expires_at: NOW + 60_000,
            command_iam: CommandIamMetadata {
                person_user_ids: vec![],
                emergency_until: None,
                role_revision: 2,
                identity_version: 3,
                permissions: vec!["inventory.read".into()],
                hr_appointment_version: Some(2),
                grantable_permissions: vec![],
                principal_id: "principal-1".into(),
                person_id: None,
                fresh_until: None,
            },
        }
    }

    fn denied(binding: &QueuedWorkBinding, current: &AuthorizedWorkContext, now: i64) {
        let error = require_binding_current(binding, current, now).unwrap_err();
        assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
    }

    #[test]
    fn fresh_binding_admitted_before_replay() {
        let current = ctx();
        let binding = QueuedWorkBinding::from_current(&current);
        assert!(require_binding_current(&binding, &current, NOW).is_ok());
        assert!(require_binding_current(&binding, &current, NOW + 59_999).is_ok());
    }

    #[test]
    fn different_user_refused_before_replay() {
        let granted = ctx();
        let binding = QueuedWorkBinding::from_current(&granted);
        assert!(require_binding_current(&binding, &granted, NOW).is_ok());
        let mut other = ctx();
        let other_user = UserId::new("user-2").unwrap();
        other.user_id = other_user.clone();
        other.selection.assignment.user_id = other_user.clone();
        other.person_user_ids = BTreeSet::from([other_user]);
        denied(&binding, &other, NOW);
    }

    #[test]
    fn expired_context_refused_before_replay() {
        let binding = QueuedWorkBinding::from_current(&ctx());
        let mut expired = ctx();
        expired.expires_at = NOW;
        denied(&binding, &expired, NOW);
        let mut expired = ctx();
        expired.selection.expires_at = NOW;
        denied(&binding, &expired, NOW);
        let binding = QueuedWorkBinding::from_current(&ctx());
        let current = ctx();
        denied(&binding, &current, NOW + 60_000);
    }

    #[test]
    fn policy_change_refused_before_replay() {
        let binding = QueuedWorkBinding::from_current(&ctx());
        let mut revoked = ctx();
        revoked.selection.assignment.revoked = true;
        denied(&binding, &revoked, NOW);
        let mut drifted = ctx();
        drifted.selection.role_revision += 1;
        denied(&binding, &drifted, NOW);
        let mut drifted = ctx();
        drifted.identity_version += 1;
        denied(&binding, &drifted, NOW);
    }

    #[test]
    fn final_policy_change_diverts_to_queued_authority_changed() {
        for (kind, code) in [
            (FailureKind::Forbidden, "PERMISSION_REQUIRED"),
            (FailureKind::Forbidden, "ROLE_UNAVAILABLE"),
            (FailureKind::Conflict, "WORK_CONTEXT_CHANGED"),
            (FailureKind::Conflict, "WORK_AUTHORITY_EXPIRED"),
        ] {
            let diverted = divert_final(PgTransactionError::Business(BusinessError::new(
                kind, code, "denied",
            )));
            assert!(
                matches!(diverted, PgTransactionError::Business(ref error) if error.code == "QUEUED_AUTHORITY_CHANGED"),
                "{code} must divert"
            );
        }
    }

    #[test]
    fn final_unavailable_and_persistence_errors_are_preserved() {
        let preserved = divert_final(PgTransactionError::Business(BusinessError::new(
            FailureKind::Unavailable,
            "IAM_AUTHORITY_UNAVAILABLE",
            "unavailable",
        )));
        assert!(
            matches!(preserved, PgTransactionError::Business(ref error) if error.code == "IAM_AUTHORITY_UNAVAILABLE")
        );
        let preserved = divert_final(PgTransactionError::Persistence(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "TRANSACTION_SERIALIZATION_FAILURE",
            ),
        ));
        assert!(
            matches!(preserved, PgTransactionError::Persistence(ref error) if error.code == "TRANSACTION_SERIALIZATION_FAILURE")
        );
    }
}
