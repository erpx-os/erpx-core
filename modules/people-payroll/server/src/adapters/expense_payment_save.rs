//! Owner-local expense payment draft-save and slip-revoke port
//! prep: Rust ports of retained TS `saveExpensePayment`
//! (`createSaveExpensePayment` + `prepareSaving`) and
//! `revokePaymentSlip` (`createRevokePaymentSlip` +
//! `prepareRemoval`), following the landed prepare/confirm,
//! submit/cancel and accounting precedents.
//!
//! Retained order, mirrored exactly:
//! * **Save**: editable treasury gate over the landed
//!   `expense_payment_treasury_gate` (draft status + payment
//!   stage + payer roster) → expense-id mismatch (`404
//!   PAYMENT_DRAFT_NOT_FOUND`) → amount within outstanding
//!   (`422 PAYMENT_AMOUNT_INVALID`) → payment-evidence
//!   preparation (files port) → payment guards, evidence guards,
//!   draft-version guard → `pp_expense_payments_stmt_1` →
//!   evidence steps. Outcome `{id, version+1}`.
//! * **Revoke**: read-only rollback gate first (`503
//!   ATTACHMENTS_READ_ONLY`) → treasury gate → expense-id
//!   mismatch → canonical link read (readable mode only; bound
//!   link is `409 BOUND_ATTACHMENT_IMMUTABLE`) → payment guards →
//!   draft-version guard → slip-owner guard → canonical draft-link
//!   guard + files removal effects (withdraw link/event when
//!   canonical, revoke attachment always; composition-bound) →
//!   `pp_expense_payments_stmt_2`. Outcome `{id, version+1}`.
//!
//! Guards evaluate immediately in staged order from registered
//! plans (denial `EXPENSE_CHANGED`, the landed staged-guard
//! equivalent). Replay, the purchased-command wrapper and ledger
//! commit stay composition duties, as with every prior arm.
use crate::adapters::expense_accounting::parse_tax_minor;
use crate::adapters::expense_attachment_read::expense_payment_treasury_gate;
use crate::adapters::expense_payment::{
    ExpensePaymentPorts, evaluate_payment_guards, execute_planned_guard, execute_planned_step,
};
use crate::adapters::expense_route::ExpensePurchaseAuthorityActor;
use crate::adapters::native_command_sql::statement;
use crate::adapters::native_guard_sql::{
    PP_GUARD_EXPENSE_PAYMENT_DRAFT_LINK, PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION,
    PP_GUARD_EXPENSE_PAYMENT_SLIP_OWNER, guard_statement,
};
use crate::adapters::native_read_sql::{RD_EXPENSE_PAYMENT_LINK, read_statement};
use crate::domain::expense::{ExpensePaymentDraft, ExpenseRow};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Canonical payment-slip link fact (`RD_EXPENSE_PAYMENT_LINK`
/// projection: id, state, set_id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpensePaymentLinkFact {
    pub id: String,
    pub state: String,
    pub set_id: String,
}

/// Composition-bound companions for draft save + slip revoke:
/// everything from [`ExpensePaymentPorts`] plus the files
/// removal effects. Defaults fail loud.
pub trait ExpensePaymentSavePorts: ExpensePaymentPorts {
    /// Files removal effects in retained order: withdraw link +
    /// withdraw event (only when a canonical draft link exists),
    /// then revoke the attachment. Composition binds the files
    /// native effects; this crate never writes attachment rows.
    fn apply_slip_removal_effects<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a ExpensePurchaseAuthorityActor,
        _attachment_id: &'a str,
        _canonical: Option<&'a ExpensePaymentLinkFact>,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(port_unavailable().into()) })
    }
}

fn port_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_PAYMENT_SAVE_PORT_UNAVAILABLE",
        "The expense payment save composition ports are unavailable.",
    )
}

/// Retained draft-save input (TS `expensePaymentSchema` fields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpensePaymentSaveInput {
    pub expected_version: i64,
    pub date: String,
    pub amount: String,
    pub reference: String,
}

