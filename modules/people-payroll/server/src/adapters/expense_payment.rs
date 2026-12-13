//! Owner-local expense payment prepare/confirm port prep:
//! Rust port of retained TS `createExpensePayment` /
//! `confirmExpensePayment` (`application/expense-commands.ts`
//! payment branches + `adapters/expense-payments.ts`
//! `preparePayment`/`prepareConfirmation`), following the landed
//! submit/cancel/accounting precedents.
//!
//! Retained order, mirrored exactly:
//! * **Prepare**: v2 + `payment` stage + actor in live payer
//!   roster (else `403 TREASURY_REQUIRED`), then payment guards
//!   (staff, stage, treasury authority, independence), claim
//!   version guard, and `pp_expense_payments_stmt_3` draft insert
//!   (`expense-payment-${key}`). Outcome version stays
//!   `expectedVersion` (retained mutation result), exactly as TS.
//! * **Confirm**: editable treasury gate via the landed
//!   `expense_payment_treasury_gate` (draft status + payment
//!   stage + payer roster; else `403 TREASURY_REQUIRED`), then
//!   expense-id mismatch (`404 PAYMENT_DRAFT_NOT_FOUND`), claim
//!   invoice payable read (`409 EXPENSE_PAYABLE_REQUIRED`),
//!   payment-evidence preparation + slip presence
//!   (`422 PAYMENT_SLIP_REQUIRED`), invoice settlement via the
//!   bound commerce port, payment guards, draft company-version
//!   guard, slip-exists guard (v1/v2 by attachments readability;
//!   skipped when binding evidence was prepared, as retained),
//!   unique-slip guard (v1 / v2-bound / v2-draft by readability +
//!   read-only), settlement steps, evidence steps,
//!   `pp_expense_payments_stmt_4`, and claimant notification.
//!
//! Guards evaluate immediately in staged order from registered
//! plans (denial `EXPENSE_CHANGED`, the submit/cancel/accounting
//! staged-guard equivalent). Replay, the purchased-command
//! wrapper, ledger commit and receipt writing stay composition
//! duties. The treasury roster, invoice settlement, payment
//! evidence binding and notification are composition-bound ports
//! with fail-loud defaults; no SQL is retyped here beyond the
//! registered-plan renumbering precedent.
use crate::adapters::expense_accounting::parse_tax_minor;
use crate::adapters::expense_attachment_read::expense_payment_treasury_gate;
use crate::adapters::expense_route::ExpensePurchaseAuthorityActor;
use crate::adapters::native_command_sql::statement;
use crate::adapters::native_guard_sql::{
    PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION, PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION,
    PP_GUARD_EXPENSE_PAYMENT_INDEPENDENT, PP_GUARD_EXPENSE_PAYMENT_SLIP_EXISTS_V1,
    PP_GUARD_EXPENSE_PAYMENT_SLIP_EXISTS_V2, PP_GUARD_EXPENSE_PAYMENT_STAGE,
    PP_GUARD_EXPENSE_PAYMENT_TREASURY, PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V1,
    PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V2_BOUND, PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V2_DRAFT,
    guard_statement,
};
use crate::adapters::native_read_sql::{
    RD_EXPENSE_PAYMENT_CLAIM_INVOICE, RD_EXPENSE_PAYMENT_SLIP_PRESENCE,
    RD_EXPENSE_PAYMENT_SLIP_PRESENCE_LEGACY, read_statement,
};
use crate::domain::expense::{ExpensePaymentDraft, ExpenseRow};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Retained confirm input (TS `expensePaymentSchema` fields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpensePaymentConfirmInput {
    pub expected_version: i64,
    pub date: String,
    pub amount: String,
    pub reference: String,
}

/// One planned guard assertion returned by the evidence port
/// (rendered `command_assertions` insert + ordered binds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedGuardAssertion {
    pub kind: &'static str,
    pub step: &'static str,
    pub sql: String,
    pub values: Vec<Value>,
}

/// One planned statement (settlement/evidence steps) executed
/// verbatim, in order, on the caller's connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedExpensePaymentStep {
    pub sql: String,
    pub values: Vec<Value>,
}

/// Invoice-settlement preparation returned by the bound commerce
/// port (retained `prepareInvoiceSettlement` result + steps).
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedExpensePaymentSettlement {
    pub payment_id: String,
    pub outstanding_minor: i64,
    pub steps: Vec<PlannedExpensePaymentStep>,
    pub result: Value,
}

