//! Composition port for expense-payment attachment authorization.
//!
//! Files owns only the target routing, `editable` selection and
//! merged-row scope projection in
//! `crate::domain::expense_payment_policy`; the People owner owns
//! the whole access decision. The TypeScript seam is the thick
//! owner fn `paymentDraft(actor, id, editable)` (wired in
//! `adapters/attachments/policy.ts` to
//! `@erpx/people-payroll-server/public/expense-payment-read`),
//! which runs, on the caller's connection and inside
//! `withExpensePurchasedRead` (the `people.expenses` purchased-read
//! gate for the Company):
//!
//! 1. Draft read: `PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_DRAFT_BY_ID_COMPANY`
//!    plan, binds `[id, companyId]`
//!    (`SELECT * FROM expense_payment_drafts WHERE id=? AND company_id=?`;
//!    Rust equivalent `PgExpenseReader::payment_draft`). Missing or
//!    foreign-Company draft -> 404 `PAYMENT_DRAFT_NOT_FOUND`
//!    "Payment evidence not found in this company." Note the target
//!    id is the *draft* id; the expense is resolved from the draft.
//! 2. Parent expense: `getExpense(actor, String(draft.expense_id))`
//!    — the visible-row plan `PEOPLE_PAYROLL_RD_EXPENSE_VISIBLE_ROW`
//!    (binds `[expense_id, ...visibility.args]`: Company, same-person
//!    claimant/creator/approver binds, participant probe, selected
//!    Branch/Department binds, the `expense.read` flag, assignment
//!    activity binds) plus the current-reader recheck
//!    (`currentExpenseReader`: workflow/audit/participant/approver).
//!    Missing, invisible or no-longer-readable expense -> 404
//!    `EXPENSE_NOT_FOUND` "Expense claim not found in your
//!    workspace.".
//! 3. Treasury gate, non-read operations only (`editable`): when
//!    `draft.status !== "draft"`, or
//!    `expense.workflow_stage !== "payment"`, or the actor is not in
//!    `expensePayers(expense)` (users with the `treasury` role in the
//!    expense's scope, minus claimant/creator/preparer, the
//!    accounting `preparedBy`, and everyone recorded as having
//!    approved) -> 403 `TREASURY_REQUIRED` "An independent Treasury
//!    operator must prepare this payment.". Reads carry no payer
//!    gate.
//!
//! The port below mirrors that fn's exact inputs (selected-work
//! actor facts + draft target id + purpose + `editable`) and its
//! exact output shape (`{expense, draft}` kept as two separate
//! fact rows so the Files merge stays exact — see the domain
//! module); every denial above is an `Err` from the port with its
//! exact code/message, propagated unchanged, plus the
//! purchased-read gate's denials. Composition supplies the
//! implementation on the caller's already-open connection,
//! delegating to the registered People reads/facade
//! (`erpx_people_payroll_server::public::expense_attachment_read`)
//! so no People statement is duplicated here; this module executes
//! no SQL of its own and never depends on composition or People
//! types. Two facade divergences composition must reconcile in
//! favour of the TypeScript oracle order documented above:
//! `authorize_expense_payment_attachment_purpose` pre-gates purpose
//! and reader permission (`ATTACHMENT_POLICY_UNKNOWN` /
//! `PERMISSION_REQUIRED` / `WORK_CONTEXT_CHANGED`) *before* the
//! draft read, which the retained `paymentDraft` does not do — the
//! Files caller has already validated the registered purpose, and
//! a reason-less actor must still see `PAYMENT_DRAFT_NOT_FOUND`
//! first; and its `draft_not_found` message ("Expense payment not
//! found in this company.") differs from the oracle's. The
//! facade's `expense_payment_treasury_candidate` is only the pure
//! independence/stage part of the payer gate (its `draft.editable()`
//! also requires no bound `payment_id`, which the TypeScript gate
//! does not check) — the live Treasury roster and approval history
//! remain composition duties, and the gate condition itself must be
//! implemented verbatim as in step 3. `require_expense_payment_attachment_read_current`
//! may be reused for post-effect revalidation (Conflict
//! `ATTACHMENT_FILE_READ_CHANGED` on drift).
use crate::domain::expense_payment_policy::{
    ExpensePaymentActor, ExpensePaymentOwnerFacts, ExpensePaymentScope, Operation,
    expense_payment_editable, expense_payment_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Owner query for the payment-draft read, mirroring the TypeScript
/// `paymentDraft(actor, id, editable)` inputs the Files branch
/// supplies: the selected-work actor facts, the *draft* target id,
/// the registered purpose being authorized, and the
/// operation-derived `editable` flag (`operation !== "read"`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpensePaymentQuery {
    pub target_id: String,
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub purpose_key: String,
    pub editable: bool,
}

