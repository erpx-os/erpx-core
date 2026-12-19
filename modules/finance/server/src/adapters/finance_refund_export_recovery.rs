//! Native Finance refund export recovery read for the TsOnly GET arm
//! of the finance catch-all: `refund-instructions/{id}/export`.
//!
//! Owner successor of the TS chain in `adapters/refunds.ts`
//! (`recoverRefundExport`) and `application/refunds.ts`. The reader
//! re-executes the registered `native_finance_read_sql` plans the TS
//! repository ports bind, in the TS order and with the TS binds: the
//! instruction point read, its obligation point read, then the
//! retained export command receipt. It returns the parsed receipt
//! result (`id`, `format`, `content`, `sha256`, `rows`,
//! `confirmationRequired`) exactly as the TS application returned it.
//!
//! Gates mirror the TS wrappers: `finance.read`, then the refund
//! source-document purchased history read
//! (`withRefundPurchasedRead` with export recovery over the sibling
//! instructions in the same export), then the treasury gate
//! (`finance.pay` on a Company treasury assignment) and the
//! independent-payer check. The composition backend witnesses those
//! decisions in [`FinanceRefundReadFacts`] (the sibling refund
//! workspace facts) and this module rechecks them before reading.
//!
//! Each plan executes verbatim on the caller's serializable unit;
//! only the `?` placeholder is renumbered to Postgres `$n` form (the
//! plans used here carry no `?` inside string literals).
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::finance_refund_workspace::FinanceRefundReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_REFUND_OBLIGATION_POINT_OBLIGATION, RD_REFUND_BANK_EXPORT_RECEIPT,
    RD_REFUND_INSTRUCTION_POINT, read_statement,
};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_REFUND_EXPORT_RECOVERY_UNAVAILABLE",
        "The Finance refund export recovery is unavailable.",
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

/// Snapshot lock for the tables the export-recovery plans scan.
/// SHARE mode matches the sibling owner reads (no writer ownership).
pub async fn lock_finance_refund_export_recovery_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_refund_instructions,finance_refund_obligations,finance_parties,finance_billing_corrections,commerce_returns,command_receipts IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn valid_id(value: &str) -> Result<(), Error> {
    if value.is_empty() || value.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// Whether the actor carries a branch or department scope (the TS
/// `actor.branchId || actor.departmentId` treasury test; an empty
/// string reads as unscoped).
fn scoped(facts: &FinanceRefundReadFacts) -> bool {
    facts
        .branch_id
        .as_deref()
        .is_some_and(|value| !value.is_empty())
        || facts
            .department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
}

/// TS gate order: `finance.read`, then the witnessed purchased
/// history read, then the treasury gate (`finance.pay` plus a
/// Company treasury assignment). When package enforcement is
/// disabled the purchase fact is ignored, exactly like
/// `withRefundPurchasedRead` in the TypeScript adapters.
fn export_authorized(facts: &FinanceRefundReadFacts) -> Result<(), Error> {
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
    treasury_authorized(facts)
}

/// The TS `treasury` gate: `finance.pay` permission, then no branch
/// or department scope.
fn treasury_authorized(facts: &FinanceRefundReadFacts) -> Result<(), Error> {
    if !facts.has_pay {
        return Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ));
    }
    if scoped(facts) {
        return Err(forbidden(
            "COMPANY_TREASURY_REQUIRED",
            "Use a Company treasury assignment to access bank evidence.",
        ));
    }
    Ok(())
}

/// The TS `samePerson` port: the actor's own id or one of its IAM
/// person aliases matches a string field.
fn same_person(facts: &FinanceRefundReadFacts, value: Option<&Value>) -> bool {
    value.and_then(Value::as_str).is_some_and(|candidate| {
        candidate == facts.user_id || facts.person_user_ids.iter().any(|alias| alias == candidate)
    })
}