/// Pure draft-save verdict in retained order: editable treasury
/// gate → expense-id mismatch → amount within outstanding.
/// (`amount_minor` is the port-loaded decorated outstanding
/// balance, retained `Number(expense.outstanding_minor)`.)
#[derive(Clone, Debug, PartialEq)]
pub enum ExpensePaymentSaveDecision {
    Ready { amount_minor: i64 },
    Denied(BusinessError),
}

pub fn expense_payment_save_decision(
    expense: &ExpenseRow,
    draft: &ExpensePaymentDraft,
    payers: &[String],
    user_id: &str,
    expense_id: &str,
    amount: &str,
    outstanding_minor: i64,
) -> ExpensePaymentSaveDecision {
    if !expense_payment_treasury_gate(draft, expense, payers, user_id) {
        return ExpensePaymentSaveDecision::Denied(BusinessError::new(
            FailureKind::Forbidden,
            "TREASURY_REQUIRED",
            "An independent Treasury operator must prepare this payment.",
        ));
    }
    if expense.id != expense_id {
        return ExpensePaymentSaveDecision::Denied(BusinessError::new(
            FailureKind::NotFound,
            "PAYMENT_DRAFT_NOT_FOUND",
            "Payment evidence does not belong to this claim.",
        ));
    }
    let amount_minor = match parse_tax_minor(amount) {
        Ok(amount) => amount,
        Err(error) => return ExpensePaymentSaveDecision::Denied(error),
    };
    if amount_minor <= 0 || amount_minor > outstanding_minor {
        return ExpensePaymentSaveDecision::Denied(BusinessError::new(
            FailureKind::InvalidInput,
            "PAYMENT_AMOUNT_INVALID",
            "Enter an amount within the outstanding claim balance.",
        ));
    }
    ExpensePaymentSaveDecision::Ready { amount_minor }
}

/// Pure slip-revoke verdict in retained order: read-only rollback
/// gate first (`503 ATTACHMENTS_READ_ONLY`), then the editable
/// treasury gate, then expense-id mismatch, then bound-link
/// immutability (`409 BOUND_ATTACHMENT_IMMUTABLE`).
#[derive(Clone, Debug, PartialEq)]
pub enum ExpensePaymentRevokeDecision {
    Ready,
    Denied(BusinessError),
}

pub fn expense_payment_revoke_decision(
    read_only: bool,
    expense: &ExpenseRow,
    draft: &ExpensePaymentDraft,
    payers: &[String],
    user_id: &str,
    expense_id: &str,
    link: Option<&ExpensePaymentLinkFact>,
) -> ExpensePaymentRevokeDecision {
    if read_only {
        return ExpensePaymentRevokeDecision::Denied(BusinessError::new(
            FailureKind::Unavailable,
            "ATTACHMENTS_READ_ONLY",
            "Payment-slip changes are disabled during attachment rollback.",
        ));
    }
    if !expense_payment_treasury_gate(draft, expense, payers, user_id) {
        return ExpensePaymentRevokeDecision::Denied(BusinessError::new(
            FailureKind::Forbidden,
            "TREASURY_REQUIRED",
            "An independent Treasury operator must prepare this payment.",
        ));
    }
    if expense.id != expense_id {
        return ExpensePaymentRevokeDecision::Denied(BusinessError::new(
            FailureKind::NotFound,
            "PAYMENT_DRAFT_NOT_FOUND",
            "Payment evidence does not belong to this claim.",
        ));
    }
    if link.is_some_and(|link| link.state == "bound") {
        return ExpensePaymentRevokeDecision::Denied(BusinessError::new(
            FailureKind::Conflict,
            "BOUND_ATTACHMENT_IMMUTABLE",
            "Bound payment evidence cannot be removed. Add a correction instead.",
        ));
    }
    ExpensePaymentRevokeDecision::Ready
}