/// Build the payment-draft query for one call. Pure: `editable` is
/// the operation's edit flag, exactly as in TypeScript.
pub fn expense_payment_query(
    actor: &ExpensePaymentActor,
    target_id: &str,
    purpose_key: &str,
    operation: Operation,
) -> ExpensePaymentQuery {
    ExpensePaymentQuery {
        target_id: target_id.to_owned(),
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        permissions: actor.permissions.clone(),
        purpose_key: purpose_key.to_owned(),
        editable: expense_payment_editable(operation),
    }
}

/// Payment-draft owner read (TypeScript `paymentDraft`). The
/// implementation runs the retained owner order on the caller's
/// connection inside the purchased-read gate — draft by id/Company,
/// parent expense through the visibility + current-reader reads,
/// Treasury-payer gate for non-read operations — and returns the
/// two proven rows separately, or the owner's exact denial
/// (`PAYMENT_DRAFT_NOT_FOUND` 404, `EXPENSE_NOT_FOUND` 404,
/// `TREASURY_REQUIRED` 403) unchanged. There is no
/// missing-row/`None` outcome: the owner fn throws instead of
/// returning null, and the port mirrors that.
pub type ExpensePaymentFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait ExpensePaymentFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_expense_payment_owner<'a>(
        &'a mut self,
        query: &'a ExpensePaymentQuery,
    ) -> ExpensePaymentFactsReadFuture<'a, ExpensePaymentOwnerFacts, E>;
}

/// Authorize one expense-payment attachment target, mirroring the
/// `expense_payment` branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target
/// type outside `expense_payment` so the caller can fall through to
/// the next branch. Otherwise the owner payment-draft read runs
/// first and its denials propagate unchanged; on allow the proven
/// `{expense, draft}` pair projects through the merged-row scope.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_expense_payment_attachment_target<E, F>(
    facts: &mut F,
    actor: &ExpensePaymentActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<ExpensePaymentScope>, E>