/// Payment-evidence binding preparation returned by the bound
/// files port (retained `preparePaymentEvidence` guards/steps).
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedExpensePaymentEvidence {
    pub guards: Vec<PlannedGuardAssertion>,
    pub steps: Vec<PlannedExpensePaymentStep>,
}

/// Composition-bound companions for the payment arms. Every
/// default fails loud.
pub trait ExpensePaymentPorts: Sync {
    /// Live payer roster for the expense (retained `expensePayers`:
    /// treasury role users minus claimant/creator/preparer/
    /// accounting preparer/approved people).
    fn payers<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _expense: &'a ExpenseRow,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        Box::pin(async move { Err(port_unavailable().into()) })
    }

    /// Staff-assignment guard condition text (identity-owned
    /// `pc_staff_person_assignment_guard` registry plan).
    fn staff_guard_condition(&self) -> Option<String> {
        None
    }

    /// Attachments feature verdicts `(readable, read_only)` from
    /// the files owner (`attachmentsV2Readable` /
    /// `attachmentsV2ReadOnly`); selects slip-exists/unique guard
    /// variants and the presence plan, exactly as TS.
    fn slip_modes(&self) -> Option<(bool, bool)> {
        None
    }

    /// Payment-evidence binding preparation (files owner);
    /// `binding_type` is `expense_payment_preparation` or
    /// `expense_payment_confirmation` per arm.
    fn prepare_payment_evidence<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a ExpensePurchaseAuthorityActor,
        _draft_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
        _binding_type: &'static str,
    ) -> PgWorkFuture<'a, Option<PreparedExpensePaymentEvidence>, BusinessError> {
        Box::pin(async move { Err(port_unavailable().into()) })
    }

    /// Invoice settlement preparation (commerce owner):
    /// `prepareInvoiceSettlement(actor, invoice, expense,
    /// {...input, expectedVersion: invoice.version,
    /// attachmentSetIds: []}, key)`.
    fn prepare_invoice_settlement<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a ExpensePurchaseAuthorityActor,
        _invoice_id: &'a str,
        _invoice_version: i64,
        _expense: &'a ExpenseRow,
        _input: &'a ExpensePaymentConfirmInput,
        _key: &'a str,
    ) -> PgWorkFuture<'a, PreparedExpensePaymentSettlement, BusinessError> {
        Box::pin(async move { Err(port_unavailable().into()) })
    }

    /// Claimant notification (operations owner), retained message
    /// selected by the caller from `outstanding_minor`.
    #[allow(clippy::too_many_arguments)]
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
        Box::pin(async move { Err(port_unavailable().into()) })
    }
}

fn port_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_PAYMENT_PORT_UNAVAILABLE",
        "The expense payment composition ports are unavailable.",
    )
}

/// Pure prepare gate (retained `createExpensePayment`): v2 +
/// `payment` stage + actor in the payer roster.
#[derive(Clone, Debug, PartialEq)]
pub enum ExpensePaymentPrepareDecision {
    Ready,
    Denied(BusinessError),
}

pub fn expense_payment_prepare_decision(
    row: &ExpenseRow,
    payers: &[String],
    user_id: &str,
) -> ExpensePaymentPrepareDecision {
    if row.workflow_version != 2
        || row.workflow_stage != "payment"
        || !payers.iter().any(|payer| payer == user_id)
    {
        return ExpensePaymentPrepareDecision::Denied(BusinessError::new(
            FailureKind::Forbidden,
            "TREASURY_REQUIRED",
            "Only an independent Treasury operator can record this payment.",
        ));
    }
    ExpensePaymentPrepareDecision::Ready
}

/// Pure confirm gates in retained order: editable treasury gate
/// first (landed `expense_payment_treasury_gate`: draft status +
/// payment stage + payer roster), then the optional expense-id
/// mismatch (`404 PAYMENT_DRAFT_NOT_FOUND`).
#[derive(Clone, Debug, PartialEq)]
pub enum ExpensePaymentConfirmDecision {
    Ready,
    Denied(BusinessError),
}

