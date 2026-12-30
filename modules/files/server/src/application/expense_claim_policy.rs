//! Composition port for expense-claim attachment authorization.
//!
//! Files owns exactly one decision in
//! `crate::domain::expense_claim_policy` (the non-read `canEdit`
//! gate); the People owner owns the thick authority behind the
//! TypeScript `expenseOwner(actor, id)` adapter: claim visibility
//! and current-reader proof (`getExpense`, `404 EXPENSE_NOT_FOUND`
//! when missing/invisible) and the full `canEditExpense` outcome
//! (`mayEditExpense` and purchased new-work). The port mirrors those
//! exact inputs/outputs: it takes the actor identity and target id
//! on the caller's already-open connection, returns the owner
//! projection `{scope facts, can_edit}`, and propagates every owner
//! error unchanged. It opens no pool, commits nothing, and returns
//! no SQL. Composition (platform/composition) supplies the
//! implementation — delegating to the registered People facade
//! `authorize_expense_claim_attachment_read`
//! (`erpx_people_payroll_server::public::expense_attachment_read`:
//! owner visibility plan plus `may_edit` can-edit facts) and AND-ing
//! the purchased `people.expenses` new-work gate to reach the exact
//! `canEditExpense` outcome — so no People statement is duplicated
//! here; this module never depends on composition types. The facade
//! documents the remaining composition duties it leaves open
//! (same-person alias resolution, workflow-participant/audit-reader
//! recheck, purchased-capability gate, fresh-assignment
//! intersection); the implementation must reconcile the facade's
//! read gate with the retained `getExpense` semantics, surfacing
//! owner errors unchanged either way.
use crate::domain::expense_claim_policy::{
    ExpenseClaimActor, ExpenseClaimOwnerFacts, ExpenseClaimScope, Operation, expense_claim_scope,
    target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Expense-owner outcome read (TypeScript `expenseOwner`). The
/// implementation proves claim visibility for the actor in the
/// actor's Company (owner `404 EXPENSE_NOT_FOUND` when missing or
/// invisible — propagated, never mapped to `None` here) and returns
/// the row scope facts with the full `canEditExpense` outcome; a
/// returned fact set is data, not a grant.
pub type ExpenseClaimFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait ExpenseClaimFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_expense_owner<'a>(
        &'a mut self,
        actor: &'a ExpenseClaimActor,
        target_id: &'a str,
    ) -> ExpenseClaimFactsReadFuture<'a, ExpenseClaimOwnerFacts, E>;
}

/// Authorize one expense-claim attachment target, mirroring the
/// `expense_claim` branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target
/// type other than `expense_claim` so the caller can fall through to
/// the next branch. The owner outcome is read first, exactly where
/// the TypeScript branch calls `expenseOwner`; owner errors
/// propagate unchanged and the domain denial keeps its exact
/// code/message. The branch is purpose-independent, so
/// `purpose_key` is accepted only to keep the dispatcher call shape
/// uniform across families.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_expense_claim_attachment_target<E, F>(
    facts: &mut F,
    actor: &ExpenseClaimActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<ExpenseClaimScope>, E>
where
    E: From<BusinessError>,
    F: ExpenseClaimFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let owner = facts.read_expense_owner(actor, target_id).await?;
    Ok(Some(expense_claim_scope(operation, &owner)?))
}
