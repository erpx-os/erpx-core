//! Files-owned expense-claim attachment policy and composition port.
//!
//! Pure decisions live in `domain::expense_claim_policy`; the thick
//! owner authority is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must prove claim
//! visibility for the actor (owner `404 EXPENSE_NOT_FOUND`
//! propagated unchanged) and return the full `canEditExpense`
//! outcome (`mayEditExpense` and purchased new-work), the caller
//! must still validate the registered Files policy entry, and fresh
//! assignment authority remains composition's responsibility.
//! `authorize_expense_claim_attachment_target` returns `Ok(None)`
//! outside `expense_claim` so composition can fall through to the
//! next branch, exactly as in TypeScript.
use crate::application::expense_claim_policy::{ExpenseClaimFactsReadPort, ExpenseClaimFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::expense_claim_policy::{
    authorize_expense_claim_attachment_target,
};
pub use crate::domain::expense_claim_policy::Operation as ExpenseClaimOperation;
pub use crate::domain::expense_claim_policy::{
    ExpenseClaimActor, ExpenseClaimOwnerFacts, ExpenseClaimScope, ExpenseClaimTargetKind,
    expense_claim_scope, target_kind,
};

pub trait ExpenseClaimFactsPort: Sync {
    fn read_expense_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a ExpenseClaimActor,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, ExpenseClaimOwnerFacts, BusinessError>;
    fn bind_expense_claim_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundExpenseClaimFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundExpenseClaimFacts { port: self, c }
    }

}

pub struct BoundExpenseClaimFacts<'c, T: ExpenseClaimFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: ExpenseClaimFactsPort> ExpenseClaimFactsReadPort<PgTransactionError<BusinessError>> for BoundExpenseClaimFacts<'_, T> {
    fn read_expense_owner<'a>(
        &'a mut self,
        actor: &'a ExpenseClaimActor,
        target_id: &'a str,
    ) -> ExpenseClaimFactsReadFuture<'a, ExpenseClaimOwnerFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_expense_owner(connection, actor, target_id)
                .await
        })
    }
}
