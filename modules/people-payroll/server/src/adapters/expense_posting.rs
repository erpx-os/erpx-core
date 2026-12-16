//! Owner-local GL posting + GL return port prep for expense
//! claims: Rust port of retained TS `postExpense`
//! (`application/expense-commands.ts` `createPostExpense` over
//! `application/expense-lifecycle.ts` `createPrepareExpensePosting`
//! and its staged `preparePosting` in `adapters/expenses.ts`)
//! and the GL-return arm of `createTransitionExpenseV2`
//! (`prepareGlReturn` in `adapters/expense-workflow.ts`),
//! following the landed submit/cancel/accounting arm precedents.
//!
//! Posting retained order, mirrored exactly:
//! 1. pure gates — v2: stage `gl_posting` + status `approved` +
//!    `can_post` (composition-resolved) else `403
//!    GL_POSTER_REQUIRED`; preparer same-person (composition-
//!    resolved) else `403 SELF_POST_FORBIDDEN` ("accounting
//!    preparer" message); period/entry match the approved
//!    accounting JSON else `422 APPROVED_ACCOUNTING_REQUIRED`.
//!    Legacy (non-v2): the legacy-poster port resolves the
//!    `expense.approve` holding-scope actor (default fail-loud),
//!    else `403 FINANCE_APPROVER_REQUIRED`. Then the
//!    prepare-posting violation: participant (creator/preparer/
//!    claimant) else `403 SELF_POST_FORBIDDEN` ("different
//!    finance approver" message), entry before expense date
//!    `422 POSTING_DATE_INVALID`.
//! 2. posting mapping read (`RD_EXPENSE_POSTING_MAPPING`
//!    verbatim: company, category account, currency) — absent
//!    `422 EXPENSE_MAPPING_REQUIRED`.
//! 3. staged guards in retained order, each evaluated verbatim
//!    immediately (the accounting arm's equivalent): approved
//!    version, independent claimant, expense account, receipt
//!    (v1/v2 by the caller's attachments flag), payee (supplier
//!    guard, or employee-party retain via port + employee-payee
//!    guard) — false is `EXPENSE_CHANGED`.
//! 4. finance journal preparation through the bound port
//!    (journal write stays finance/composition-owned; default
//!    fail-loud), payable invoice + posted money through the
//!    same port, in retained order.
//! 5. `pp_expenses_stmt_5` verbatim (posted/payment, invoice +
//!    journal ids, posted_at, version+1).
//!
//! GL return retained order: shared reason gate (`422
//! REASON_REQUIRED`, trimmed ≥3) → stage/status gate
//! (`gl_posting` + `approved`, else `409 EXPENSE_NOT_PENDING`)
//! → version guard (`PP_GUARD_EXPENSE_GL_RETURN_VERSION`) →
//! `pp_expense_workflow_stmt_4` verbatim (rejected/draft,
//! accounting cleared, approver cleared, reason) → creator
//! notification through the bound port.
//!
//! Command replay (`expense.post` / `expense.reject` at the GL
//! stage), the purchased-command wrapper and ledger commit stay
//! composition duties, as with submit/cancel/accounting.
//! Journal/invoice/money writes are finance effects: the port
//! below applies them on the caller's transaction in retained
//! order (the TS staged-statement model executed immediately,
//! the accounting arm's equivalent); unbound it fails loud
//! before any write.
use crate::adapters::native_command_sql::statement;
use crate::adapters::native_guard_sql::{
    PP_GUARD_EXPENSE_ACCOUNT, PP_GUARD_EXPENSE_APPROVED_VERSION, PP_GUARD_EXPENSE_EMPLOYEE_PAYEE,
    PP_GUARD_EXPENSE_GL_RETURN_VERSION, PP_GUARD_EXPENSE_INDEPENDENT_CLAIMANT,
    PP_GUARD_EXPENSE_PARTY_SUPPLIER, PP_GUARD_EXPENSE_RECEIPT_V1, PP_GUARD_EXPENSE_RECEIPT_V2,
    guard_statement,
};
use crate::adapters::native_read_sql::{RD_EXPENSE_POSTING_MAPPING, read_statement};
use crate::domain::expense::{ExpenseRow, changed};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Retained posting input (`expensePostSchema` fields;
/// composition validates shape upstream as TS zod did).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePostingInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
}

/// Legacy-poster facts the bound legacy-poster port resolves
/// (retained `requirePermission(actor, "expense.approve")`
/// plus the actor's branch/department scope).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyPosterFacts {
    pub has_expense_approve: bool,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// One journal line as retained decimal strings
/// (`minorToDecimal`, scale 2).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePostingJournalLine {
    pub account_id: String,
    pub debit: String,
    pub credit: String,
}

/// Journal preparation input (retained `prepareJournal` shape).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePostingJournalInput {
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub currency: String,
    pub memo: String,
    pub source_type: String,
    pub source_id: String,
    pub is_opening: bool,
    pub lines: Vec<ExpensePostingJournalLine>,
}

