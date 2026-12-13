//! Owner-local accounting-save port prep for expense claims:
//! Rust port of retained TS `saveExpenseAccounting`
//! (`application/expense-commands.ts` `createSaveExpenseAccounting`
//! + `adapters/expense-workflow.ts` `prepareAccounting`), following
//! the landed submit/cancel arm precedents in
//! [`super::expense_flow_facts`].
//!
//! Retained order, mirrored exactly:
//! 1. expense-authority snapshot captured (landed
//!    `expense_authority_snapshot` over the registered snapshot
//!    plan) — before the row/approval reads, as TS captures
//!    `authority` first;
//! 2. approval facts read through the bound port (`canDecide` +
//!    instance id, workflow `approvalView`);
//! 3. pure gates: v2 + `accounts_review` stage + `canDecide`
//!    (else `403 ACCOUNTS_REVIEW_REQUIRED`), then the accounting
//!    violation checks (`422 TAX_INVALID` when recoverable tax is
//!    not below gross, `422 POSTING_DATE_INVALID` when the entry
//!    date precedes the expense date);
//! 4. staged guards evaluated in retained order (authority
//!    snapshot equality, staff assignment, accounting
//!    independence, row version/stage, accounting authority,
//!    expense category, open period) — each condition executed
//!    verbatim from its registered plan on the caller's
//!    connection; denial is `EXPENSE_CHANGED`, exactly the
//!    submit/cancel arms' staged-guard equivalent;
//! 5. `pp_expense_workflow_stmt_1` verbatim (category, net, tax,
//!    accounting JSON with `preparedBy`, now, id).
//!
//! Command replay (`expense.accounting.save`), the purchased
//! command wrapper (`settle-existing` purpose), ledger commit and
//! receipt writing stay composition duties, as with submit/cancel.
//! The staff guard condition is identity-owned
//! (`pc_staff_person_assignment_guard`); composition renders it
//! through the port below — unbound, this executor fails loud
//! before any write.
use crate::adapters::assistant_quota_sql::expense_authority_snapshot;
use crate::adapters::expense_route::ExpensePurchaseAuthorityActor;
use crate::adapters::native_command_sql::statement;
use crate::adapters::native_guard_sql::{
    PP_GUARD_EXPENSE_ACCOUNTING_AUTHORITY, PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY,
    PP_GUARD_EXPENSE_ACCOUNTING_INDEPENDENT, PP_GUARD_EXPENSE_ACCOUNTING_VERSION,
    PP_GUARD_EXPENSE_AUTHORITY_SNAPSHOT, PP_GUARD_EXPENSE_OPEN_PERIOD, guard_statement,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Retained accounting-save input (TS `expenseAccountingSchema`
/// fields; composition validates shape upstream as TS zod did).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseAccountingInput {
    pub expected_version: i64,
    pub category_account_id: String,
    pub tax: String,
    pub entry_date: String,
    pub period_id: String,
    pub note: String,
}

/// Approval facts the retained gate consumes (`approvalView`
/// projection: `canDecide` + instance id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseAccountingApprovalFacts {
    pub can_decide: bool,
    pub instance_id: Option<String>,
}

/// Composition-bound companions for the accounting save. Defaults
/// fail loud; the staff guard condition is rendered by composition
/// from the identity-access `pc_staff_person_assignment_guard`
/// registry plan (this crate carries no identity-access dep).
pub trait ExpenseAccountingPorts: Sync {
    fn approval_view<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExpensePurchaseAuthorityActor,
        expense_id: &'a str,
    ) -> PgWorkFuture<'a, ExpenseAccountingApprovalFacts, BusinessError> {
        Box::pin(async move { Err(port_unavailable().into()) })
    }

    /// Staff-assignment guard condition text (retained
    /// `staffGuard` rendering); `None` fails loud before any write.
    fn staff_guard_condition(&self) -> Option<String> {
        None
    }
}

fn port_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_ACCOUNTING_PORT_UNAVAILABLE",
        "The expense accounting composition ports are unavailable.",
    )
}

/// Pure accounting-save verdict over already-read facts.
#[derive(Clone, Debug, PartialEq)]
pub enum ExpenseAccountingDecision {
    Ready { tax_minor: i64, net_minor: i64 },
    Denied(BusinessError),
}

