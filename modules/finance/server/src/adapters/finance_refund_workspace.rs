//! Native Finance refund workspace reads for the two TsOnly GET arms
//! of the finance catch-all: `refunds` (list) and `refunds/{id}`.
//!
//! Owner successors of the TS chains in `adapters/refunds.ts` and
//! `application/refunds.ts`. Each reader re-executes the registered
//! `native_finance_read_sql` plans the TS repository ports bind, in
//! the TS order and with the TS binds, and applies the TS application
//! shaping (workspace flags, source-purchase presentation branching).
//!
//! Gates mirror the TS wrappers: the list requires `finance.read`
//! plus the `finance.banking` purchased history read
//! (`withFinancePurchasedRead`); the workspace requires
//! `finance.read` plus the refund source-document history
//! (`requireFinanceDocumentHistory` through
//! `withRefundBankEvidenceWorkspace`). The composition backend
//! witnesses those decisions in [`FinanceRefundReadFacts`] and this
//! module rechecks them before reading.
//!
//! Two TS wrapper facts stay composition-owned because the retained
//! bank-evidence scope is a transaction-scoped witness, not plain
//! SQL: the source purchase returned by `refundSourcePurchase`
//! (capability plus settle-existing flag, which drives the
//! history-only / source-only presentation branching) and the bank
//! scope results (per-instruction importable flags, functional
//! currencies, and the scoped candidate ids after the marked-row
//! provenance filter). They arrive in
//! [`FinanceRefundWorkspaceFacts`]; this module validates and
//! applies them exactly where the TS adapter spreads them.
//!
//! Each plan executes verbatim on the caller's serializable unit; only
//! the `?` placeholder is renumbered to Postgres `$n` form (the plans
//! used here carry no `?` inside string literals).
use erpx_commerce_server::public::native_commerce_read_sql::read_statement as commerce_read_statement;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};
use std::collections::HashSet;

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_REFUND_BANK_PLAIN, FINANCE_RD_REFUND_BANK_RELEVANT,
    FINANCE_RD_REFUND_OBLIGATION_PAGE, FINANCE_RD_REFUND_OBLIGATION_POINT_OBLIGATION,
    RD_ASSET_POLICY_WORKSPACE_PERIODS, RD_REFUND_WORKSPACE_FX_ACCOUNTS,
    RD_REFUND_WORKSPACE_INSTRUCTIONS, read_statement,
};

type Error = PgTransactionError<BusinessError>;

/// Commerce read-plan kinds for the refund cash-account ports
/// (`commerce_rd_*` in the Commerce statement registry; resolved
/// through its public `read_statement`, bind counts asserted).
const COMMERCE_RD_SERVICE_REFUND_CASH_OWNER_SHAPE: &str =
    "commerce_rd_service_refund_cash_owner_shape";
const COMMERCE_RD_SERVICE_REFUND_CASH_ACCOUNTS: &str = "commerce_rd_service_refund_cash_accounts";
const COMMERCE_RD_REFUND_CASH_ACCOUNTS: &str = "commerce_rd_refund_cash_accounts";

/// Permission, purchase and actor-scope facts for the refund reads.
/// `read.purchased` witnesses the applicable history read: the
/// `finance.banking` capability for the list, the refund
/// source-document history for the workspace. `person_user_ids` is
/// the TS `iam.personUserIds` alias set behind `samePerson`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FinanceRefundReadFacts {
    pub read: ReadFacts,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub has_pay: bool,
    pub has_approve: bool,
}