/// Employee-party retain input (retained `retainEmployeeParty`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePostingEmployeeParty {
    pub id: String,
    pub company_id: String,
    pub code: String,
    pub name: String,
    pub currency: String,
    pub person_id: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Payable-invoice write input (retained `postPayableInvoice`
/// fields).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePostingInvoiceInput {
    pub id: String,
    pub company_id: String,
    pub party_id: String,
    pub number: String,
    pub invoice_date: String,
    pub due_date: String,
    pub currency: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub outstanding_minor: i64,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub tax_account_id: String,
    pub expense_id: String,
    pub journal_id: String,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub posted_at: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Finance/composition-bound posting effects. Every method
/// defaults to fail-loud; composition binds the finance owner
/// effects (`prepareJournal`, `retainEmployeeParty`,
/// `postPayableInvoice`, `preparePostedMoney`) and the workflow
/// notification for the GL return.
pub trait ExpensePostingPorts: Send {
    fn prepare_journal<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor_user_id: &'a str,
        input: &'a ExpensePostingJournalInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        let _ = (connection, actor_user_id, input, key);
        Box::pin(async move { Err(port_unavailable().into()) })
    }

    fn retain_employee_party<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor_user_id: &'a str,
        party: &'a ExpensePostingEmployeeParty,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let _ = (connection, actor_user_id, party);
        Box::pin(async move { Err(port_unavailable().into()) })
    }

    fn post_payable_invoice<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor_user_id: &'a str,
        invoice: &'a ExpensePostingInvoiceInput,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let _ = (connection, actor_user_id, invoice);
        Box::pin(async move { Err(port_unavailable().into()) })
    }

    fn prepare_posted_money<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor_user_id: &'a str,
        journal_id: &'a str,
        invoice_id: &'a str,
        transaction_date: &'a str,
        currency: &'a str,
        total_minor: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let _ = (
            connection,
            actor_user_id,
            journal_id,
            invoice_id,
            transaction_date,
            currency,
            total_minor,
        );
        Box::pin(async move { Err(port_unavailable().into()) })
    }

    /// GL-return creator notification (retained `notification`
    /// effect: scope row, recipient creator, version, message).
    fn gl_return_notification<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        row: &'a ExpenseRow,
        version: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let _ = (connection, row, version);
        Box::pin(async move { Err(port_unavailable().into()) })
    }

    /// Legacy (non-v2) poster resolution; `Err` propagates the
    /// port's own permission refusal exactly as retained
    /// `requirePermission` did.
    fn legacy_poster(&self, _actor_user_id: &str) -> TxResult<LegacyPosterFacts> {
        Err(port_unavailable().into())
    }
}

fn port_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_POSTING_PORT_UNAVAILABLE",
        "The expense posting composition ports are unavailable.",
    )
}

/// Pure posting verdict over already-read facts.
#[derive(Clone, Debug, PartialEq)]
pub enum ExpensePostingDecision {
    Ready,
    Denied(BusinessError),
}

/// Retained posting gates in exact TS order (see module docs).
/// `can_post` and `prepared_by_same_person` are composition-
/// resolved facts (TS read-model `can_post` and
/// `samePerson(actor, accounting.preparedBy)`); `legacy` is the
/// resolved legacy-poster facts for non-v2 rows.
pub fn expense_posting_decision(
    actor: &crate::adapters::expense_flow_facts::ExpenseFlowFactsActor,
    row: &ExpenseRow,
    can_post: bool,
    prepared_by_same_person: bool,
    legacy: Option<&LegacyPosterFacts>,
    input: &ExpensePostingInput,
) -> ExpensePostingDecision {
    if row.workflow_version == 2 {
        if row.workflow_stage != "gl_posting" || row.status != "approved" || !can_post {
            return ExpensePostingDecision::Denied(BusinessError::new(
                FailureKind::Forbidden,
                "GL_POSTER_REQUIRED",
                "Only the assigned independent accountant can post approved accounting.",
            ));
        }
        if prepared_by_same_person {
            return ExpensePostingDecision::Denied(BusinessError::new(
                FailureKind::Forbidden,
                "SELF_POST_FORBIDDEN",
                "The accounting preparer cannot post their own preparation.",
            ));
        }
        let accounting = row.accounting();
        if accounting.period_id.as_deref() != Some(input.period_id.as_str())
            || accounting.entry_date.as_deref() != Some(input.entry_date.as_str())
        {
            return ExpensePostingDecision::Denied(BusinessError::new(
                FailureKind::InvalidInput,
                "APPROVED_ACCOUNTING_REQUIRED",
                "Use the approved accounting date and period.",
            ));
        }
    } else {
        let Some(legacy) = legacy else {
            return ExpensePostingDecision::Denied(port_unavailable());
        };
        if !legacy.has_expense_approve
            || legacy.branch_id.is_some()
            || legacy.department_id.is_some()
        {
            return ExpensePostingDecision::Denied(BusinessError::new(
                FailureKind::Forbidden,
                "FINANCE_APPROVER_REQUIRED",
                "A holding-level finance approver must post expense obligations.",
            ));
        }
    }
    // preparePosting violation (retained order after the gates).
    if row.created_by == actor.user_id
        || row.prepared_by.as_deref() == Some(actor.user_id.as_str())
        || row.claimant_user_id.as_deref() == Some(actor.user_id.as_str())
    {
        return ExpensePostingDecision::Denied(BusinessError::new(
            FailureKind::Forbidden,
            "SELF_POST_FORBIDDEN",
            "A different finance approver must post this expense.",
        ));
    }
    if row
        .expense_date
        .as_deref()
        .is_some_and(|expense_date| input.entry_date.as_str() < expense_date)
    {
        return ExpensePostingDecision::Denied(BusinessError::new(
            FailureKind::InvalidInput,
            "POSTING_DATE_INVALID",
            "Posting date cannot precede the expense.",
        ));
    }
    ExpensePostingDecision::Ready
}