/// Retained save/revoke mutation outcome (`{id, version}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePaymentSaveOutcome {
    pub id: String,
    pub version: i64,
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

type BoundQuery<'q> = sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>;

fn bind_values<'a>(mut query: BoundQuery<'a>, values: &[Value]) -> BoundQuery<'a> {
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.clone()),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or_default()),
            Value::Bool(flag) => query.bind(*flag),
            Value::Null => query.bind(Option::<String>::None),
            other => query.bind(other.to_string()),
        };
    }
    query
}

async fn evaluate_guard(
    connection: &mut PgConnection,
    kind: &'static str,
    condition: &str,
    binds: &[Value],
) -> TxResult<()> {
    if let Some(statement) = guard_statement(kind) {
        assert_eq!(statement.bind_count, binds.len(), "{kind} guard bind drift");
    }
    let sql = format!("SELECT ({}) AS allowed", numbered(condition));
    let query = bind_values(sqlx::query(sqlx::AssertSqlSafe(sql)), binds);
    let allowed: bool = query
        .fetch_one(&mut *connection)
        .await?
        .try_get::<bool, _>("allowed")?;
    if allowed {
        Ok(())
    } else {
        Err(crate::domain::expense::changed("EXPENSE_CHANGED").into())
    }
}

fn guard_condition(kind: &'static str) -> &'static str {
    guard_statement(kind)
        .expect("expense payment guard must be registered")
        .condition
}

/// Save payment-draft details in retained effect order (see
/// module docs). `outstanding_minor` is the decorated row's
/// outstanding balance (composition reads it beside the row).
#[allow(clippy::too_many_arguments)]
pub async fn save_expense_payment<P: ExpensePaymentSavePorts>(
    connection: &mut PgConnection,
    ports: &P,
    actor: &ExpensePurchaseAuthorityActor,
    expense: &ExpenseRow,
    draft: &ExpensePaymentDraft,
    outstanding_minor: i64,
    input: &ExpensePaymentSaveInput,
    expense_id: &str,
    key: &str,
    now: TimestampMillis,
) -> TxResult<ExpensePaymentSaveOutcome> {
    let payers = ports.payers(connection, expense, now).await?;
    let amount_minor = match expense_payment_save_decision(
        expense,
        draft,
        &payers,
        &actor.user_id,
        expense_id,
        &input.amount,
        outstanding_minor,
    ) {
        ExpensePaymentSaveDecision::Ready { amount_minor } => amount_minor,
        ExpensePaymentSaveDecision::Denied(error) => return Err(error.into()),
    };
    let evidence = ports
        .prepare_payment_evidence(
            connection,
            actor,
            &draft.id,
            draft.version,
            key,
            "expense_payment_preparation",
        )
        .await?;

    evaluate_payment_guards(connection, ports, actor, expense, now).await?;
    if let Some(evidence) = &evidence {
        for guard in &evidence.guards {
            execute_planned_guard(connection, guard).await?;
        }
    }
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION,
        guard_condition(PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION),
        &[
            Value::String(draft.id.clone()),
            Value::Number(input.expected_version.into()),
        ],
    )
    .await?;

    let stmt = statement("pp_expense_payments_stmt_1")
        .expect("expense payments stmt 1 must be registered");
    sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
        .bind(&input.date)
        .bind(amount_minor)
        .bind(&input.reference)
        .bind(now.get())
        .bind(&draft.id)
        .execute(&mut *connection)
        .await?;

    if let Some(evidence) = &evidence {
        for step in &evidence.steps {
            execute_planned_step(connection, step).await?;
        }
    }

    Ok(ExpensePaymentSaveOutcome {
        id: draft.id.clone(),
        version: input.expected_version + 1,
    })
}