/// Retained TS `decimalToMinor` restricted to the schema tax shape
/// (`^\d+(\.\d{1,2})?$`, zero allowed): scale and overflow map to
/// the retained 422 codes from `createFinancePolicy`.
pub(crate) fn parse_tax_minor(value: &str) -> Result<i64, BusinessError> {
    let invalid = |code: &'static str, message: &'static str| {
        BusinessError::new(FailureKind::InvalidInput, code, message)
    };
    let trimmed = value.trim();
    let (whole, fraction) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(invalid("INVALID_MONEY", "Money must be a decimal string."));
    }
    if fraction.len() > 2 && fraction[2..].bytes().any(|byte| byte != b'0') {
        return Err(invalid(
            "MONEY_SCALE",
            "Money supports at most 2 decimal places.",
        ));
    }
    let whole_minor: i64 = whole
        .parse()
        .map_err(|_| invalid("MONEY_OVERFLOW", "Money amount is too large."))?;
    let cents: i64 = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i64>().unwrap_or(0) * 10,
        _ => fraction[..2].parse::<i64>().unwrap_or(0),
    };
    whole_minor
        .checked_mul(100)
        .and_then(|minor| minor.checked_add(cents))
        .filter(|minor| *minor <= 9_007_199_254_740_991)
        .ok_or_else(|| invalid("MONEY_OVERFLOW", "Money amount is too large."))
}

/// Retained `saveExpenseAccounting` gates in exact order: the
/// accounts-queue gate (`403 ACCOUNTS_REVIEW_REQUIRED`) precedes
/// the tax/entry-date violations (`422 TAX_INVALID` /
/// `422 POSTING_DATE_INVALID`), as in `createSaveExpenseAccounting`.
pub fn expense_accounting_decision(
    row: &crate::domain::expense::ExpenseRow,
    can_decide: bool,
    input: &ExpenseAccountingInput,
) -> ExpenseAccountingDecision {
    if row.workflow_version != 2 || row.workflow_stage != "accounts_review" || !can_decide {
        return ExpenseAccountingDecision::Denied(BusinessError::new(
            FailureKind::Forbidden,
            "ACCOUNTS_REVIEW_REQUIRED",
            "Only the current independent Accounts queue can prepare accounting details.",
        ));
    }
    let tax_minor = match parse_tax_minor(&input.tax) {
        Ok(tax) => tax,
        Err(error) => return ExpenseAccountingDecision::Denied(error),
    };
    let gross = match row.amount_minor.zip(Some(row.tax_minor)) {
        Some((amount, tax_row)) => amount.checked_add(tax_row),
        None => None,
    };
    let gross = match gross {
        Some(gross) => gross,
        None => {
            return ExpenseAccountingDecision::Denied(BusinessError::new(
                FailureKind::InvalidInput,
                "TAX_INVALID",
                "Recoverable tax must be less than the claim total.",
            ));
        }
    };
    let net = gross - tax_minor;
    if net <= 0 || tax_minor < 0 {
        return ExpenseAccountingDecision::Denied(BusinessError::new(
            FailureKind::InvalidInput,
            "TAX_INVALID",
            "Recoverable tax must be less than the claim total.",
        ));
    }
    let expense_date = row.expense_date.as_deref().unwrap_or("");
    if input.entry_date.as_str() < expense_date {
        return ExpenseAccountingDecision::Denied(BusinessError::new(
            FailureKind::InvalidInput,
            "POSTING_DATE_INVALID",
            "Recoverable tax must be less than the claim total.",
        ));
    }
    ExpenseAccountingDecision::Ready {
        tax_minor,
        net_minor: net,
    }
}

/// Retained accounting mutation result (`{id, version}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseAccountingOutcome {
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

fn bind_value<'a>(query: BoundQuery<'a>, value: &Value) -> BoundQuery<'a> {
    match value {
        Value::String(text) => query.bind(text.clone()),
        Value::Number(number) => query.bind(number.as_i64().unwrap_or_default()),
        Value::Null => query.bind(Option::<String>::None),
        other => query.bind(other.to_string()),
    }
}

/// Evaluate one registered guard condition verbatim; a false
/// condition is `EXPENSE_CHANGED`, exactly the submit/cancel
/// staged-guard equivalent.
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
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for value in binds {
        query = bind_value(query, value);
    }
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