/// Pure GL-return verdict over already-read facts.
#[derive(Clone, Debug, PartialEq)]
pub enum ExpenseGlReturnDecision {
    Ready,
    Denied(BusinessError),
}

/// Retained GL-return gates in exact order: the shared
/// non-submit reason gate first, then the stage/status gate
/// (the transition branch condition; off-branch claims fall
/// through to `EXPENSE_NOT_PENDING`).
pub fn expense_gl_return_decision(row: &ExpenseRow, reason: &str) -> ExpenseGlReturnDecision {
    if reason.trim().len() < 3 {
        return ExpenseGlReturnDecision::Denied(BusinessError::new(
            FailureKind::InvalidInput,
            "REASON_REQUIRED",
            "Record the reason for this decision.",
        ));
    }
    if row.workflow_stage != "gl_posting" || row.status != "approved" {
        return ExpenseGlReturnDecision::Denied(BusinessError::new(
            FailureKind::Conflict,
            "EXPENSE_NOT_PENDING",
            "This claim is not awaiting a decision.",
        ));
    }
    ExpenseGlReturnDecision::Ready
}

/// Retained posting mutation result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePostingOutcome {
    pub id: String,
    pub status: &'static str,
    pub version: i64,
    pub invoice_id: String,
    pub journal_id: String,
}

/// Retained GL-return mutation result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseGlReturnOutcome {
    pub id: String,
    pub status: &'static str,
    pub stage: &'static str,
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

type ScalarBoolQuery<'a> =
    sqlx::query::QueryScalar<'a, sqlx::Postgres, bool, sqlx::postgres::PgArguments>;

fn bind_value<'a>(query: ScalarBoolQuery<'a>, value: &Value) -> ScalarBoolQuery<'a> {
    match value {
        Value::String(text) => query.bind(text.clone()),
        Value::Number(number) => query.bind(number.as_i64().unwrap_or_default()),
        Value::Null => query.bind(Option::<String>::None),
        other => query.bind(other.to_string()),
    }
}

/// Evaluate one registered guard condition verbatim; a false
/// condition is `EXPENSE_CHANGED` (accounting-arm equivalent).
async fn evaluate_guard(
    connection: &mut PgConnection,
    kind: &'static str,
    binds: &[Value],
) -> TxResult<()> {
    let statement = guard_statement(kind).expect("posting guard must be registered");
    assert_eq!(statement.bind_count, binds.len(), "{kind} guard bind drift");
    let sql = format!("SELECT ({})", numbered(statement.condition));
    let mut query = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql));
    for value in binds {
        query = bind_value(query, value);
    }
    let allowed: bool = query.fetch_one(&mut *connection).await?;
    if allowed {
        Ok(())
    } else {
        Err(changed("EXPENSE_CHANGED").into())
    }
}

/// Retained `minorToDecimal(minor)` (scale 2).
fn minor_to_decimal(minor: i64) -> String {
    let (sign, absolute) = if minor < 0 {
        ("-", minor.checked_neg().unwrap_or(i64::MAX))
    } else {
        ("", minor)
    };
    format!("{sign}{}.{:02}", absolute / 100, absolute % 100)
}