/// The TS `payer` independence check over the obligation row: the
/// payer must differ from both the approver and the creator.
fn payer_authorized(facts: &FinanceRefundReadFacts, owner: &Value) -> Result<(), Error> {
    treasury_authorized(facts)?;
    if same_person(facts, owner.get("approved_by")) || same_person(facts, owner.get("created_by")) {
        return Err(forbidden(
            "INDEPENDENT_PAYER_REQUIRED",
            "A different treasury officer must execute the approved obligation.",
        ));
    }
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n`. The plans used
/// here carry no `?` inside string literals, so a positional rewrite
/// is exact.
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
    let wrapped = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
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

async fn json_first(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Option<Value>, Error> {
    Ok(json_rows(c, kind, binds).await?.into_iter().next())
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

/// Refund export recovery (`refund-instructions/{id}/export`): the
/// retained export receipt result for one instruction, exactly as
/// the TS `recoverRefundExport` returned it. A missing instruction
/// or obligation is the TS 404; a missing receipt (or no export
/// command recorded on the instruction) is
/// `REFUND_EXPORT_NOT_FOUND`.
pub async fn read_finance_refund_export_recovery(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    facts: &FinanceRefundReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_id(company)?;
    valid_id(id)?;
    export_authorized(facts)?;
    let instruction = json_first(c, RD_REFUND_INSTRUCTION_POINT, &[Some(id), Some(company)])
        .await?
        .ok_or_else(|| {
            not_found(
                "REFUND_INSTRUCTION_NOT_FOUND",
                "Refund instruction not found.",
            )
        })?;
    let obligation_id = text_field(&instruction, "obligation_id")?.to_owned();
    let owner = json_first(
        c,
        FINANCE_RD_REFUND_OBLIGATION_POINT_OBLIGATION,
        &[
            Some(&obligation_id),
            Some(company),
            facts.branch_id.as_deref(),
            facts.branch_id.as_deref(),
            facts.department_id.as_deref(),
            facts.department_id.as_deref(),
        ],
    )
    .await?
    .ok_or_else(|| not_found("REFUND_NOT_FOUND", "Refund obligation not found."))?;
    payer_authorized(facts, &owner)?;
    let export_command_id = optional_text_field(&instruction, "export_command_id")?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            not_found(
                "REFUND_EXPORT_NOT_FOUND",
                "No export receipt exists for this instruction.",
            )
        })?;
    let receipt = json_first(
        c,
        RD_REFUND_BANK_EXPORT_RECEIPT,
        &[Some(export_command_id), Some(company)],
    )
    .await?
    .ok_or_else(|| {
        not_found(
            "REFUND_EXPORT_NOT_FOUND",
            "No export receipt exists for this instruction.",
        )
    })?;
    match receipt.get("result_json") {
        Some(Value::String(text)) => serde_json::from_str(text).map_err(|_| unavailable()),
        Some(value @ (Value::Object(_) | Value::Array(_))) => Ok(value.clone()),
        _ => Err(unavailable()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::downstream_reads::ReadFacts;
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
            person_user_ids: vec!["user-alias".to_owned()],
            has_pay: true,
            has_approve: false,
        }
    }

    fn code(error: &Error) -> &'static str {
        match error {
            PgTransactionError::Business(business) => business.code,
            other => panic!("expected business error, got {other:?}"),
        }
    }

    #[test]
    fn gate_order_read_then_purchase_then_treasury() {
        let denied = export_authorized(&facts(false, false, false)).unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");
        let denied = export_authorized(&facts(true, false, false)).unwrap_err();
        assert_eq!(code(&denied), "PACKAGE_REQUIRED");
        assert!(export_authorized(&facts(true, false, true)).is_ok());
        assert!(export_authorized(&facts(true, true, false)).is_ok());
        let mut no_pay = facts(true, true, false);
        no_pay.has_pay = false;
        let denied = export_authorized(&no_pay).unwrap_err();
        assert_eq!(code(&denied), "PERMISSION_REQUIRED");
        let mut branched = facts(true, true, false);
        branched.branch_id = Some("branch-1".to_owned());
        let denied = export_authorized(&branched).unwrap_err();
        assert_eq!(code(&denied), "COMPANY_TREASURY_REQUIRED");
        let mut departmented = facts(true, true, false);
        departmented.department_id = Some("dept-1".to_owned());
        let denied = export_authorized(&departmented).unwrap_err();
        assert_eq!(code(&denied), "COMPANY_TREASURY_REQUIRED");
        let mut empty_scope = facts(true, true, false);
        empty_scope.branch_id = Some(String::new());
        empty_scope.department_id = Some(String::new());
        assert!(export_authorized(&empty_scope).is_ok());
    }

    #[test]
    fn payer_blocks_approver_and_creator_aliases() {
        let actor = facts(true, true, false);
        let approved_by_self = serde_json::json!({"approved_by": "user-1", "created_by": "other"});
        let denied = payer_authorized(&actor, &approved_by_self).unwrap_err();
        assert_eq!(code(&denied), "INDEPENDENT_PAYER_REQUIRED");
        let created_by_alias =
            serde_json::json!({"approved_by": "other", "created_by": "user-alias"});
        let denied = payer_authorized(&actor, &created_by_alias).unwrap_err();
        assert_eq!(code(&denied), "INDEPENDENT_PAYER_REQUIRED");
        let independent = serde_json::json!({"approved_by": "other", "created_by": null});
        assert!(payer_authorized(&actor, &independent).is_ok());
        let no_people = serde_json::json!({});
        assert!(payer_authorized(&actor, &no_people).is_ok());
    }

    #[test]
    fn plan_binds_match_registered_statements() {
        for (kind, binds) in [
            (RD_REFUND_INSTRUCTION_POINT, 2),
            (FINANCE_RD_REFUND_OBLIGATION_POINT_OBLIGATION, 6),
            (RD_REFUND_BANK_EXPORT_RECEIPT, 2),
        ] {
            let plan = read_statement(kind).unwrap_or_else(|| panic!("{kind} registered"));
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert_eq!(
                plan.sql.matches('?').count(),
                binds,
                "{kind} placeholders outside literals"
            );
        }
    }
}