pub fn expense_payment_confirm_decision(
    expense: &ExpenseRow,
    draft: &ExpensePaymentDraft,
    payers: &[String],
    user_id: &str,
    expense_id: Option<&str>,
) -> ExpensePaymentConfirmDecision {
    if !expense_payment_treasury_gate(draft, expense, payers, user_id) {
        return ExpensePaymentConfirmDecision::Denied(BusinessError::new(
            FailureKind::Forbidden,
            "TREASURY_REQUIRED",
            "An independent Treasury operator must prepare this payment.",
        ));
    }
    if let Some(expected) = expense_id {
        if expense.id != expected {
            return ExpensePaymentConfirmDecision::Denied(BusinessError::new(
                FailureKind::NotFound,
                "PAYMENT_DRAFT_NOT_FOUND",
                "Payment evidence does not belong to this claim.",
            ));
        }
    }
    ExpensePaymentConfirmDecision::Ready
}

/// Retained prepare outcome (`{id, draftId, version}` mutation
/// result; version stays `expectedVersion`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePaymentPrepareOutcome {
    pub id: String,
    pub draft_id: String,
    pub version: i64,
}

/// Retained confirm outcome (`{...prepared.result, id, draftId,
/// version}`; settlement result carried verbatim).
#[derive(Clone, Debug, PartialEq)]
pub struct ExpensePaymentConfirmOutcome {
    pub id: String,
    pub draft_id: String,
    pub version: i64,
    pub payment_id: String,
    pub outstanding_minor: i64,
    pub settlement_result: Value,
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

fn bind_value<'a>(query: BoundQuery<'a>, value: &Value) -> BoundQuery<'a> {
    match value {
        Value::String(text) => query.bind(text.clone()),
        Value::Number(number) => query.bind(number.as_i64().unwrap_or_default()),
        Value::Bool(flag) => query.bind(*flag),
        Value::Null => query.bind(Option::<String>::None),
        other => query.bind(other.to_string()),
    }
}

fn bind_values<'a>(mut query: BoundQuery<'a>, values: &[Value]) -> BoundQuery<'a> {
    for value in values {
        query = bind_value(query, value);
    }
    query
}