/// Canonical link read (retained readable-mode `link` port):
/// `RD_EXPENSE_PAYMENT_LINK` binds `[attachment_id, company_id,
/// draft_id]`. Executed only in readable mode; legacy mode
/// resolves `None` exactly as TS.
pub async fn expense_payment_link(
    connection: &mut PgConnection,
    company_id: &str,
    draft_id: &str,
    attachment_id: &str,
) -> TxResult<Option<ExpensePaymentLinkFact>> {
    let statement = read_statement(RD_EXPENSE_PAYMENT_LINK)
        .expect("expense payment link plan must be registered");
    assert_eq!(statement.bind_count, 3);
    let row = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
        .bind(attachment_id)
        .bind(company_id)
        .bind(draft_id)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(Some(ExpensePaymentLinkFact {
            id: row.try_get("id")?,
            state: row.try_get("state")?,
            set_id: row.try_get("set_id")?,
        })),
        None => Ok(None),
    }
}

/// Revoke a payment slip in retained effect order (see module
/// docs).
#[allow(clippy::too_many_arguments)]
pub async fn revoke_expense_payment_slip<P: ExpensePaymentSavePorts>(
    connection: &mut PgConnection,
    ports: &P,
    actor: &ExpensePurchaseAuthorityActor,
    expense: &ExpenseRow,
    draft: &ExpensePaymentDraft,
    attachment_id: &str,
    expected_version: i64,
    expense_id: &str,
    now: TimestampMillis,
) -> TxResult<ExpensePaymentSaveOutcome> {
    let (readable, read_only) = ports
        .slip_modes()
        .ok_or_else(|| PgTransactionError::from(port_unavailable()))?;
    let payers = ports.payers(connection, expense, now).await?;
    let link = if readable {
        expense_payment_link(connection, &actor.company_id, &draft.id, attachment_id).await?
    } else {
        None
    };
    match expense_payment_revoke_decision(
        read_only,
        expense,
        draft,
        &payers,
        &actor.user_id,
        expense_id,
        link.as_ref(),
    ) {
        ExpensePaymentRevokeDecision::Ready => {}
        ExpensePaymentRevokeDecision::Denied(error) => return Err(error.into()),
    }

    evaluate_payment_guards(connection, ports, actor, expense, now).await?;
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION,
        guard_condition(PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION),
        &[
            Value::String(draft.id.clone()),
            Value::Number(expected_version.into()),
        ],
    )
    .await?;
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_PAYMENT_SLIP_OWNER,
        guard_condition(PP_GUARD_EXPENSE_PAYMENT_SLIP_OWNER),
        &[
            Value::String(attachment_id.to_owned()),
            Value::String(draft.id.clone()),
        ],
    )
    .await?;
    if let Some(canonical) = &link {
        evaluate_guard(
            connection,
            PP_GUARD_EXPENSE_PAYMENT_DRAFT_LINK,
            guard_condition(PP_GUARD_EXPENSE_PAYMENT_DRAFT_LINK),
            &[Value::String(canonical.id.clone())],
        )
        .await?;
    }
    ports
        .apply_slip_removal_effects(connection, actor, attachment_id, link.as_ref(), now)
        .await
        .map_err(PgTransactionError::from)?;

    let stmt = statement("pp_expense_payments_stmt_2")
        .expect("expense payments stmt 2 must be registered");
    sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
        .bind(now.get())
        .bind(&draft.id)
        .execute(&mut *connection)
        .await?;

    Ok(ExpensePaymentSaveOutcome {
        id: draft.id.clone(),
        version: expected_version + 1,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::expense_payment::{
        ExpensePaymentPorts, PreparedExpensePaymentEvidence, PreparedExpensePaymentSettlement,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection as _;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    const NOW: i64 = 1_768_478_400_000;

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor() -> ExpensePurchaseAuthorityActor {
        ExpensePurchaseAuthorityActor {
            user_id: "acct-user".into(),
            assignment_id: "a-acct".into(),
            role: "expense_actor".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-a".into()),
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
        }
    }

    fn expense() -> ExpenseRow {
        ExpenseRow {
            id: "exp-1".into(),
            company_id: "company".into(),
            request_kind: "expense".into(),
            payee_party_id: None,
            employee_id: Some("p-claim".into()),
            engagement_id: Some("e-claim".into()),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-a".into()),
            claimant_user_id: Some("claimant-user".into()),
            claimant_name: Some("Claimant".into()),
            legal_name: None,
            expense_date: Some("2026-01-10".into()),
            merchant: Some("Shop".into()),
            currency: Some("THB".into()),
            amount_minor: Some(10000),
            tax_minor: 0,
            category_account_id: Some("acct-exp".into()),
            receipt_reference: Some("R1".into()),
            business_purpose: "Purpose".into(),
            prepared_by: Some("preparer-user".into()),
            approved_by: Some("approver-user".into()),
            status: "posted".into(),
            workflow_version: 2,
            workflow_stage: "payment".into(),
            accounting_json: serde_json::json!({"preparedBy": "preparer-user"}),
            invoice_id: Some("inv-1".into()),
            journal_id: None,
            rejection_reason: None,
            reversal_journal_id: None,
            cancelled_at: None,
            submitted_at: None,
            posted_at: None,
            reimbursed_at: None,
            version: 5,
            created_by: "creator-user".into(),
            created_at: 0,
            updated_at: 0,
        }
    }

    fn draft() -> ExpensePaymentDraft {
        ExpensePaymentDraft {
            id: "draft-1".into(),
            expense_id: "exp-1".into(),
            company_id: "company".into(),
            created_by: "acct-user".into(),
            payment_date: None,
            amount_minor: None,
            reference: None,
            status: "draft".into(),
            payment_id: None,
            version: 1,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn save_input() -> ExpensePaymentSaveInput {
        ExpensePaymentSaveInput {
            expected_version: 1,
            date: "2026-01-20".into(),
            amount: "50.00".into(),
            reference: "REF-1".into(),
        }
    }

    const STAFF_CONDITION: &str = "EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND user_id=? AND company_id=? AND valid_from<=? AND valid_until>?)";

    #[derive(Default)]
    struct StubPorts {
        payers: Vec<String>,
        modes: Option<(bool, bool)>,
        removals: Arc<Mutex<Vec<(String, bool)>>>,
        evidence_calls: AtomicUsize,
    }

    impl ExpensePaymentPorts for StubPorts {
        fn payers<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _expense: &'a ExpenseRow,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            Box::pin(async move { Ok(self.payers.clone()) })
        }

        fn staff_guard_condition(&self) -> Option<String> {
            Some(STAFF_CONDITION.into())
        }

        fn slip_modes(&self) -> Option<(bool, bool)> {
            self.modes
        }

        fn prepare_payment_evidence<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a ExpensePurchaseAuthorityActor,
            _draft_id: &'a str,
            _expected_version: i64,
            _key: &'a str,
            _binding_type: &'static str,
        ) -> PgWorkFuture<'a, Option<PreparedExpensePaymentEvidence>, BusinessError> {
            Box::pin(async move {
                self.evidence_calls.fetch_add(1, Ordering::SeqCst);
                Ok(None)
            })
        }

        fn prepare_invoice_settlement<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a ExpensePurchaseAuthorityActor,
            _invoice_id: &'a str,
            _invoice_version: i64,
            _expense: &'a ExpenseRow,
            _input: &'a crate::adapters::expense_payment::ExpensePaymentConfirmInput,
            _key: &'a str,
        ) -> PgWorkFuture<'a, PreparedExpensePaymentSettlement, BusinessError> {
            Box::pin(async move { Err(port_unavailable().into()) })
        }

        fn notify_payment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
            _claimant_user_id: &'a str,
            _expense_id: &'a str,
            _version: i64,
            _message: &'static str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Ok(()) })
        }
    }

    impl ExpensePaymentSavePorts for StubPorts {
        fn apply_slip_removal_effects<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a ExpensePurchaseAuthorityActor,
            attachment_id: &'a str,
            canonical: Option<&'a ExpensePaymentLinkFact>,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.removals
                    .lock()
                    .unwrap()
                    .push((attachment_id.to_owned(), canonical.is_some()));
                Ok(())
            })
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(error) => {
                panic!("business error must stay business: {error:?}")
            }
        }
    }

    #[test]
    fn pure_save_and_revoke_decisions_match_retained_codes() {
        let payers = vec!["acct-user".to_owned()];
        assert!(matches!(
            expense_payment_save_decision(
                &expense(),
                &draft(),
                &payers,
                "acct-user",
                "exp-1",
                "50.00",
                10000
            ),
            ExpensePaymentSaveDecision::Ready { amount_minor: 5000 }
        ));
        // Treasury gate precedes mismatch and amount.
        let denied = match expense_payment_save_decision(
            &expense(),
            &draft(),
            &[],
            "acct-user",
            "other",
            "99999.00",
            0,
        ) {
            ExpensePaymentSaveDecision::Denied(error) => error,
            ExpensePaymentSaveDecision::Ready { .. } => panic!("must deny"),
        };
        assert_eq!(denied.code, "TREASURY_REQUIRED");
        assert_eq!(
            denied.message,
            "An independent Treasury operator must prepare this payment."
        );
        let denied = match expense_payment_save_decision(
            &expense(),
            &draft(),
            &payers,
            "acct-user",
            "other",
            "1.00",
            10000,
        ) {
            ExpensePaymentSaveDecision::Denied(error) => error,
            ExpensePaymentSaveDecision::Ready { .. } => panic!("must deny"),
        };
        assert_eq!(denied.code, "PAYMENT_DRAFT_NOT_FOUND");
        assert_eq!(denied.kind, FailureKind::NotFound);
        for amount in ["0.00", "100.01"] {
            let denied = match expense_payment_save_decision(
                &expense(),
                &draft(),
                &payers,
                "acct-user",
                "exp-1",
                amount,
                10000,
            ) {
                ExpensePaymentSaveDecision::Denied(error) => error,
                ExpensePaymentSaveDecision::Ready { .. } => panic!("must deny: {amount}"),
            };
            assert_eq!(denied.code, "PAYMENT_AMOUNT_INVALID", "{amount}");
            assert_eq!(denied.kind, FailureKind::InvalidInput);
        }

        // Revoke: read-only precedes everything else.
        let denied = match expense_payment_revoke_decision(
            true,
            &expense(),
            &draft(),
            &[],
            "acct-user",
            "other",
            None,
        ) {
            ExpensePaymentRevokeDecision::Denied(error) => error,
            ExpensePaymentRevokeDecision::Ready => panic!("must deny"),
        };
        assert_eq!(denied.code, "ATTACHMENTS_READ_ONLY");
        assert_eq!(denied.kind, FailureKind::Unavailable);
        let bound = ExpensePaymentLinkFact {
            id: "link-1".into(),
            state: "bound".into(),
            set_id: "set-1".into(),
        };
        let denied = match expense_payment_revoke_decision(
            false,
            &expense(),
            &draft(),
            &payers,
            "acct-user",
            "exp-1",
            Some(&bound),
        ) {
            ExpensePaymentRevokeDecision::Denied(error) => error,
            ExpensePaymentRevokeDecision::Ready => panic!("must deny"),
        };
        assert_eq!(denied.code, "BOUND_ATTACHMENT_IMMUTABLE");
        assert_eq!(denied.kind, FailureKind::Conflict);
        assert!(matches!(
            expense_payment_revoke_decision(
                false,
                &expense(),
                &draft(),
                &payers,
                "acct-user",
                "exp-1",
                None
            ),
            ExpensePaymentRevokeDecision::Ready
        ));
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-a','department','dept-a','Department A','company','branch-1');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','expense_actor','Expense Actor',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','expense_actor',1,'[\"expense.prepare\",\"expense.pay\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-acct','acct-user','company','Accountant','TH','active',1,'system',0,0),\
             ('p-claim','claimant-user','company','Claimant','TH','active',1,'system',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-acct','acct-user','expense_actor','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,level_id,position_id) VALUES \
             ('e-claim','p-claim','company','branch-1','dept-a','employee','salaried','active','2020-01-01',NULL,NULL,'Claimant','THB',1,'system',0,0,NULL,NULL);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart','company','Chart','THB','system',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES \
             ('acct-exp','chart','company','5100','Expense','expense','THB',0,0),\
             ('acct-cash','chart','company','1000','Cash','asset','THB',0,0);\
             INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES \
             ('company','chart','THB','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp');\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','supplier','S-1','Supplier','THB',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,source_id,status,version,created_by,created_at,updated_at) VALUES \
             ('inv-1','company','party-1','payable','INV-1','2026-01-10','2026-02-10','THB',10000,0,10000,'acct-cash','acct-exp','expense_claim','exp-1','posted',5,'creator',0,0);\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,branch_id,department_id,claimant_user_id,claimant_name,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,prepared_by,approved_by,status,workflow_version,workflow_stage,version,created_by,created_at,updated_at,accounting_json,invoice_id) VALUES \
             ('exp-1','company','p-claim','e-claim','branch-1','dept-a','claimant-user','Claimant','2026-01-10','Shop','THB',10000,0,'acct-exp','R1','Purpose','preparer-user','approver-user','posted',2,'payment',5,'creator-user',0,0,'{\"preparedBy\":\"preparer-user\"}','inv-1');\
             INSERT INTO expense_payment_drafts(id,expense_id,company_id,created_by,created_at,updated_at,status,version) VALUES \
             ('draft-1','exp-1','company','acct-user',0,0,'draft',1);\
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) VALUES \
             ('up-1','expense_payment','draft-1','payment_slip','slip.png','image/png',100,'stage-1','ready','acct-user',9999999999999,0,0),\
             ('up-2','expense_payment','draft-1','payment_slip','slip2.png','image/png',100,'stage-2','ready','acct-user',9999999999999,0,0);\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,legal_hold,created_at,revoked_at,company_id,source_state) VALUES \
             ('att-1','up-1','expense_payment','draft-1','payment_slip','key-1',1,'slip.png','image/png',100,'sum-1','acct-user',0,0,NULL,'company','available'),\
             ('att-2','up-2','expense_payment','draft-1','payment_slip','key-2',1,'slip2.png','image/png',100,'sum-2','acct-user',0,0,NULL,'company','available');\
             INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,retention_policy_key,retention_policy_version,retain_until,destruction_mode,required_count,max_files,state,created_by,created_at,updated_at,bound_at,bound_command_id) VALUES \
             ('set-1','company','branch-1','dept-a','expense_payment','draft-1','action','legacy-upload-adapter','payment_slip',1,1,'internal','{}','retain-1',1,NULL,NULL,1,10,'draft','acct-user',0,0,NULL,NULL);\
             INSERT INTO attachment_links(id,set_id,attachment_id,upload_intent_id,caption,state,supersedes_link_id,created_by,created_at,expires_at,bound_at,binding_type,binding_id,withdrawn_at,withdrawn_by,withdrawal_reason) VALUES \
             ('link-bound','set-1','att-1','up-1','', 'bound',NULL,'acct-user',0,9999999999999,NULL,'payment_slip','draft-1',NULL,NULL,NULL),\
             ('link-draft','set-1','att-2','up-2','', 'draft',NULL,'acct-user',0,9999999999999,NULL,'payment_slip','draft-1',NULL,NULL,NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn draft_save_and_slip_revoke_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let ports = StubPorts {
                payers: vec!["acct-user".into()],
                modes: Some((false, false)),
                ..Default::default()
            };

            // Save happy (legacy slip modes): draft fields written,
            // version+1, evidence port consulted once.
            let mut tx = connection.begin().await.unwrap();
            let outcome = save_expense_payment(&mut tx, &ports, &actor(), &expense(), &draft(), 10000, &save_input(), "exp-1", "key-1", now())
                .await
                .unwrap();
            assert_eq!(outcome, ExpensePaymentSaveOutcome { id: "draft-1".into(), version: 2 });
            let saved: (Option<String>, Option<i64>, Option<String>, i64) = sqlx::query_as(
                "SELECT payment_date,amount_minor,reference,version FROM expense_payment_drafts WHERE id='draft-1'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(saved, (Some("2026-01-20".into()), Some(5000), Some("REF-1".into()), 2));
            assert_eq!(ports.evidence_calls.load(Ordering::SeqCst), 1);
            tx.rollback().await.unwrap();

            // Amount above outstanding denies before guards/writes.
            let mut tx = connection.begin().await.unwrap();
            let mut over = save_input();
            over.amount = "200.00".into();
            let error = business(
                save_expense_payment(&mut tx, &ports, &actor(), &expense(), &draft(), 10000, &over, "exp-1", "key-2", now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "PAYMENT_AMOUNT_INVALID");
            tx.rollback().await.unwrap();

            // Stale draft version denies EXPENSE_CHANGED.
            let mut tx = connection.begin().await.unwrap();
            let mut stale = save_input();
            stale.expected_version = 99;
            let error = business(
                save_expense_payment(&mut tx, &ports, &actor(), &expense(), &draft(), 10000, &stale, "exp-1", "key-3", now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "EXPENSE_CHANGED");
            tx.rollback().await.unwrap();

            // Revoke happy (legacy modes): slip-owner guard passes,
            // effects hook runs without canonical link, draft bumps.
            let mut tx = connection.begin().await.unwrap();
            let outcome = revoke_expense_payment_slip(&mut tx, &ports, &actor(), &expense(), &draft(), "att-1", 1, "exp-1", now())
                .await
                .unwrap();
            assert_eq!(outcome, ExpensePaymentSaveOutcome { id: "draft-1".into(), version: 2 });
            assert_eq!(ports.removals.lock().unwrap().as_slice(), [("att-1".to_owned(), false)]);
            tx.rollback().await.unwrap();

            // Read-only rollback posture denies first.
            let mut tx = connection.begin().await.unwrap();
            let read_only_ports = StubPorts {
                payers: vec!["acct-user".into()],
                modes: Some((true, true)),
                ..Default::default()
            };
            let error = business(
                revoke_expense_payment_slip(&mut tx, &read_only_ports, &actor(), &expense(), &draft(), "att-1", 1, "exp-1", now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "ATTACHMENTS_READ_ONLY");
            assert_eq!(error.kind, FailureKind::Unavailable);
            tx.rollback().await.unwrap();

            // Bound canonical link is immutable (readable modes).
            let mut tx = connection.begin().await.unwrap();
            let readable_ports = StubPorts {
                payers: vec!["acct-user".into()],
                modes: Some((true, false)),
                ..Default::default()
            };
            let error = business(
                revoke_expense_payment_slip(&mut tx, &readable_ports, &actor(), &expense(), &draft(), "att-1", 1, "exp-1", now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "BOUND_ATTACHMENT_IMMUTABLE");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.rollback().await.unwrap();

            // Draft-state link revokes through the canonical path.
            let mut tx = connection.begin().await.unwrap();
            let outcome = revoke_expense_payment_slip(&mut tx, &readable_ports, &actor(), &expense(), &draft(), "att-2", 1, "exp-1", now())
                .await
                .unwrap();
            assert_eq!(outcome.version, 2);
            assert_eq!(ports.removals.lock().unwrap().as_slice(), [("att-1".to_owned(), false), ("att-2".to_owned(), true)]);
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