/// Caller-supplied TS wrapper facts for the workspace read, in the
/// shapes the TS adapter returns them. `source_purchase` is the
/// `refundSourcePurchase` result (`undefined` under disabled
/// enforcement, hence `None`). `bank_candidate_ids` is the id set
/// the bank-evidence scope returned for this owner after its
/// marked-row provenance filter; the reader restricts the plan
/// rows to it, preserving plan order exactly like the TS filter.
#[derive(Clone, Debug, PartialEq)]
pub struct FinanceRefundWorkspaceFacts {
    pub source_purchase: Option<Value>,
    pub bank_importable: Value,
    pub bank_functional_currencies: Value,
    pub bank_candidate_ids: Vec<String>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_REFUND_WORKSPACE_UNAVAILABLE",
        "The Finance refund workspace is unavailable.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn not_found(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::NotFound, code, message).into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Snapshot lock for the tables the refund workspace plans scan.
/// SHARE mode matches the sibling owner reads (no writer ownership).
pub async fn lock_finance_refund_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_refund_obligations,finance_refund_instructions,finance_accounts,finance_charts,finance_periods,finance_bank_transactions,finance_bank_statements,finance_parties,finance_billing_corrections,finance_invoices,finance_payments,finance_customer_receipts,finance_allocations,finance_journals,finance_journal_lines,finance_financial_events,money_transaction_snapshots,command_receipts,commerce_returns,commerce_orders,commerce_fulfillments,commerce_fulfillment_lines,commerce_order_lines,commerce_settings IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn valid_company(company: &str) -> Result<(), Error> {
    if company.is_empty() || company.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// TS gate order shared by both refund reads: `finance.read`, then
/// the witnessed purchased history read. When package enforcement
/// is disabled the purchase fact is ignored, exactly like
/// `withFinancePurchasedRead` / `withRefundBankEvidenceWorkspace`.
fn refund_authorized(facts: &FinanceRefundReadFacts) -> Result<(), Error> {
    if !facts.read.has_permission {
        return Err(forbidden(
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    if !facts.read.enforcement_disabled && !facts.read.purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "This package does not permit the requested work.",
        ));
    }
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n`. The plans used here
/// carry no `?` inside string literals, so a positional rewrite is exact.
fn postgres_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut position = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            position += 1;
            out.push('$');
            out.push_str(&position.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

/// Execute one plan SQL text whose binds are all text (or null).
async fn json_rows_sql(
    c: &mut PgConnection,
    sql: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let wrapped = format!("SELECT to_jsonb(t)::text FROM ({}) t", postgres_sql(sql));
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(wrapped));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    statement
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect()
}

/// Execute a Finance read plan whose binds are all text (or null).
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    json_rows_sql(c, plan.sql, binds).await
}

async fn json_first(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Option<Value>, Error> {
    Ok(json_rows(c, kind, binds).await?.into_iter().next())
}

/// Execute a Commerce read plan whose binds are all text (or null).
async fn commerce_json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = commerce_read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    json_rows_sql(c, plan.sql, binds).await
}

async fn commerce_json_first(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Option<Value>, Error> {
    Ok(commerce_json_rows(c, kind, binds).await?.into_iter().next())
}

fn text_field<'a>(row: &'a Value, field: &str) -> Result<&'a str, Error> {
    row.get(field)
        .and_then(Value::as_str)
        .ok_or_else(unavailable)
}

/// The TS `?? null` bind: a missing or JSON-null field reads as no
/// bind; anything else must be text.
fn optional_text_field<'a>(row: &'a Value, field: &str) -> Result<Option<&'a str>, Error> {
    match row.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(unavailable()),
    }
}

fn number_field(row: &Value, field: &str) -> Result<i64, Error> {
    match row.get(field) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64))
            .ok_or_else(unavailable),
        Some(Value::String(text)) => text.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

/// The TS `samePerson` port: the actor's own id or one of its IAM
/// person aliases matches a string field.
fn same_person(facts: &FinanceRefundReadFacts, value: &Value) -> bool {
    value.as_str().is_some_and(|candidate| {
        candidate == facts.user_id || facts.person_user_ids.iter().any(|alias| alias == candidate)
    })
}

fn branch(facts: &FinanceRefundReadFacts) -> Option<&str> {
    facts.branch_id.as_deref()
}

fn department(facts: &FinanceRefundReadFacts) -> Option<&str> {
    facts.department_id.as_deref()
}

/// List scope binds `[userId, company, branch, branch, dept, dept]`,
/// exactly the TS `scope()` argument list after the user id.
fn list_binds<'a>(facts: &'a FinanceRefundReadFacts, company: &'a str) -> [Option<&'a str>; 6] {
    [
        Some(&facts.user_id),
        Some(company),
        branch(facts),
        branch(facts),
        department(facts),
        department(facts),
    ]
}

/// Obligation point binds `[id, company, branch, branch, dept, dept]`.
fn obligation_binds<'a>(
    facts: &'a FinanceRefundReadFacts,
    company: &'a str,
    id: &'a str,
) -> [Option<&'a str>; 6] {
    [
        Some(id),
        Some(company),
        branch(facts),
        branch(facts),
        department(facts),
        department(facts),
    ]
}

/// The TS presentation derivation from the source purchase:
/// history-only when the source capability cannot settle existing
/// documents, source-only when it is not `finance.banking`.
fn presentation(facts: &FinanceRefundWorkspaceFacts) -> Result<(bool, bool), Error> {
    let Some(source) = &facts.source_purchase else {
        return Ok((false, false));
    };
    let settle_existing = source
        .get("settleExisting")
        .and_then(Value::as_bool)
        .ok_or_else(unavailable)?;
    let capability = source
        .get("capability")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?;
    Ok((!settle_existing, capability != "finance.banking"))
}

/// Restrict bank candidates to the scoped id set, preserving order
/// exactly like the TS `bankScope.candidates` filter result.
fn restrict_bank_candidates(rows: Vec<Value>, ids: &[String]) -> Vec<Value> {
    let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
    rows.into_iter()
        .filter(|row| {
            row.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| wanted.contains(id))
        })
        .collect()
}

/// The Commerce `refundCashAccounts` port: the Service-shape probe
/// chooses the Service receipt account list, otherwise the ordinary
/// chart cash-account list.
async fn refund_cash_accounts(
    c: &mut PgConnection,
    company: &str,
    owner: &Value,
) -> Result<Vec<Value>, Error> {
    let owner_id = text_field(owner, "id")?;
    let shape = commerce_json_first(
        c,
        COMMERCE_RD_SERVICE_REFUND_CASH_OWNER_SHAPE,
        &[Some(owner_id), Some(company)],
    )
    .await?;
    if shape.is_some() {
        return commerce_json_rows(
            c,
            COMMERCE_RD_SERVICE_REFUND_CASH_ACCOUNTS,
            &[Some(company), Some(owner_id)],
        )
        .await;
    }
    commerce_json_rows(
        c,
        COMMERCE_RD_REFUND_CASH_ACCOUNTS,
        &[
            Some(company),
            Some(text_field(owner, "chart_id")?),
            Some(text_field(owner, "balance_account_id")?),
            optional_text_field(owner, "billing_correction_id")?,
        ],
    )
    .await
}

/// The relevant-bank plan carries integer binds (direction sign and
/// outstanding minor), so it executes with typed binds instead of
/// the all-text helper.
async fn relevant_bank_rows(
    c: &mut PgConnection,
    company: &str,
    currency: &str,
    cash_ids: &str,
    sign: i64,
    outstanding_minor: i64,
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(FINANCE_RD_REFUND_BANK_RELEVANT).ok_or_else(unavailable)?;
    if plan.bind_count != 5 {
        return Err(unavailable());
    }
    let wrapped = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(wrapped))
        .bind(company)
        .bind(currency)
        .bind(cash_ids)
        .bind(sign)
        .bind(outstanding_minor)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect()
}

/// Refund list (`GET refunds`): the Company-scoped obligation page,
/// exactly as the TS `listRefunds` returned the bare rows array.
pub async fn read_finance_refund_list(
    c: &mut PgConnection,
    company: &str,
    facts: &FinanceRefundReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    refund_authorized(facts)?;
    let rows = json_rows(
        c,
        FINANCE_RD_REFUND_OBLIGATION_PAGE,
        &list_binds(facts, company),
    )
    .await?;
    Ok(Value::Array(rows))
}

/// Refund workspace (`GET refunds/{id}`): the obligation with its
/// instructions, cash accounts, open periods, bank candidates and
/// FX accounts, plus the TS independence flags and the wrapper
/// spread keys, exactly as the TS `refundWorkspace` returned them.
/// A missing obligation is the TS `REFUND_NOT_FOUND` 404.
pub async fn read_finance_refund_workspace(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    facts: &FinanceRefundReadFacts,
    workspace: &FinanceRefundWorkspaceFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    refund_authorized(facts)?;
    if !workspace.bank_importable.is_object() || !workspace.bank_functional_currencies.is_object() {
        return Err(unavailable());
    }
    let (history_only, source_only) = presentation(workspace)?;
    let owner = json_first(
        c,
        FINANCE_RD_REFUND_OBLIGATION_POINT_OBLIGATION,
        &obligation_binds(facts, company, id),
    )
    .await?
    .ok_or_else(|| not_found("REFUND_NOT_FOUND", "Refund obligation not found."))?;
    let instructions = json_rows(c, RD_REFUND_WORKSPACE_INSTRUCTIONS, &[Some(id)]).await?;
    let accounts = refund_cash_accounts(c, company, &owner).await?;
    let periods = json_rows(c, RD_ASSET_POLICY_WORKSPACE_PERIODS, &[Some(company)]).await?;
    let fx_accounts = json_rows(
        c,
        RD_REFUND_WORKSPACE_FX_ACCOUNTS,
        &[Some(company), Some(text_field(&owner, "chart_id")?)],
    )
    .await?;
    let bank_access = facts.has_pay && facts.branch_id.is_none() && facts.department_id.is_none();
    let bank = if !bank_access || history_only {
        Vec::new()
    } else if source_only {
        if accounts.is_empty() {
            Vec::new()
        } else {
            let cash_ids = accounts
                .iter()
                .map(|account| text_field(account, "id").map(str::to_owned))
                .collect::<Result<Vec<String>, Error>>()?
                .join(",");
            let sign = if text_field(&owner, "direction")? == "outgoing" {
                -1
            } else {
                1
            };
            let rows = relevant_bank_rows(
                c,
                company,
                text_field(&owner, "currency")?,
                &cash_ids,
                sign,
                number_field(&owner, "outstanding_minor")?,
            )
            .await?;
            restrict_bank_candidates(rows, &workspace.bank_candidate_ids)
        }
    } else {
        let rows = json_rows(
            c,
            FINANCE_RD_REFUND_BANK_PLAIN,
            &[Some(company), Some(text_field(&owner, "currency")?)],
        )
        .await?;
        restrict_bank_candidates(rows, &workspace.bank_candidate_ids)
    };
    let created_by = owner.get("created_by").cloned().unwrap_or(Value::Null);
    let can_approve = facts.has_approve
        && !same_person(facts, &created_by)
        && !same_person(
            facts,
            owner.get("return_requested_by").unwrap_or(&Value::Null),
        );
    let can_pay = bank_access
        && !same_person(facts, &created_by)
        && !same_person(facts, owner.get("approved_by").unwrap_or(&Value::Null));
    let mut shaped = serde_json::json!({
        "owner": owner,
        "instructions": instructions,
        "accounts": accounts,
        "periods": periods,
        "bank": bank,
        "fxAccounts": fx_accounts,
        "canApprove": can_approve,
        "canPay": can_pay,
        "canReviewException": facts.has_approve,
        "userId": facts.user_id,
    });
    let Some(map) = shaped.as_object_mut() else {
        return Err(unavailable());
    };
    if let Some(source_purchase) = &workspace.source_purchase {
        map.insert("sourcePurchase".to_owned(), source_purchase.clone());
    }
    // The TS adapter spreads the importable map only when the owner
    // has instructions, and the functional currencies only when the
    // scope recorded any.
    let has_instructions = map
        .get("instructions")
        .and_then(Value::as_array)
        .is_some_and(|list| !list.is_empty());
    if has_instructions {
        map.insert(
            "bankEvidenceImportable".to_owned(),
            workspace.bank_importable.clone(),
        );
    }
    let has_functional = workspace
        .bank_functional_currencies
        .as_object()
        .is_some_and(|object| !object.is_empty());
    if has_functional {
        map.insert(
            "bankEvidenceFunctionalCurrencies".to_owned(),
            workspace.bank_functional_currencies.clone(),
        );
    }
    Ok(shaped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(
        has_permission: bool,
        purchased: bool,
        enforcement_disabled: bool,
    ) -> FinanceRefundReadFacts {
        FinanceRefundReadFacts {
            read: ReadFacts {
                has_permission,
                purchased,
                enforcement_disabled,
            },
            user_id: "user-1".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: vec!["user-1-alias".to_owned()],
            has_pay: true,
            has_approve: true,
        }
    }

    fn workspace_facts(source_purchase: Option<Value>) -> FinanceRefundWorkspaceFacts {
        FinanceRefundWorkspaceFacts {
            source_purchase,
            bank_importable: serde_json::json!({}),
            bank_functional_currencies: serde_json::json!({}),
            bank_candidate_ids: Vec::new(),
        }
    }

    fn code(error: &Error) -> (&'static str, &'static str) {
        match error {
            PgTransactionError::Business(error) => (error.code, error.message),
            PgTransactionError::Persistence(error) => (error.code, error.code),
        }
    }

    #[test]
    fn gate_order_permission_then_purchase() {
        let denied = facts(false, false, false);
        assert_eq!(
            code(&refund_authorized(&denied).unwrap_err()).0,
            "FINANCE_PERMISSION_REQUIRED"
        );
        let unpaid = facts(true, false, false);
        let error = refund_authorized(&unpaid).unwrap_err();
        assert_eq!(code(&error).0, "PACKAGE_REQUIRED");
        assert_eq!(
            code(&error).1,
            "This package does not permit the requested work."
        );
        let disabled = facts(true, false, true);
        assert!(refund_authorized(&disabled).is_ok());
        let open = facts(true, true, false);
        assert!(refund_authorized(&open).is_ok());
    }

    #[test]
    fn plan_binds_match_registered_statements() {
        for (kind, binds) in [
            (FINANCE_RD_REFUND_OBLIGATION_PAGE, 6),
            (FINANCE_RD_REFUND_OBLIGATION_POINT_OBLIGATION, 6),
            (RD_REFUND_WORKSPACE_INSTRUCTIONS, 1),
            (RD_ASSET_POLICY_WORKSPACE_PERIODS, 1),
            (RD_REFUND_WORKSPACE_FX_ACCOUNTS, 2),
            (FINANCE_RD_REFUND_BANK_PLAIN, 2),
            (FINANCE_RD_REFUND_BANK_RELEVANT, 5),
        ] {
            assert_eq!(read_statement(kind).unwrap().bind_count, binds, "{kind}");
        }
        for (kind, binds) in [
            (COMMERCE_RD_SERVICE_REFUND_CASH_OWNER_SHAPE, 2),
            (COMMERCE_RD_SERVICE_REFUND_CASH_ACCOUNTS, 2),
            (COMMERCE_RD_REFUND_CASH_ACCOUNTS, 4),
        ] {
            assert_eq!(
                commerce_read_statement(kind).unwrap().bind_count,
                binds,
                "{kind}"
            );
        }
    }

    #[test]
    fn same_person_matches_id_and_alias_only() {
        let actor = facts(true, true, false);
        assert!(same_person(&actor, &serde_json::json!("user-1")));
        assert!(same_person(&actor, &serde_json::json!("user-1-alias")));
        assert!(!same_person(&actor, &serde_json::json!("user-2")));
        assert!(!same_person(&actor, &Value::Null));
        assert!(!same_person(&actor, &serde_json::json!(7)));
    }

    #[test]
    fn presentation_branches_from_source_purchase() {
        assert_eq!(
            presentation(&workspace_facts(None)).unwrap(),
            (false, false)
        );
        let banking = workspace_facts(Some(serde_json::json!({
            "capability": "finance.banking", "settleExisting": true,
        })));
        assert_eq!(presentation(&banking).unwrap(), (false, false));
        let settled_source = workspace_facts(Some(serde_json::json!({
            "capability": "finance.sales-posting", "settleExisting": true,
        })));
        assert_eq!(presentation(&settled_source).unwrap(), (false, true));
        let history_only = workspace_facts(Some(serde_json::json!({
            "capability": "finance.banking", "settleExisting": false,
        })));
        assert_eq!(presentation(&history_only).unwrap(), (true, false));
        let malformed = workspace_facts(Some(serde_json::json!({"capability": 3})));
        assert!(presentation(&malformed).is_err());
    }

    #[test]
    fn candidate_restriction_preserves_plan_order() {
        let rows = vec![
            serde_json::json!({"id": "b1"}),
            serde_json::json!({"id": "b2"}),
            serde_json::json!({"id": "b3"}),
        ];
        let kept = restrict_bank_candidates(rows, &["b3".to_owned(), "b1".to_owned()]);
        assert_eq!(
            kept,
            vec![
                serde_json::json!({"id": "b1"}),
                serde_json::json!({"id": "b3"}),
            ]
        );
    }

    #[test]
    fn scope_binds_follow_ts_argument_order() {
        let mut actor = facts(true, true, false);
        actor.branch_id = Some("branch-1".to_owned());
        assert_eq!(
            list_binds(&actor, "company-1"),
            [
                Some("user-1"),
                Some("company-1"),
                Some("branch-1"),
                Some("branch-1"),
                None,
                None,
            ]
        );
        assert_eq!(
            obligation_binds(&actor, "company-1", "refund-1"),
            [
                Some("refund-1"),
                Some("company-1"),
                Some("branch-1"),
                Some("branch-1"),
                None,
                None,
            ]
        );
    }
}
