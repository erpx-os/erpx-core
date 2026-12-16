//! Composition ports for CRM attachment authorization.
//!
//! Files owns the permission/operation/scope decisions in
//! `crate::domain::crm_policy`; the CRM owner owns the fact reads. The
//! ports are called on the caller's already-open connection inside its
//! transaction — they open no pool, commit nothing, and return no SQL.
//! Composition (platform/composition) supplies the implementations,
//! delegating to the registered CRM workspace reads
//! (`CRM_RD_ATTACHMENT_ACCOUNT_POLICY` /
//! `CRM_RD_ATTACHMENT_OPPORTUNITY_POLICY` via `read_statement` in
//! `erpx_crm_server::public::native_read_workspace_sql`) so no CRM
//! statement is duplicated here; this module never depends on
//! composition or CRM types.
use crate::domain::crm_policy::{
    CrmAccountFacts, CrmActor, CrmOpportunityFacts, CrmScope, CrmTargetKind, Operation,
    crm_account_scope, crm_opportunity_scope, crm_permission_precheck, target_kind,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

/// CRM account fact read (TypeScript `readCrmAccount`). The
/// implementation binds `[target_id, company_id, branch_id, user_id,
/// branch_id, department_id, department_id]` (the registered
/// `CRM_RD_ATTACHMENT_ACCOUNT_POLICY` arity and order) and returns
/// `None` when the account is not visible in the actor's Sales scope;
/// a returned row is data, not a grant.
pub trait CrmAccountFactsPort: Sync {
    fn read_crm_account<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        user_id: &'a str,
        department_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<CrmAccountFacts>, BusinessError>;
}

/// CRM opportunity fact read (TypeScript `readCrmOpportunity`). The
/// implementation binds `[target_id, company_id, branch_id, branch_id,
/// department_id, department_id]` (the registered
/// `CRM_RD_ATTACHMENT_OPPORTUNITY_POLICY` arity and order, lead scope
/// predicates included) and returns `None` when the opportunity is
/// not visible in the actor's Sales scope.
pub trait CrmOpportunityFactsPort: Sync {
    fn read_crm_opportunity<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<CrmOpportunityFacts>, BusinessError>;
}

/// Authorize one CRM attachment target, mirroring the CRM branches of
/// the TypeScript `authorizeAttachmentTarget`. Returns `Ok(None)` for
/// any target type outside `crm_account` / `crm_opportunity` so the
/// caller can fall through to the next branch. The permission
/// pre-check runs before the owner read, exactly where the TypeScript
/// branches check it; owner read errors propagate unchanged and
/// domain denials keep their exact codes/messages. `purpose_key` is
/// not consulted: both branches are purpose-independent (the caller
/// has already validated the registered Files policy entry).
#[allow(clippy::too_many_arguments)]
pub async fn authorize_crm_attachment_target<A, O>(
    c: &mut PgConnection,
    account: &A,
    opportunity: &O,
    actor: &CrmActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<CrmScope>, PgTransactionError<BusinessError>>
where
    A: CrmAccountFactsPort,
    O: CrmOpportunityFactsPort,
{
    let kind = match target_kind(target_type) {
        None => return Ok(None),
        Some(kind) => kind,
    };
    // Deny before touching the owner read, as in TypeScript.
    crm_permission_precheck(actor, operation, kind)?;
    match kind {
        CrmTargetKind::CrmAccount => {
            let row = account
                .read_crm_account(
                    c,
                    target_id,
                    &actor.company_id,
                    actor.branch_id.as_deref(),
                    &actor.user_id,
                    actor.department_id.as_deref(),
                )
                .await?;
            Ok(Some(crm_account_scope(actor, operation, row.as_ref())?))
        }
        CrmTargetKind::CrmOpportunity => {
            let row = opportunity
                .read_crm_opportunity(
                    c,
                    target_id,
                    &actor.company_id,
                    actor.branch_id.as_deref(),
                    actor.department_id.as_deref(),
                )
                .await?;
            Ok(Some(crm_opportunity_scope(actor, operation, row.as_ref())?))
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::crm_policy::{CrmAccountFacts, CrmOpportunityFacts};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub ports record every read so tests can prove routing and
    /// the permission-before-read order without a database.
    struct Stub {
        account: Option<CrmAccountFacts>,
        opportunity: Option<CrmOpportunityFacts>,
        reads: AtomicUsize,
    }

    impl Stub {
        fn new() -> Self {
            Self {
                account: Some(CrmAccountFacts {
                    company_id: "company".into(),
                    version: 3,
                }),
                opportunity: Some(CrmOpportunityFacts {
                    company_id: "company".into(),
                    branch_id: "branch-1".into(),
                    department_id: None,
                    owner_id: "sales-1".into(),
                    owner_eligible: 1,
                    version: 5,
                }),
                reads: AtomicUsize::new(0),
            }
        }
    }

    impl CrmAccountFactsPort for Stub {
        fn read_crm_account<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            target_id: &'a str,
            company_id: &'a str,
            branch_id: Option<&'a str>,
            user_id: &'a str,
            department_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, Option<CrmAccountFacts>, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(target_id, "account-1");
                assert_eq!(company_id, "company");
                assert_eq!(branch_id, Some("branch-1"));
                assert_eq!(user_id, "sales-1");
                assert_eq!(department_id, Some("dept-1"));
                Ok(self.account.clone())
            })
        }
    }

    impl CrmOpportunityFactsPort for Stub {
        fn read_crm_opportunity<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            target_id: &'a str,
            company_id: &'a str,
            branch_id: Option<&'a str>,
            department_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, Option<CrmOpportunityFacts>, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(target_id, "opportunity-1");
                assert_eq!(company_id, "company");
                assert_eq!(branch_id, Some("branch-1"));
                assert_eq!(department_id, Some("dept-1"));
                Ok(self.opportunity.clone())
            })
        }
    }

    fn actor(permissions: &[&str]) -> CrmActor {
        CrmActor {
            user_id: "sales-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    // The stub ports never touch the connection, so the authorize
    // routing/order proofs run on a leased fixture database handle
    // (skipped when no test admin URL is configured, like every other
    // DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_precheck_and_happy_paths_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new();

            // Outside the family: falls through without any read.
            let scope = authorize_crm_attachment_target(
                &mut connection,
                &stub,
                &stub,
                &actor(&[]),
                "marketing_campaign",
                "creative",
                "campaign-1",
                Operation::Read,
            )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Permission denial never reaches the owner read.
            let error = authorize_crm_attachment_target(
                &mut connection,
                &stub,
                &stub,
                &actor(&[]),
                "crm_account",
                "brief",
                "account-1",
                Operation::Read,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Happy paths bind the actor scope into the stub reads.
            let scope = authorize_crm_attachment_target(
                &mut connection,
                &stub,
                &stub,
                &actor(&["commerce.read"]),
                "crm_account",
                "rfp",
                "account-1",
                Operation::Read,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.version, 3);
            assert_eq!(scope.branch_id, None);
            assert!(!scope.editable);

            let scope = authorize_crm_attachment_target(
                &mut connection,
                &stub,
                &stub,
                &actor(&["commerce.sales"]),
                "crm_opportunity",
                "correspondence",
                "opportunity-1",
                Operation::Write,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(scope.department_id, None);
            assert_eq!(scope.version, 5);
            assert!(scope.editable);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 2);
        })
        .await;
    }
}