/// Retained accounting JSON payload, byte-identical key order to
/// TS `JSON.stringify({...input, preparedBy})` over the schema
/// field order.
fn accounting_json(input: &ExpenseAccountingInput, prepared_by: &str) -> String {
    let text = |value: &str| serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
    format!(
        "{{\"expectedVersion\":{},\"categoryAccountId\":{},\"tax\":{},\"entryDate\":{},\"periodId\":{},\"note\":{},\"preparedBy\":{}}}",
        input.expected_version,
        text(&input.category_account_id),
        text(&input.tax),
        text(&input.entry_date),
        text(&input.period_id),
        text(&input.note),
        text(prepared_by),
    )
}

/// Save expense accounting details in retained effect order on the
/// caller's connection (see module docs). Command replay, the
/// purchased-command wrapper and ledger commit stay composition
/// duties.
pub async fn save_expense_accounting<P: ExpenseAccountingPorts>(
    connection: &mut PgConnection,
    ports: &P,
    actor: &ExpensePurchaseAuthorityActor,
    row: &crate::domain::expense::ExpenseRow,
    input: &ExpenseAccountingInput,
    now: TimestampMillis,
) -> TxResult<ExpenseAccountingOutcome> {
    // 1. Authority snapshot first (retained capture order).
    let authority = expense_authority_snapshot(connection, &actor.company_id).await?;
    // 2. Approval facts.
    let approval = ports.approval_view(connection, actor, &row.id).await?;
    // 3. Pure gates.
    let (tax_minor, net_minor) = match expense_accounting_decision(row, approval.can_decide, input)
    {
        ExpenseAccountingDecision::Ready {
            tax_minor,
            net_minor,
        } => (tax_minor, net_minor),
        ExpenseAccountingDecision::Denied(error) => return Err(error.into()),
    };

    let now_ms = now.get();
    // 4a. Authority snapshot guard (staged first in retained order).
    let mut authority_binds: Vec<Value> = authority
        .args
        .iter()
        .map(|arg| Value::String(arg.clone()))
        .collect();
    authority_binds.push(Value::String(authority.snapshot.clone()));
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_AUTHORITY_SNAPSHOT,
        &authority.condition,
        &authority_binds,
    )
    .await?;
    // 4b. Staff assignment guard (identity-owned condition via port).
    let staff_condition = ports
        .staff_guard_condition()
        .ok_or_else(|| PgTransactionError::from(port_unavailable()))?;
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
    // 4c. Independence guard.
    let instance_id = approval.instance_id.clone().unwrap_or_default();
    let independent = guard_statement(PP_GUARD_EXPENSE_ACCOUNTING_INDEPENDENT)
        .expect("accounting independent guard must be registered");
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_ACCOUNTING_INDEPENDENT,
        independent.condition,
        &[
            Value::String(row.id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(instance_id),
            Value::String(actor.user_id.clone()),
        ],
    )
    .await?;
    // 4d. Version/stage guard.
    let version_guard = guard_statement(PP_GUARD_EXPENSE_ACCOUNTING_VERSION)
        .expect("accounting version guard must be registered");
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_ACCOUNTING_VERSION,
        version_guard.condition,
        &[
            Value::String(row.id.clone()),
            Value::String(actor.company_id.clone()),
            Value::Number(input.expected_version.into()),
        ],
    )
    .await?;
    // 4e. Accounting authority guard.
    let auth_guard = guard_statement(PP_GUARD_EXPENSE_ACCOUNTING_AUTHORITY)
        .expect("accounting authority guard must be registered");
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_ACCOUNTING_AUTHORITY,
        auth_guard.condition,
        &[
            Value::String(actor.company_id.clone()),
            Value::String(actor.assignment_id.clone()),
            Value::Number(now_ms.into()),
            Value::Number(now_ms.into()),
            row.branch_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
            row.department_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
        ],
    )
    .await?;
    // 4f. Category guard.
    let category_guard = guard_statement(PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY)
        .expect("accounting category guard must be registered");
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY,
        category_guard.condition,
        &[
            Value::String(input.category_account_id.clone()),
            Value::String(actor.company_id.clone()),
            Value::String(row.currency.clone().unwrap_or_default()),
        ],
    )
    .await?;
    // 4g. Open-period guard.
    let period_guard = guard_statement(PP_GUARD_EXPENSE_OPEN_PERIOD)
        .expect("accounting open-period guard must be registered");
    evaluate_guard(
        connection,
        PP_GUARD_EXPENSE_OPEN_PERIOD,
        period_guard.condition,
        &[
            Value::String(input.period_id.clone()),
            Value::String(actor.company_id.clone()),
            Value::String(input.entry_date.clone()),
            Value::String(input.entry_date.clone()),
        ],
    )
    .await?;

    // 5. Registered update verbatim.
    let stmt = statement("pp_expense_workflow_stmt_1")
        .expect("expense workflow stmt 1 must be registered");
    sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
        .bind(&input.category_account_id)
        .bind(net_minor)
        .bind(tax_minor)
        .bind(accounting_json(input, &actor.user_id))
        .bind(now_ms)
        .bind(&row.id)
        .execute(&mut *connection)
        .await?;

    Ok(ExpenseAccountingOutcome {
        id: row.id.clone(),
        version: input.expected_version + 1,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::domain::expense::ExpenseRow;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection as _;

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

    fn row() -> ExpenseRow {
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
            category_account_id: None,
            receipt_reference: None,
            business_purpose: "Purpose".into(),
            prepared_by: Some("preparer-user".into()),
            approved_by: None,
            status: "in_review".into(),
            workflow_version: 2,
            workflow_stage: "accounts_review".into(),
            accounting_json: serde_json::json!({}),
            invoice_id: None,
            journal_id: None,
            rejection_reason: None,
            reversal_journal_id: None,
            cancelled_at: None,
            submitted_at: None,
            posted_at: None,
            reimbursed_at: None,
            version: 3,
            created_by: "creator-user".into(),
            created_at: 0,
            updated_at: 0,
        }
    }

    fn input() -> ExpenseAccountingInput {
        ExpenseAccountingInput {
            expected_version: 3,
            category_account_id: "acct-exp".into(),
            tax: "0.00".into(),
            entry_date: "2026-01-15".into(),
            period_id: "period-1".into(),
            note: "Reviewed".into(),
        }
    }

    struct StubPorts {
        can_decide: bool,
        staff_condition: Option<String>,
    }

    impl ExpenseAccountingPorts for StubPorts {
        fn approval_view<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a ExpensePurchaseAuthorityActor,
            _expense_id: &'a str,
        ) -> PgWorkFuture<'a, ExpenseAccountingApprovalFacts, BusinessError> {
            Box::pin(async move {
                Ok(ExpenseAccountingApprovalFacts {
                    can_decide: self.can_decide,
                    instance_id: Some("inst-1".into()),
                })
            })
        }

        fn staff_guard_condition(&self) -> Option<String> {
            self.staff_condition.clone()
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
    fn pure_decision_matrix_matches_retained_codes() {
        // Happy: zero tax parses (schema allows "0.00").
        assert_eq!(
            expense_accounting_decision(&row(), true, &input()),
            ExpenseAccountingDecision::Ready {
                tax_minor: 0,
                net_minor: 10000
            }
        );
        // Stage gate precedes violation checks.
        let mut wrong_stage = row();
        wrong_stage.workflow_stage = "gl_posting".into();
        let mut bad_tax = input();
        bad_tax.tax = "999.99".into();
        let denied = match expense_accounting_decision(&wrong_stage, true, &bad_tax) {
            ExpenseAccountingDecision::Denied(error) => error,
            ExpenseAccountingDecision::Ready { .. } => panic!("must deny"),
        };
        assert_eq!(denied.code, "ACCOUNTS_REVIEW_REQUIRED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        // canDecide false denies at the same gate.
        let denied = match expense_accounting_decision(&row(), false, &input()) {
            ExpenseAccountingDecision::Denied(error) => error,
            ExpenseAccountingDecision::Ready { .. } => panic!("must deny"),
        };
        assert_eq!(denied.code, "ACCOUNTS_REVIEW_REQUIRED");
        // workflow_version != 2 denies.
        let mut legacy = row();
        legacy.workflow_version = 1;
        assert!(matches!(
            expense_accounting_decision(&legacy, true, &input()),
            ExpenseAccountingDecision::Denied(ref error) if error.code == "ACCOUNTS_REVIEW_REQUIRED"
        ));
        // Tax at/above gross.
        let mut big_tax = input();
        big_tax.tax = "100.00".into();
        let denied = match expense_accounting_decision(&row(), true, &big_tax) {
            ExpenseAccountingDecision::Denied(error) => error,
            ExpenseAccountingDecision::Ready { .. } => panic!("must deny"),
        };
        assert_eq!(denied.code, "TAX_INVALID");
        assert_eq!(denied.kind, FailureKind::InvalidInput);
        // Entry before expense date.
        let mut early = input();
        early.entry_date = "2026-01-09".into();
        let denied = match expense_accounting_decision(&row(), true, &early) {
            ExpenseAccountingDecision::Denied(error) => error,
            ExpenseAccountingDecision::Ready { .. } => panic!("must deny"),
        };
        assert_eq!(denied.code, "POSTING_DATE_INVALID");
        // Scale error retains its 422 code.
        let mut scaled = input();
        scaled.tax = "1.234".into();
        let denied = match expense_accounting_decision(&row(), true, &scaled) {
            ExpenseAccountingDecision::Denied(error) => error,
            ExpenseAccountingDecision::Ready { .. } => panic!("must deny"),
        };
        assert_eq!(denied.code, "MONEY_SCALE");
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
             ('*','expense_actor',1,'[\"expense.prepare\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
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
             ('acct-exp','chart','company','5100','Expense','expense','THB',0,0);\
             INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES ('company','chart','THB','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp','acct-exp');\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,close_version,created_at) VALUES \
             ('period-1','company','Jan 2026','2026-01-01','2026-01-31','open',1,0);\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,branch_id,department_id,claimant_user_id,claimant_name,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,prepared_by,status,workflow_version,workflow_stage,version,created_by,created_at,updated_at,accounting_json) VALUES \
             ('exp-1','company','p-claim','e-claim','branch-1','dept-a','claimant-user','Claimant','2026-01-10','Shop','THB',10000,0,'acct-exp','R1','Purpose','preparer-user','in_review',2,'accounts_review',3,'creator-user',0,0,'{}');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    // Staff guard condition double mirroring the identity registry
    // shape (8-field bind list is the port's contract; here the
    // condition only checks the assignment is active for the user).
    const STAFF_CONDITION: &str = "EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND user_id=? AND company_id=? AND valid_from<=? AND valid_until>?)";

    #[tokio::test]
    async fn accounting_save_happy_and_denials_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let staff = StubPorts {
                can_decide: true,
                staff_condition: Some(STAFF_CONDITION.into()),
            };

            // Happy save: row updated verbatim, version+1, accounting
            // JSON in retained key order.
            let mut tx = connection.begin().await.unwrap();
            let outcome = save_expense_accounting(&mut tx, &staff, &actor(), &row(), &input(), now())
                .await
                .unwrap();
            assert_eq!(outcome, ExpenseAccountingOutcome { id: "exp-1".into(), version: 4 });
            let saved: (String, i64, i64, String, i64) = sqlx::query_as(
                "SELECT category_account_id,amount_minor,tax_minor,accounting_json,version FROM finance_expenses WHERE id='exp-1'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(saved.0, "acct-exp");
            assert_eq!(saved.1, 10000);
            assert_eq!(saved.2, 0);
            assert_eq!(
                saved.3,
                "{\"expectedVersion\":3,\"categoryAccountId\":\"acct-exp\",\"tax\":\"0.00\",\"entryDate\":\"2026-01-15\",\"periodId\":\"period-1\",\"note\":\"Reviewed\",\"preparedBy\":\"acct-user\"}" 
            );
            assert_eq!(saved.4, 4);
            tx.rollback().await.unwrap();

            // Stale version: expected mismatch denies EXPENSE_CHANGED
            // at the version guard, row untouched.
            let mut tx = connection.begin().await.unwrap();
            let mut stale_input = input();
            stale_input.expected_version = 99;
            let error = business(
                save_expense_accounting(&mut tx, &staff, &actor(), &row(), &stale_input, now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "EXPENSE_CHANGED");
            let version: i64 = sqlx::query_scalar("SELECT version FROM finance_expenses WHERE id='exp-1'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(version, 3);
            tx.rollback().await.unwrap();

            // Not decidable: accounts-queue gate denies before writes.
            let mut tx = connection.begin().await.unwrap();
            let not_decidable = StubPorts {
                can_decide: false,
                staff_condition: Some(STAFF_CONDITION.into()),
            };
            let error = business(
                save_expense_accounting(&mut tx, &not_decidable, &actor(), &row(), &input(), now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.code, "ACCOUNTS_REVIEW_REQUIRED");
            tx.rollback().await.unwrap();

            // Unbound staff guard port fails loud before any write.
            let mut tx = connection.begin().await.unwrap();
            let unbound = StubPorts {
                can_decide: true,
                staff_condition: None,
            };
            let error = business(
                save_expense_accounting(&mut tx, &unbound, &actor(), &row(), &input(), now())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "EXPENSE_ACCOUNTING_PORT_UNAVAILABLE");
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
