//! Native Finance statement-package application rules.
//!
//! The decided-actor / decided-facts / authorization / replay
//! fingerprint rules of the retained TS chain
//! `adapters/finance-reporting.ts` (`withFinancePurchasedCommand`
//! with capability `finance.accounting`, purpose `settle-existing`)
//! + `application/reporting.ts` (`prepareStatementPackage` /
//!   `decideStatementPackage` permission, Company-scope and
//!   independent-reviewer branches), mirroring the landed bank-match
//!   command owner (`application` rules kept SQL-free). Composition
//!   owns the session, grants and purchase decision; this module
//!   rechecks the decided facts and never mints authority.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub type Error = PgTransactionError<BusinessError>;

/// Operations (retained TS `op` strings).
pub const PREPARE_OPERATION: &str = "finance.statement.prepare";

pub fn decide_operation(action: &str) -> String {
    format!("finance.statement.{action}")
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds;
/// `person_user_ids` mirrors `iam.personUserIds` for the
/// independent-reviewer rule. No `holding_id`: the owner-write
/// repository binds only the Company (the per-Holding pool is a
/// composition fact, unlike bank-match's statement import).
#[derive(Clone, Debug)]
pub struct FinanceStatementPackageActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
}

/// Facts composition already proved: the `finance.write` /
/// `finance.approve` grants and the `finance.accounting` purchase
/// decision (`withFinancePurchasedCommand`, purpose
/// `settle-existing`) for the command. When package enforcement is
/// disabled the purchase fact is ignored, exactly like the TS
/// boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceStatementPackageFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

pub fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_STATEMENT_PACKAGE_UNAVAILABLE",
        "The statement package command is unavailable.",
    )
    .into()
}

pub fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn permission_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
    .into()
}

fn package_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "An accounting product or included foundation is required.",
    )
    .into()
}

pub fn authorize_purchase(facts: &FinanceStatementPackageFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

/// Prepare binds `finance.write` (TS `ports.permission(_, "finance.write")`).
pub fn authorize_write(facts: &FinanceStatementPackageFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// Decide precheck, before the package row is read (TS order):
/// `issue`/`reject` bind `finance.approve`; `cancel` binds
/// `finance.write`. The cancel-by-non-preparer approve recheck runs
/// after the row read in [`authorize_cancel_recheck`].
pub fn authorize_decide_precheck(
    facts: &FinanceStatementPackageFacts,
    action: &str,
) -> Result<(), Error> {
    authorize_purchase(facts)?;
    let granted = match action {
        "issue" | "reject" => facts.has_approve_permission,
        "cancel" => facts.has_write_permission,
        _ => {
            return Err(BusinessError::invalid(
                "VALIDATION_FAILED",
                "Review the statement decision.",
            )
            .into());
        }
    };
    if !granted {
        return Err(permission_required());
    }
    Ok(())
}

/// TS: `if (action === "cancel" && !samePerson(actor, row.prepared_by))
/// ports.permission(actor, "finance.approve")` — a non-preparer
/// cancelling needs approve on top of the write precheck.
pub fn authorize_cancel_recheck(
    facts: &FinanceStatementPackageFacts,
    action: &str,
    preparer_is_actor: bool,
) -> Result<(), Error> {
    if action == "cancel" && !preparer_is_actor && !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `companyScope`: branch/department assignments are rejected
/// (403 `COMPANY_FINANCE_REQUIRED`); empty ids count as unset,
/// matching JS truthiness.
pub fn company_scope(actor: &FinanceStatementPackageActor) -> Result<(), Error> {
    let scoped = actor
        .branch_id
        .as_deref()
        .is_some_and(|value| !value.is_empty())
        || actor
            .department_id
            .as_deref()
            .is_some_and(|value| !value.is_empty());
    if scoped {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_FINANCE_REQUIRED",
            "Use a Company Finance assignment for statements and fiscal closing.",
        )
        .into());
    }
    Ok(())
}

/// TS `samePerson`: the preparer, or any linked person user id.
pub fn same_person(actor: &FinanceStatementPackageActor, user_id: &str) -> bool {
    actor.user_id == user_id || actor.person_user_ids.iter().any(|linked| linked == user_id)
}

pub fn actor_coherent(actor: &FinanceStatementPackageActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
}

pub fn sha256_hex(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Retained workflow fingerprint: SHA-256 of the canonical
/// actor/operation/record/input JSON in TS key order (same shape as
/// the landed bank-match/collection commands; the TS `replay`
/// port's `replayCommand` hash input).
pub fn fingerprint(
    actor: &FinanceStatementPackageActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    let authority = actor
        .authority
        .as_ref()
        .map_or_else(String::new, |value| format!(",\"authority\":{value}"));
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{}{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_string(&actor.user_id),
        json_string(&actor.assignment_id),
        json_string(&actor.role),
        authority,
        json_string(&actor.company_id),
        optional_string(&actor.branch_id),
        optional_string(&actor.department_id),
        json_string(operation),
        json_string(record_id),
        input_json,
    ))
}

/// Receipt authority object (TS envelope): role, assignment, iam,
/// the authority facts, then the Company scope (scope keys win
/// collisions).
pub fn authority_value(actor: &FinanceStatementPackageActor) -> Value {
    let mut authority = serde_json::Map::new();
    authority.insert("role".to_owned(), json!(actor.role));
    authority.insert("assignmentId".to_owned(), json!(actor.assignment_id));
    if let Some(iam) = &actor.iam {
        authority.insert("iam".to_owned(), iam.clone());
    }
    if let Some(Value::Object(fields)) = &actor.authority {
        for (key, value) in fields {
            authority.insert(key.clone(), value.clone());
        }
    }
    authority.insert("companyId".to_owned(), json!(actor.company_id));
    authority.insert(
        "branchId".to_owned(),
        actor.branch_id.clone().map_or(Value::Null, Value::String),
    );
    authority.insert(
        "departmentId".to_owned(),
        actor
            .department_id
            .clone()
            .map_or(Value::Null, Value::String),
    );
    Value::Object(authority)
}