/// Retained payable invoice number (`EXP-` + upper sha256(id)[0..24]).
fn expense_invoice_number(id: &str) -> String {
    let digest = Sha256::digest(id.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("EXP-{}", hex[..24].to_uppercase())
}

struct PostingMapping {
    chart_id: String,
    payable_account_id: String,
    input_tax_account_id: String,
}

/// Post one approved expense to GL in retained effect order on
/// the caller's connection (see module docs). Command replay,
/// the purchased-command wrapper and ledger commit stay
/// composition duties.
#[allow(clippy::too_many_arguments)]
pub async fn post_expense_claim<P: ExpensePostingPorts>(
    connection: &mut PgConnection,
    ports: &mut P,
    actor: &crate::adapters::expense_flow_facts::ExpenseFlowFactsActor,
    key: &str,
    row: &ExpenseRow,
    input: &ExpensePostingInput,
    can_post: bool,
    prepared_by_same_person: bool,
    attachments_v2_readable: bool,
    now: TimestampMillis,
) -> TxResult<ExpensePostingOutcome> {
    let legacy = if row.workflow_version == 2 {
        None
    } else {
        Some(ports.legacy_poster(&actor.user_id)?)
    };
    match expense_posting_decision(
        actor,
        row,
        can_post,
        prepared_by_same_person,
        legacy.as_ref(),
        input,
    ) {
        ExpensePostingDecision::Ready => {}
        ExpensePostingDecision::Denied(error) => return Err(error.into()),
    }

    let now_ms = now.get();
    let category_account_id = row.category_account_id.clone().unwrap_or_default();
    let currency = row.currency.clone().unwrap_or_default();
    let mapping_plan = read_statement(RD_EXPENSE_POSTING_MAPPING)
        .expect("expense posting mapping plan must be registered");
    let mapping_row = sqlx::query(sqlx::AssertSqlSafe(numbered(mapping_plan.sql).as_str()))
        .bind(&actor.company_id)
        .bind(&category_account_id)
        .bind(&currency)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(mapping_row) = mapping_row else {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "EXPENSE_MAPPING_REQUIRED",
            "Configure matching expense, tax and payable accounts for this currency.",
        )
        .into());
    };
    use sqlx::Row as _;
    let mapping = PostingMapping {
        chart_id: mapping_row.try_get("chart_id")?,
        payable_account_id: mapping_row.try_get("payable_account_id")?,
        input_tax_account_id: mapping_row.try_get("input_tax_account_id")?,
    };

    // Staged guards in retained order.
    let text = |value: &str| Value::String(value.to_owned());
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_APPROVED_VERSION,
        &[
            text(&row.id),
            text(&actor.company_id),
            Value::from(input.expected_version),
        ],
    )
    .await?;
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_INDEPENDENT_CLAIMANT,
        &[text(&row.id), text(&actor.user_id)],
    )
    .await?;
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_ACCOUNT,
        &[text(&category_account_id), text(&actor.company_id)],
    )
    .await?;
    evaluate_guard(
        connection,
        if attachments_v2_readable {
            PP_GUARD_EXPENSE_RECEIPT_V2
        } else {
            PP_GUARD_EXPENSE_RECEIPT_V1
        },
        &[text(&row.id)],
    )
    .await?;

    let total = row.total_minor();
    let invoice_id = format!("expense-invoice-{}", row.id);
    let employee_id = row.employee_id.clone().unwrap_or_default();
    let supplier_payee = row.request_kind == "payment" && row.payee_party_id.is_some();
    let payee = if supplier_payee {
        row.payee_party_id.clone().unwrap_or_default()
    } else {
        format!("expense-payee-{employee_id}")
    };
    if supplier_payee {
        evaluate_guard(
            connection,
            PP_GUARD_EXPENSE_PARTY_SUPPLIER,
            &[text(&payee), text(&actor.company_id), text(&currency)],
        )
        .await?;
    } else {
        let party = ExpensePostingEmployeeParty {
            id: payee.clone(),
            company_id: actor.company_id.clone(),
            code: format!("EMP-{employee_id}"),
            name: row
                .legal_name
                .clone()
                .or_else(|| row.claimant_name.clone())
                .unwrap_or_default(),
            currency: currency.clone(),
            person_id: employee_id.clone(),
            created_at: now_ms,
            updated_at: now_ms,
        };
        ports
            .retain_employee_party(connection, &actor.user_id, &party)
            .await?;
        evaluate_guard(
            connection,
            PP_GUARD_EXPENSE_EMPLOYEE_PAYEE,
            &[
                text(&payee),
                text(&actor.company_id),
                text(&employee_id),
                text(&currency),
            ],
        )
        .await?;
    }

    let amount_minor = row.amount_minor.unwrap_or(0);
    let mut lines = vec![
        ExpensePostingJournalLine {
            account_id: category_account_id.clone(),
            debit: minor_to_decimal(amount_minor),
            credit: "0".to_owned(),
        },
        ExpensePostingJournalLine {
            account_id: mapping.payable_account_id.clone(),
            debit: "0".to_owned(),
            credit: minor_to_decimal(total),
        },
    ];
    if row.tax_minor != 0 {
        lines.push(ExpensePostingJournalLine {
            account_id: mapping.input_tax_account_id.clone(),
            debit: minor_to_decimal(row.tax_minor),
            credit: "0".to_owned(),
        });
    }
    let journal_input = ExpensePostingJournalInput {
        chart_id: mapping.chart_id.clone(),
        period_id: input.period_id.clone(),
        entry_date: input.entry_date.clone(),
        currency: currency.clone(),
        memo: format!(
            "Expense reimbursement · {} · {}",
            row.legal_name.clone().unwrap_or_default(),
            row.merchant.clone().unwrap_or_default()
        ),
        source_type: "expense_claim".to_owned(),
        source_id: row.id.clone(),
        is_opening: false,
        lines,
    };
    let journal_id = ports
        .prepare_journal(connection, &actor.user_id, &journal_input, key)
        .await?;

    let invoice = ExpensePostingInvoiceInput {
        id: invoice_id.clone(),
        company_id: actor.company_id.clone(),
        party_id: payee,
        number: expense_invoice_number(&row.id),
        invoice_date: input.entry_date.clone(),
        due_date: input.entry_date.clone(),
        currency: currency.clone(),
        subtotal_minor: amount_minor,
        tax_minor: row.tax_minor,
        total_minor: total,
        outstanding_minor: total,
        debit_account_id: category_account_id,
        credit_account_id: mapping.payable_account_id.clone(),
        tax_account_id: mapping.input_tax_account_id.clone(),
        expense_id: row.id.clone(),
        journal_id: journal_id.clone(),
        created_by: row
            .prepared_by
            .clone()
            .unwrap_or_else(|| row.created_by.clone()),
        approved_by: row.approved_by.clone(),
        posted_at: now_ms,
        created_at: now_ms,
        updated_at: now_ms,
    };
    ports
        .post_payable_invoice(connection, &actor.user_id, &invoice)
        .await?;
    ports
        .prepare_posted_money(
            connection,
            &actor.user_id,
            &journal_id,
            &invoice_id,
            &input.entry_date,
            &currency,
            total,
        )
        .await?;

    let stmt = statement("pp_expenses_stmt_5").expect("expense stmt 5 must be registered");
    sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
        .bind(&invoice_id)
        .bind(&journal_id)
        .bind(now_ms)
        .bind(now_ms)
        .bind(&row.id)
        .execute(&mut *connection)
        .await?;

    Ok(ExpensePostingOutcome {
        id: row.id.clone(),
        status: "posted",
        version: input.expected_version + 1,
        invoice_id,
        journal_id,
    })
}