/// Evaluate one registered guard condition verbatim; denial is
/// `EXPENSE_CHANGED` (submit/cancel/accounting equivalent).
pub(crate) async fn evaluate_guard(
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

pub(crate) async fn execute_planned_step(
    connection: &mut PgConnection,
    step: &PlannedExpensePaymentStep,
) -> TxResult<()> {
    let query = bind_values(
        sqlx::query(sqlx::AssertSqlSafe(step.sql.clone())),
        &step.values,
    );
    query.execute(&mut *connection).await?;
    Ok(())
}

pub(crate) async fn execute_planned_guard(
    connection: &mut PgConnection,
    guard: &PlannedGuardAssertion,
) -> TxResult<()> {
    let query = bind_values(
        sqlx::query(sqlx::AssertSqlSafe(guard.sql.clone())),
        &guard.values,
    );
    query.execute(&mut *connection).await?;
    Ok(())
}

/// Retained `paymentGuards` in staged order: staff assignment,
/// payment stage, treasury authority, independence.
pub(crate) async fn evaluate_payment_guards<P: ExpensePaymentPorts>(
    connection: &mut PgConnection,
    ports: &P,
    actor: &ExpensePurchaseAuthorityActor,
    expense: &ExpenseRow,
    now: TimestampMillis,
) -> TxResult<()> {
    let staff_condition = ports
        .staff_guard_condition()
        .ok_or_else(|| PgTransactionError::from(port_unavailable()))?;
    let now_ms = now.get();
    evaluate_guard(
        connection,
        "pc_staff_person_assignment_guard",
        &staff_condition,
        &[
            Value::String(actor.user_id.clone()),
            Value::String(actor.company_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(actor.company_id.clone()),
            Value::Number(now_ms.into()),
            Value::Number(now_ms.into()),
        ],
    )
    .await?;
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_PAYMENT_STAGE,
        guard_condition(PP_GUARD_EXPENSE_PAYMENT_STAGE),
        &[
            Value::String(expense.id.clone()),
            Value::String(actor.company_id.clone()),
        ],
    )
    .await?;
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_PAYMENT_TREASURY,
        guard_condition(PP_GUARD_EXPENSE_PAYMENT_TREASURY),
        &[
            Value::String(actor.assignment_id.clone()),
            Value::String(actor.company_id.clone()),
            Value::Number(now_ms.into()),
            Value::Number(now_ms.into()),
            expense
                .branch_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
            expense
                .department_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        ],
    )
    .await?;
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_PAYMENT_INDEPENDENT,
        guard_condition(PP_GUARD_EXPENSE_PAYMENT_INDEPENDENT),
        &[
            Value::String(expense.id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(expense.id.clone()),
            Value::String(actor.company_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(expense.id.clone()),
        ],
    )
    .await?;
    Ok(())
}

/// Prepare an expense payment draft in retained effect order:
/// payer gate → payment guards → claim-version guard →
/// `pp_expense_payments_stmt_3` insert. Replay and ledger commit
/// stay composition duties.
pub async fn prepare_expense_payment<P: ExpensePaymentPorts>(
    connection: &mut PgConnection,
    ports: &P,
    actor: &ExpensePurchaseAuthorityActor,
    row: &ExpenseRow,
    expected_version: i64,
    key: &str,
    now: TimestampMillis,
) -> TxResult<ExpensePaymentPrepareOutcome> {
    let payers = ports.payers(connection, row, now).await?;
    match expense_payment_prepare_decision(row, &payers, &actor.user_id) {
        ExpensePaymentPrepareDecision::Ready => {}
        ExpensePaymentPrepareDecision::Denied(error) => return Err(error.into()),
    }
    evaluate_payment_guards(connection, ports, actor, row, now).await?;
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION,
        guard_condition(PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION),
        &[
            Value::String(row.id.clone()),
            Value::String(actor.company_id.clone()),
            Value::Number(expected_version.into()),
        ],
    )
    .await?;
    let draft_id = format!("expense-payment-{key}");
    let stmt = statement("pp_expense_payments_stmt_3")
        .expect("expense payments stmt 3 must be registered");
    sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
        .bind(&draft_id)
        .bind(&row.id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(now.get())
        .bind(now.get())
        .execute(&mut *connection)
        .await?;
    Ok(ExpensePaymentPrepareOutcome {
        id: row.id.clone(),
        draft_id,
        version: expected_version,
    })
}

/// Confirm an expense payment in retained effect order (see
/// module docs). Replay, the purchased-command wrapper and ledger
/// commit stay composition duties.
#[allow(clippy::too_many_arguments)]
pub async fn confirm_expense_payment<P: ExpensePaymentPorts>(
    connection: &mut PgConnection,
    ports: &P,
    actor: &ExpensePurchaseAuthorityActor,
    expense: &ExpenseRow,
    draft: &ExpensePaymentDraft,
    input: &ExpensePaymentConfirmInput,
    key: &str,
    expense_id: Option<&str>,
    now: TimestampMillis,
) -> TxResult<ExpensePaymentConfirmOutcome> {
    let payers = ports.payers(connection, expense, now).await?;
    match expense_payment_confirm_decision(expense, draft, &payers, &actor.user_id, expense_id) {
        ExpensePaymentConfirmDecision::Ready => {}
        ExpensePaymentConfirmDecision::Denied(error) => return Err(error.into()),
    }

    // Claim payable invoice (retained read, binds
    // [invoice_id, company_id, expense_id]).
    let invoice_statement = read_statement(RD_EXPENSE_PAYMENT_CLAIM_INVOICE)
        .expect("expense payment claim invoice plan must be registered");
    assert_eq!(invoice_statement.bind_count, 3);
    let invoice_row = sqlx::query(sqlx::AssertSqlSafe(numbered(invoice_statement.sql)))
        .bind(expense.invoice_id.as_deref())
        .bind(&actor.company_id)
        .bind(&expense.id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(invoice_row) = invoice_row else {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "EXPENSE_PAYABLE_REQUIRED",
            "The approved expense payable is unavailable.",
        )
        .into());
    };
    let invoice_id: String = invoice_row.try_get("id")?;
    let invoice_version: i64 = invoice_row.try_get("version")?;

    // Payment evidence + slip presence gate.
    let evidence = ports
        .prepare_payment_evidence(
            connection,
            actor,
            &draft.id,
            draft.version,
            key,
            "expense_payment_confirmation",
        )
        .await?;
    let (readable, read_only) = ports
        .slip_modes()
        .ok_or_else(|| PgTransactionError::from(port_unavailable()))?;
    if evidence.is_none() {
        let presence_kind = if readable {
            RD_EXPENSE_PAYMENT_SLIP_PRESENCE
        } else {
            RD_EXPENSE_PAYMENT_SLIP_PRESENCE_LEGACY
        };
        let presence = read_statement(presence_kind)
            .expect("expense payment slip presence plan must be registered");
        let has_slip: bool = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
            "SELECT ({})",
            numbered(presence.sql)
        )))
        .bind(&draft.id)
        .fetch_one(&mut *connection)
        .await?;
        if !has_slip {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "PAYMENT_SLIP_REQUIRED",
                "Attach the real bank payment slip before confirming.",
            )
            .into());
        }
    }

    // Invoice settlement preparation (amount validation mirrors
    // retained decimalToMinor at stmt bind time below).
    let amount_minor = parse_tax_minor(&input.amount)?;
    let settlement = ports
        .prepare_invoice_settlement(
            connection,
            actor,
            &invoice_id,
            invoice_version,
            expense,
            input,
            key,
        )
        .await
        .map_err(PgTransactionError::from)?;

    // Staged order: payment guards, evidence guards, draft version,
    // slip guards, settlement steps, evidence steps, confirm stmt.
    evaluate_payment_guards(connection, ports, actor, expense, now).await?;
    if let Some(evidence) = &evidence {
        for guard in &evidence.guards {
            execute_planned_guard(connection, guard).await?;
        }
    }
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION,
        guard_condition(PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION),
        &[
            Value::String(draft.id.clone()),
            Value::String(actor.company_id.clone()),
            Value::Number(input.expected_version.into()),
        ],
    )
    .await?;
    if evidence.is_none() {
        let slip_kind = if readable {
            PP_GUARD_EXPENSE_PAYMENT_SLIP_EXISTS_V2
        } else {
            PP_GUARD_EXPENSE_PAYMENT_SLIP_EXISTS_V1
        };
        evaluate_guard(
            connection,
            slip_kind,
            guard_condition(slip_kind),
            &[Value::String(draft.id.clone())],
        )
        .await?;
    }
    let unique_kind = if readable {
        if read_only {
            PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V2_BOUND
        } else {
            PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V2_DRAFT
        }
    } else {
        PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V1
    };
    evaluate_guard(
        connection,
        unique_kind,
        guard_condition(unique_kind),
        &[
            Value::String(actor.company_id.clone()),
            Value::String(draft.id.clone()),
        ],
    )
    .await?;
    for step in &settlement.steps {
        execute_planned_step(connection, step).await?;
    }
    if let Some(evidence) = &evidence {
        for step in &evidence.steps {
            execute_planned_step(connection, step).await?;
        }
    }

    let stmt = statement("pp_expense_payments_stmt_4")
        .expect("expense payments stmt 4 must be registered");
    sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
        .bind(&settlement.payment_id)
        .bind(&input.date)
        .bind(amount_minor)
        .bind(&input.reference)
        .bind(now.get())
        .bind(&draft.id)
        .execute(&mut *connection)
        .await?;

    let message: &'static str = if settlement.outstanding_minor == 0 {
        "Your expense has been paid in full"
    } else {
        "A partial expense payment was recorded"
    };
    ports
        .notify_payment(
            connection,
            &actor.company_id,
            expense.branch_id.as_deref(),
            expense.department_id.as_deref(),
            expense.claimant_user_id.as_deref().unwrap_or_default(),
            &expense.id,
            expense.version + 1,
            message,
        )
        .await
        .map_err(PgTransactionError::from)?;

    Ok(ExpensePaymentConfirmOutcome {
        id: expense.id.clone(),
        draft_id: draft.id.clone(),
        version: input.expected_version + 1,
        payment_id: settlement.payment_id,
        outstanding_minor: settlement.outstanding_minor,
        settlement_result: settlement.result,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::domain::expense::ExpensePaymentDraft;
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
            accounting_json: serde_json::json!({"preparedBy": "acct-user"}),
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

    fn confirm_input() -> ExpensePaymentConfirmInput {
        ExpensePaymentConfirmInput {
            expected_version: 1,
            date: "2026-01-20".into(),
            amount: "100.00".into(),
            reference: "REF-1".into(),
        }
    }

    const STAFF_CONDITION: &str = "EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND user_id=? AND company_id=? AND valid_from<=? AND valid_until>?)";

    #[derive(Default)]
    struct StubPorts {
        payers: Vec<String>,
        evidence: Option<PreparedExpensePaymentEvidence>,
        settlement_steps: Vec<PlannedExpensePaymentStep>,
        notifications: Arc<Mutex<Vec<String>>>,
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
            Some((false, false))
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
                Ok(self.evidence.clone())
            })
        }

        fn prepare_invoice_settlement<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a ExpensePurchaseAuthorityActor,
            _invoice_id: &'a str,
            _invoice_version: i64,
            _expense: &'a ExpenseRow,
            _input: &'a ExpensePaymentConfirmInput,
            _key: &'a str,
        ) -> PgWorkFuture<'a, PreparedExpensePaymentSettlement, BusinessError> {
            Box::pin(async move {
                let mut steps = vec![PlannedExpensePaymentStep {
                    sql: "INSERT INTO finance_payments(id,company_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,created_by,created_at,updated_at) VALUES($1,$2,'payment','PAY-1',$3,'THB',10000,0,'acct-user',0,0)".into(),
                    values: vec![
                        Value::String("pay-1".into()),
                        Value::String("company".into()),
                        Value::String("2026-01-20".into()),
                    ],
                }];
                steps.extend(self.settlement_steps.clone());
                Ok(PreparedExpensePaymentSettlement {
                    payment_id: "pay-1".into(),
                    outstanding_minor: 0,
                    steps,
                    result: serde_json::json!({"paymentId": "pay-1", "outstandingMinor": 0}),
                })
            })
        }

        #[allow(clippy::too_many_arguments)]
        fn notify_payment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
            _claimant_user_id: &'a str,
            _expense_id: &'a str,
            _version: i64,
            message: &'static str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.notifications.lock().unwrap().push(message.to_owned());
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
    fn pure_prepare_and_confirm_decisions_match_retained_codes() {
        let payers = vec!["acct-user".to_owned()];
        assert!(matches!(
            expense_payment_prepare_decision(&expense(), &payers, "acct-user"),
            ExpensePaymentPrepareDecision::Ready
        ));
        let mut wrong_stage = expense();
        wrong_stage.workflow_stage = "gl_posting".into();
        let denied = match expense_payment_prepare_decision(&wrong_stage, &payers, "acct-user") {
            ExpensePaymentPrepareDecision::Denied(error) => error,
            ExpensePaymentPrepareDecision::Ready => panic!("must deny"),
        };
        assert_eq!(denied.code, "TREASURY_REQUIRED");
        assert_eq!(
            denied.message,
            "Only an independent Treasury operator can record this payment."
        );
        let denied = match expense_payment_prepare_decision(&expense(), &[], "acct-user") {
            ExpensePaymentPrepareDecision::Denied(error) => error,
            ExpensePaymentPrepareDecision::Ready => panic!("must deny"),
        };
        assert_eq!(denied.code, "TREASURY_REQUIRED");

        assert!(matches!(
            expense_payment_confirm_decision(&expense(), &draft(), &payers, "acct-user", None),
            ExpensePaymentConfirmDecision::Ready
        ));
        // Treasury gate precedes the expense-id mismatch (retained order).
        let denied = match expense_payment_confirm_decision(
            &expense(),
            &draft(),
            &[],
            "acct-user",
            Some("other"),
        ) {
            ExpensePaymentConfirmDecision::Denied(error) => error,
            ExpensePaymentConfirmDecision::Ready => panic!("must deny"),
        };
        assert_eq!(denied.code, "TREASURY_REQUIRED");
        assert_eq!(
            denied.message,
            "An independent Treasury operator must prepare this payment."
        );
        let denied = match expense_payment_confirm_decision(
            &expense(),
            &draft(),
            &payers,
            "acct-user",
            Some("other"),
        ) {
            ExpensePaymentConfirmDecision::Denied(error) => error,
            ExpensePaymentConfirmDecision::Ready => panic!("must deny"),
        };
        assert_eq!(denied.code, "PAYMENT_DRAFT_NOT_FOUND");
        assert_eq!(denied.kind, FailureKind::NotFound);
        // Non-draft status fails the treasury gate.
        let mut confirmed = draft();
        confirmed.status = "confirmed".into();
        assert!(matches!(
            expense_payment_confirm_decision(&expense(), &confirmed, &payers, "acct-user", None),
            ExpensePaymentConfirmDecision::Denied(ref error) if error.code == "TREASURY_REQUIRED"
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
             ('up-1','expense_payment','draft-1','payment_slip','slip.png','image/png',100,'stage-1','ready','acct-user',9999999999999,0,0);\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,legal_hold,created_at,revoked_at,company_id,source_state) VALUES \
             ('att-1','up-1','expense_payment','draft-1','payment_slip','key-1',1,'slip.png','image/png',100,'sum-1','acct-user',0,0,NULL,'company','available');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn payment_prepare_and_confirm_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let ports = StubPorts {
                payers: vec!["acct-user".into()],
                ..Default::default()
            };

            // Prepare happy: draft inserted with deterministic id.
            let mut tx = connection.begin().await.unwrap();
            let outcome = prepare_expense_payment(&mut tx, &ports, &actor(), &expense(), 5, "key-1", now())
                .await
                .unwrap();
            assert_eq!(outcome.draft_id, "expense-payment-key-1");
            assert_eq!(outcome.version, 5);
            let draft_count: i64 = sqlx::query_scalar("SELECT count(*) FROM expense_payment_drafts WHERE id='expense-payment-key-1'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(draft_count, 1);
            tx.rollback().await.unwrap();

            // Prepare wrong stage: TREASURY_REQUIRED before any guard/write.
            let mut tx = connection.begin().await.unwrap();
            let mut wrong = expense();
            wrong.workflow_stage = "accounts_review".into();
            let error = business(
                prepare_expense_payment(&mut tx, &ports, &actor(), &wrong, 5, "key-2", now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "TREASURY_REQUIRED");
            tx.rollback().await.unwrap();

            // Confirm happy: slip present (legacy plan), settlement
            // stub steps empty, stmt_4 confirms draft, notification sent.
            let mut tx = connection.begin().await.unwrap();
            let outcome = confirm_expense_payment(
                &mut tx,
                &ports,
                &actor(),
                &expense(),
                &draft(),
                &confirm_input(),
                "key-3",
                None,
                now(),
            )
            .await
            .unwrap();
            assert_eq!(outcome.payment_id, "pay-1");
            assert_eq!(outcome.version, 2);
            let confirmed: (String, Option<String>, Option<i64>, i64) = sqlx::query_as(
                "SELECT status,payment_id,amount_minor,version FROM expense_payment_drafts WHERE id='draft-1'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(confirmed, ("confirmed".into(), Some("pay-1".into()), Some(10000), 2));
            assert_eq!(
                ports.notifications.lock().unwrap().as_slice(),
                ["Your expense has been paid in full"]
            );
            tx.rollback().await.unwrap();

            // Stale draft version: draft-version guard denies.
            let mut tx = connection.begin().await.unwrap();
            let mut stale_input = confirm_input();
            stale_input.expected_version = 99;
            let error = business(
                confirm_expense_payment(&mut tx, &ports, &actor(), &expense(), &draft(), &stale_input, "key-4", None, now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "EXPENSE_CHANGED");
            tx.rollback().await.unwrap();

            // Missing slip: no attachment rows for a second draft id
            // -> PAYMENT_SLIP_REQUIRED after payable read.
            let mut tx = connection.begin().await.unwrap();
            let mut other_draft = draft();
            other_draft.id = "draft-2".into();
            let error = business(
                confirm_expense_payment(&mut tx, &ports, &actor(), &expense(), &other_draft, &confirm_input(), "key-5", None, now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "PAYMENT_SLIP_REQUIRED");
            tx.rollback().await.unwrap();

            // Non-payer: treasury gate denies before payable read.
            let mut tx = connection.begin().await.unwrap();
            let non_payer = StubPorts {
                payers: vec!["someone-else".into()],
                ..Default::default()
            };
            let error = business(
                confirm_expense_payment(&mut tx, &non_payer, &actor(), &expense(), &draft(), &confirm_input(), "key-6", None, now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "TREASURY_REQUIRED");
            tx.rollback().await.unwrap();

            // Missing payable invoice: EXPENSE_PAYABLE_REQUIRED.
            let mut tx = connection.begin().await.unwrap();
            let mut no_invoice = expense();
            no_invoice.invoice_id = None;
            let error = business(
                confirm_expense_payment(&mut tx, &ports, &actor(), &no_invoice, &draft(), &confirm_input(), "key-7", None, now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "EXPENSE_PAYABLE_REQUIRED");
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
