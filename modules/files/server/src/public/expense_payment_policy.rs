//! Files-owned expense-payment attachment policy and composition port.
//!
//! Pure decisions live in `domain::expense_payment_policy`; the
//! owner payment-draft read is the application port below, supplied
//! by composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must run the
//! retained People order (draft by id/Company, parent expense
//! through the visibility + current-reader reads, Treasury-payer
//! gate for non-read operations, all inside the `people.expenses`
//! purchased-read gate) on the caller's unit and return the
//! `{expense, draft}` pair separately, and the caller must still
//! validate the registered Files policy entry (`expense_payment` /
//! `payment_slip` / `action`). `authorize_expense_payment_attachment_target`
//! returns `Ok(None)` outside `expense_payment` so composition can
//! fall through to the next branch, exactly as in TypeScript.
use crate::application::expense_payment_policy::{ExpensePaymentFactsReadPort, ExpensePaymentFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::expense_payment_policy::{
    ExpensePaymentQuery, authorize_expense_payment_attachment_target,
    expense_payment_query,
};
pub use crate::domain::expense_payment_policy::Operation as ExpensePaymentOperation;
pub use crate::domain::expense_payment_policy::{
    ExpensePaymentActor, ExpensePaymentDraftFacts, ExpensePaymentExpenseFacts,
    ExpensePaymentOwnerFacts, ExpensePaymentScope, ExpensePaymentTargetKind,
    expense_payment_editable, expense_payment_scope, target_kind,
};

pub trait ExpensePaymentFactsPort: Sync {
    fn read_expense_payment_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a ExpensePaymentQuery,
    ) -> PgWorkFuture<'a, ExpensePaymentOwnerFacts, BusinessError>;
    fn bind_expense_payment_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundExpensePaymentFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundExpensePaymentFacts { port: self, c }
    }

}

pub struct BoundExpensePaymentFacts<'c, T: ExpensePaymentFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: ExpensePaymentFactsPort> ExpensePaymentFactsReadPort<PgTransactionError<BusinessError>> for BoundExpensePaymentFacts<'_, T> {
    fn read_expense_payment_owner<'a>(
        &'a mut self,
        query: &'a ExpensePaymentQuery,
    ) -> ExpensePaymentFactsReadFuture<'a, ExpensePaymentOwnerFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_expense_payment_owner(connection, query)
                .await
        })
    }
}