/// Return one GL-posting expense for correction in retained
/// effect order on the caller's connection (see module docs).
pub async fn return_expense_gl<P: ExpensePostingPorts>(
    connection: &mut PgConnection,
    ports: &mut P,
    actor: &crate::adapters::expense_flow_facts::ExpenseFlowFactsActor,
    row: &ExpenseRow,
    reason: &str,
    expected_version: i64,
    now: TimestampMillis,
) -> TxResult<ExpenseGlReturnOutcome> {
    match expense_gl_return_decision(row, reason) {
        ExpenseGlReturnDecision::Ready => {}
        ExpenseGlReturnDecision::Denied(error) => return Err(error.into()),
    }
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_GL_RETURN_VERSION,
        &[
            Value::String(row.id.clone()),
            Value::String(actor.company_id.clone()),
            Value::from(expected_version),
        ],
    )
    .await?;
    let stmt = statement("pp_expense_workflow_stmt_4")
        .expect("expense workflow stmt 4 must be registered");
    sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
        .bind(reason)
        .bind(now.get())
        .bind(&row.id)
        .execute(&mut *connection)
        .await?;
    ports
        .gl_return_notification(connection, row, expected_version + 1)
        .await?;
    Ok(ExpenseGlReturnOutcome {
        id: row.id.clone(),
        status: "rejected",
        stage: "draft",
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
    use crate::adapters::expense_flow_facts::ExpenseFlowFactsActor;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection as _;

    const NOW: i64 = 1_768_478_400_000; // 2026-01-15T12:00:00Z

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor(user: &str) -> ExpenseFlowFactsActor {
        ExpenseFlowFactsActor {
            user_id: user.into(),
            company_id: "company".into(),
            assignment_id: format!("a-{user}"),
            role: "finance_approver".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: false,
            has_commerce_read: false,
            has_leave_evidence_read: false,
            has_authority_context: true,
            session_id: Some("session-1".into()),
            authority_revision: Some(1),
            assignment_version: Some(1),
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
        }
    }

    fn row(status: &str, stage: &str, version: i64) -> ExpenseRow {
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
            legal_name: Some("Claimant Person".into()),
            expense_date: Some("2026-01-10".into()),
            merchant: Some("Shop".into()),
            currency: Some("THB".into()),
            amount_minor: Some(10000),
            tax_minor: 700,
            category_account_id: Some("acct-exp".into()),
            receipt_reference: Some("R-1".into()),
            business_purpose: "Purpose".into(),
            prepared_by: Some("preparer-user".into()),
            approved_by: Some("approver-user".into()),
            status: status.into(),
            workflow_version: 2,
            workflow_stage: stage.into(),
            accounting_json: serde_json::json!({
                "periodId": "period-1",
                "entryDate": "2026-01-15",
                "preparedBy": "preparer-user"
            }),
            invoice_id: None,
            journal_id: None,
            rejection_reason: None,
            reversal_journal_id: None,
            cancelled_at: None,
            submitted_at: None,
            posted_at: None,
            reimbursed_at: None,
            version,
            created_by: "creator-user".into(),
            created_at: 0,
            updated_at: 0,
        }
    }

    fn input() -> ExpensePostingInput {
        ExpensePostingInput {
            expected_version: 3,
            period_id: "period-1".into(),
            entry_date: "2026-01-15".into(),
        }
    }

    fn denied(decision: &ExpensePostingDecision) -> (FailureKind, &'static str) {
        match decision {
            ExpensePostingDecision::Denied(error) => (error.kind.clone(), error.code),
            ExpensePostingDecision::Ready => panic!("expected denial"),
        }
    }

    #[test]
    fn posting_gates_follow_the_retained_order() {
        let poster = actor("poster-user");
        let ready_row = row("approved", "gl_posting", 3);
        assert_eq!(
            expense_posting_decision(&poster, &ready_row, true, false, None, &input()),
            ExpensePostingDecision::Ready
        );
        // Wrong stage/can_post denial leads.
        let wrong = row("in_review", "gl_posting", 3);
        assert_eq!(
            denied(&expense_posting_decision(
                &poster,
                &wrong,
                true,
                false,
                None,
                &input()
            )),
            (FailureKind::Forbidden, "GL_POSTER_REQUIRED")
        );
        assert_eq!(
            denied(&expense_posting_decision(
                &poster,
                &ready_row,
                false,
                false,
                None,
                &input()
            ))
            .1,
            "GL_POSTER_REQUIRED"
        );
        // Preparer same-person precedes the accounting-match check.
        let mut mismatch = input();
        mismatch.period_id = "other".into();
        assert_eq!(
            denied(&expense_posting_decision(
                &poster, &ready_row, true, true, None, &mismatch
            ))
            .1,
            "SELF_POST_FORBIDDEN"
        );
        assert_eq!(
            denied(&expense_posting_decision(
                &poster, &ready_row, true, false, None, &mismatch
            ))
            .1,
            "APPROVED_ACCOUNTING_REQUIRED"
        );
        // Participant (claimant) self-post, then posting date.
        let claimant = actor("claimant-user");
        assert_eq!(
            denied(&expense_posting_decision(
                &claimant,
                &ready_row,
                true,
                false,
                None,
                &input()
            ))
            .1,
            "SELF_POST_FORBIDDEN"
        );
        let mut early = input();
        early.entry_date = "2026-01-01".into();
        // accounting entryDate mismatch fires before the date rule:
        // keep entry equal to accounting but before expense date by
        // rewriting accounting facts on the row.
        let mut early_row = ready_row.clone();
        early_row.accounting_json = serde_json::json!({
            "periodId": "period-1", "entryDate": "2026-01-01", "preparedBy": "preparer-user"
        });
        assert_eq!(
            denied(&expense_posting_decision(
                &poster, &early_row, true, false, None, &early
            ))
            .1,
            "POSTING_DATE_INVALID"
        );
        // Legacy v1: scoped or unpermissioned poster is refused.
        let mut legacy_row = ready_row.clone();
        legacy_row.workflow_version = 1;
        let scoped = LegacyPosterFacts {
            has_expense_approve: true,
            branch_id: Some("branch-1".into()),
            department_id: None,
        };
        assert_eq!(
            denied(&expense_posting_decision(
                &poster,
                &legacy_row,
                false,
                false,
                Some(&scoped),
                &input()
            ))
            .1,
            "FINANCE_APPROVER_REQUIRED"
        );
        let holding = LegacyPosterFacts {
            has_expense_approve: true,
            branch_id: None,
            department_id: None,
        };
        assert_eq!(
            expense_posting_decision(&poster, &legacy_row, false, false, Some(&holding), &input()),
            ExpensePostingDecision::Ready
        );
    }

    #[test]
    fn gl_return_gates_reason_then_stage() {
        let ready = row("approved", "gl_posting", 3);
        assert_eq!(
            expense_gl_return_decision(&ready, "needs correction"),
            ExpenseGlReturnDecision::Ready
        );
        match expense_gl_return_decision(&ready, "no") {
            ExpenseGlReturnDecision::Denied(error) => {
                assert_eq!(error.code, "REASON_REQUIRED");
                assert_eq!(error.kind, FailureKind::InvalidInput);
            }
            ExpenseGlReturnDecision::Ready => panic!("expected denial"),
        }
        let wrong = row("in_review", "gl_posting", 3);
        match expense_gl_return_decision(&wrong, "needs correction") {
            ExpenseGlReturnDecision::Denied(error) => {
                assert_eq!(error.code, "EXPENSE_NOT_PENDING");
                assert_eq!(error.kind, FailureKind::Conflict);
            }
            ExpenseGlReturnDecision::Ready => panic!("expected denial"),
        }
    }

    #[test]
    fn journal_lines_and_invoice_number_match_retained_shapes() {
        assert_eq!(minor_to_decimal(10000), "100.00");
        assert_eq!(minor_to_decimal(700), "7.00");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(-250), "-2.50");
        let number = expense_invoice_number("exp-1");
        assert!(number.starts_with("EXP-"));
        assert_eq!(number.len(), 28);
        assert_eq!(number, expense_invoice_number("exp-1"));
    }

    /// Stub finance port: records effect order, inserts the
    /// journal + payable rows the retained finance effects own.
    struct StubPorts {
        calls: Vec<String>,
    }

    impl StubPorts {
        fn new() -> Self {
            Self { calls: Vec::new() }
        }
    }

    impl ExpensePostingPorts for StubPorts {
        fn prepare_journal<'a>(
            &'a mut self,
            connection: &'a mut PgConnection,
            _actor_user_id: &'a str,
            input: &'a ExpensePostingJournalInput,
            _key: &'a str,
        ) -> PgWorkFuture<'a, String, BusinessError> {
            self.calls.push("journal".into());
            let chart_id = input.chart_id.clone();
            let period_id = input.period_id.clone();
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,source_id,memo,status,is_opening,created_by,created_at,updated_at) VALUES('journal-1','company',$1,$2,'J-1','2026-01-15','THB','expense_claim','exp-1','memo','posted',0,'poster-user',0,0)",
                )
                .bind(chart_id)
                .bind(period_id)
                .execute(connection)
                .await?;
                Ok("journal-1".to_owned())
            })
        }

        fn retain_employee_party<'a>(
            &'a mut self,
            connection: &'a mut PgConnection,
            _actor_user_id: &'a str,
            party: &'a ExpensePostingEmployeeParty,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.calls.push(format!("retain:{}", party.id));
            let party = party.clone();
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at,person_id) VALUES($1,$2,'employee',$3,$4,$5,'active',1,$6,$7,$8)",
                )
                .bind(&party.id)
                .bind(&party.company_id)
                .bind(&party.code)
                .bind(&party.name)
                .bind(&party.currency)
                .bind(party.created_at)
                .bind(party.updated_at)
                .bind(&party.person_id)
                .execute(connection)
                .await?;
                Ok(())
            })
        }

        fn post_payable_invoice<'a>(
            &'a mut self,
            connection: &'a mut PgConnection,
            _actor_user_id: &'a str,
            invoice: &'a ExpensePostingInvoiceInput,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.calls.push("invoice".into());
            let invoice = invoice.clone();
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,tax_account_id,source_type,source_id,status,journal_id,created_by,approved_by,posted_at,created_at,updated_at) VALUES($1,$2,$3,'payable',$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,'expense_claim',$15,'posted',$16,$17,$18,$19,0,0)",
                )
                .bind(&invoice.id)
                .bind(&invoice.company_id)
                .bind(&invoice.party_id)
                .bind(&invoice.number)
                .bind(&invoice.invoice_date)
                .bind(&invoice.due_date)
                .bind(&invoice.currency)
                .bind(invoice.subtotal_minor)
                .bind(invoice.tax_minor)
                .bind(invoice.total_minor)
                .bind(invoice.outstanding_minor)
                .bind(&invoice.debit_account_id)
                .bind(&invoice.credit_account_id)
                .bind(&invoice.tax_account_id)
                .bind(&invoice.expense_id)
                .bind(&invoice.journal_id)
                .bind(&invoice.created_by)
                .bind(invoice.approved_by.as_deref())
                .bind(invoice.posted_at)
                .execute(connection)
                .await?;
                Ok(())
            })
        }

        fn prepare_posted_money<'a>(
            &'a mut self,
            _connection: &'a mut PgConnection,
            _actor_user_id: &'a str,
            journal_id: &'a str,
            invoice_id: &'a str,
            _transaction_date: &'a str,
            _currency: &'a str,
            _total_minor: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.calls.push(format!("money:{journal_id}:{invoice_id}"));
            Box::pin(async move { Ok(()) })
        }

        fn gl_return_notification<'a>(
            &'a mut self,
            _connection: &'a mut PgConnection,
            row: &'a ExpenseRow,
            version: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.calls
                .push(format!("notify:{}:{}", row.created_by, version));
            Box::pin(async move { Ok(()) })
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch-1','branch','one','Branch One','company','company','branch-1','active',1),\
             ('dept-a','department','one','Dept A','branch-1','company','branch-1','active',1);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-claim','claimant-user','company','Claimant Person','TH','active',1,'fixture',0,0),\
             ('p-poster','poster-user','company','Poster Person','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-claim','p-claim','company','branch-1','dept-a','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,status,version,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Chart','THB','active',1,'fixture',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,status,version,created_at,updated_at) VALUES \
             ('acct-exp','chart-1','company','5100','Expense','expense','THB',0,'active',1,0,0),\
             ('acct-pay','chart-1','company','2100','Payable','liability','THB',0,'active',1,0,0),\
             ('acct-tax','chart-1','company','1170','Input Tax','asset','THB',0,'active',1,0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period-1','company','Jan 2026','2026-01-01','2026-01-31',0);\
             INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES \
             ('company','chart-1','THB','acct-exp','acct-pay','acct-exp','acct-exp','acct-exp','acct-exp','acct-tax','acct-tax','acct-pay');\
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) VALUES \
             ('up-1','expense_claim','exp-1','receipt','r.pdf','application/pdf',10,'stage-1','ready','creator-user',9999999999999,0,0);\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at) VALUES \
             ('att-1','up-1','expense_claim','exp-1','receipt','key-1',1,'r.pdf','application/pdf',10,'hash','creator-user',0);\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,branch_id,department_id,claimant_user_id,claimant_name,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,prepared_by,approved_by,status,workflow_version,workflow_stage,accounting_json,version,created_by,created_at,updated_at) VALUES \
             ('exp-1','company','p-claim','e-claim','branch-1','dept-a','claimant-user','Claimant Person','2026-01-10','Shop','THB',10000,700,'acct-exp','R-1','Purpose','preparer-user','approver-user','approved',2,'gl_posting','{\"periodId\":\"period-1\",\"entryDate\":\"2026-01-15\",\"preparedBy\":\"preparer-user\"}',3,'creator-user',0,0),\
             ('exp-2','company','p-claim','e-claim','branch-1','dept-a','claimant-user','Claimant Person','2026-01-10','Shop','THB',10000,700,'acct-exp','R-2','Purpose','preparer-user','approver-user','approved',2,'gl_posting','{\"periodId\":\"period-1\",\"entryDate\":\"2026-01-15\",\"preparedBy\":\"preparer-user\"}',3,'creator-user',0,0),\
             ('exp-pending','company','p-claim','e-claim','branch-1','dept-a','claimant-user','Claimant Person','2026-01-10','Shop','THB',10000,700,'acct-exp','R-3','Purpose','preparer-user',NULL,'in_review',2,'gl_posting','{}',3,'creator-user',0,0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn posting_and_gl_return_over_postgres_with_stub_finance() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut ports = StubPorts::new();
            let poster = actor("poster-user");

            // Happy posting: retained employee-payee branch.
            let outcome = post_expense_claim(
                &mut transaction,
                &mut ports,
                &poster,
                "key-1",
                &row("approved", "gl_posting", 3),
                &input(),
                true,
                false,
                false,
                now(),
            )
            .await
            .unwrap();
            assert_eq!(outcome.status, "posted");
            assert_eq!(outcome.version, 4);
            assert_eq!(outcome.invoice_id, "expense-invoice-exp-1");
            assert_eq!(outcome.journal_id, "journal-1");
            assert_eq!(
                ports.calls,
                vec![
                    "retain:expense-payee-p-claim".to_owned(),
                    "journal".to_owned(),
                    "invoice".to_owned(),
                    "money:journal-1:expense-invoice-exp-1".to_owned(),
                ]
            );
            let db_row: (String, String, Option<String>, Option<String>, i64) = sqlx::query_as(
                "SELECT status,workflow_stage,invoice_id,journal_id,version::bigint FROM finance_expenses WHERE id='exp-1'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(
                db_row,
                (
                    "posted".into(),
                    "payment".into(),
                    Some("expense-invoice-exp-1".into()),
                    Some("journal-1".into()),
                    4
                )
            );

            // Wrong state: pure gate denies before any finance effect.
            let calls_before = ports.calls.len();
            let error = post_expense_claim(
                &mut transaction,
                &mut ports,
                &poster,
                "key-2",
                &row("in_review", "gl_posting", 3),
                &input(),
                true,
                false,
                false,
                now(),
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "GL_POSTER_REQUIRED")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            assert_eq!(ports.calls.len(), calls_before);

            // GL return on the twin claim: rejected/draft,
            // accounting cleared, creator notified last.
            let mut return_row = row("approved", "gl_posting", 3);
            return_row.id = "exp-2".into();
            let returned = return_expense_gl(
                &mut transaction,
                &mut ports,
                &poster,
                &return_row,
                "needs correction",
                3,
                now(),
            )
            .await
            .unwrap();
            assert_eq!(returned.status, "rejected");
            assert_eq!(returned.stage, "draft");
            assert_eq!(returned.version, 4);
            assert_eq!(
                ports.calls.last().map(String::as_str),
                Some("notify:creator-user:4")
            );
            let db_return: (String, String, String, Option<String>) = sqlx::query_as(
                "SELECT status,workflow_stage,accounting_json::text,rejection_reason FROM finance_expenses WHERE id='exp-2'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(
                db_return,
                (
                    "rejected".into(),
                    "draft".into(),
                    "{}".into(),
                    Some("needs correction".into())
                )
            );

            // Stale version on return: guard denies as changed.
            let error = return_expense_gl(
                &mut transaction,
                &mut ports,
                &poster,
                &return_row,
                "needs correction",
                99,
                now(),
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "EXPENSE_CHANGED")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