where
    E: From<BusinessError>,
    F: ExpensePaymentFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let query = expense_payment_query(actor, target_id, purpose_key, operation);
    let owner = facts.read_expense_payment_owner(&query).await?;
    Ok(Some(expense_payment_scope(operation, &owner)))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::expense_payment_policy::{ExpensePaymentFactsPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use crate::domain::expense_payment_policy::{
        ExpensePaymentDraftFacts, ExpensePaymentExpenseFacts,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read so tests can prove routing,
    /// editable selection, and unchanged owner-error propagation
    /// without a database.
    struct Stub {
        row: Result<ExpensePaymentOwnerFacts, BusinessError>,
        reads: AtomicUsize,
    }

    impl Stub {
        fn new() -> Self {
            Self {
                row: Ok(ExpensePaymentOwnerFacts {
                    expense: ExpensePaymentExpenseFacts {
                        company_id: "expense-company".into(),
                        branch_id: Some("branch-1".into()),
                        department_id: None,
                        version: 9,
                    },
                    draft: ExpensePaymentDraftFacts {
                        company_id: "company".into(),
                        version: 2,
                    },
                }),
                reads: AtomicUsize::new(0),
            }
        }
    }

    impl ExpensePaymentFactsPort for Stub {
        fn read_expense_payment_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            query: &'a ExpensePaymentQuery,
        ) -> PgWorkFuture<'a, ExpensePaymentOwnerFacts, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(query.target_id, "draft-1");
                assert_eq!(query.user_id, "payer-1");
                assert_eq!(query.company_id, "company");
                assert_eq!(query.assignment_id, "assignment-1");
                assert_eq!(query.role, "treasury");
                assert_eq!(query.branch_id, Some("branch-1".into()));
                assert_eq!(query.department_id, Some("dept-1".into()));
                assert_eq!(query.permissions, vec!["expense.read".to_string()]);
                assert_eq!(query.purpose_key, "payment_slip");
                match &self.row {
                    Ok(row) => Ok(row.clone()),
                    Err(error) => Err(PgTransactionError::Business(error.clone())),
                }
            })
        }
    }

    fn actor() -> ExpensePaymentActor {
        ExpensePaymentActor {
            user_id: "payer-1".into(),
            company_id: "company".into(),
            assignment_id: "assignment-1".into(),
            role: "treasury".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            permissions: vec!["expense.read".into()],
        }
    }

    #[test]
    fn query_carries_actor_identity_and_editable_selection() {
        let read = expense_payment_query(&actor(), "draft-1", "payment_slip", Operation::Read);
        assert_eq!(read.target_id, "draft-1");
        assert_eq!(read.user_id, "payer-1");
        assert_eq!(read.company_id, "company");
        assert_eq!(read.assignment_id, "assignment-1");
        assert_eq!(read.role, "treasury");
        assert_eq!(read.branch_id, Some("branch-1".into()));
        assert_eq!(read.department_id, Some("dept-1".into()));
        assert_eq!(read.permissions, vec!["expense.read".to_string()]);
        assert_eq!(read.purpose_key, "payment_slip");
        assert!(!read.editable);
        let bind = expense_payment_query(&actor(), "draft-1", "payment_slip", Operation::Bind);
        assert!(bind.editable);
        let publish =
            expense_payment_query(&actor(), "draft-1", "payment_slip", Operation::Publish);
        assert!(publish.editable);
    }

    fn denied(code: &'static str) -> BusinessError {
        BusinessError::new(FailureKind::Forbidden, code, "owner denial")
    }

    // The stub port never touches the connection, so the authorize
    // routing/propagation proofs run on a leased fixture database
    // handle (skipped when no test admin URL is configured, like
    // every other DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_editable_and_owner_error_propagation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new();

            // Outside the family: falls through without any read. The
            // sibling `expense_claim` target in particular must never
            // be widened into this branch.
            let scope = authorize_expense_payment_attachment_target(&mut stub.bind_expense_payment_facts(&mut connection),
                &actor(),
                "expense_claim",
                "receipt",
                "draft-1",
                Operation::Read,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Happy read: query carries editable=false (asserted in
            // the stub); merged scope takes draft company/version
            // and expense branch.
            let scope = authorize_expense_payment_attachment_target(&mut stub.bind_expense_payment_facts(&mut connection),
                &actor(),
                "expense_payment",
                "payment_slip",
                "draft-1",
                Operation::Read,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.company_id, "company");
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(scope.department_id, None);
            assert_eq!(scope.version, 2);
            assert!(!scope.editable);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);

            // Owner denials propagate unchanged (exact code).
            let stub = Stub {
                row: Err(denied("TREASURY_REQUIRED")),
                reads: AtomicUsize::new(0),
            };
            let error = authorize_expense_payment_attachment_target(&mut stub.bind_expense_payment_facts(&mut connection),
                &actor(),
                "expense_payment",
                "payment_slip",
                "draft-1",
                Operation::Bind,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "TREASURY_REQUIRED");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 1);
        })
        .await;
    }
}
