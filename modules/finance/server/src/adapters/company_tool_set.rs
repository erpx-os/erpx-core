//! Native Finance company-tool set command.
//!
//! Owner successor of the retained TS chain
//! `application/company-tools.ts` (`setFinanceCompanyTool`) over
//! `adapters/finance-company-tools.ts` for
//! `POST .../finance/company-tools` (200). The write commits through
//! the admitted owner-write kind `collab_finance_company_tool_set`
//! with the workflow receipt envelope, exactly like the TS
//! `nativeFinanceCommit` transport. Replay reads `command_receipts`
//! first: the retained fingerprint (SHA-256 of the canonical
//! actor/operation/record/input JSON, in the TS key order) binds the
//! `${company}:${tool}` record id. Lead decision D1: no
//! authority/iam projection is built at composition, so a TS-minted
//! key replayed after cutover mismatches the fingerprint and fails
//! closed 409 `IDEMPOTENCY_CONFLICT` (never a wrong stored result);
//! Rust-minted receipts replay consistently on Rust. The retained version guard
//! (`COALESCE((SELECT version ...),0)=expectedVersion`) is rechecked
//! as the current-version read on the same locked unit. Composition
//! owns the session, the `finance.write` permission, the purchase
//! decision (capability and purpose derive from the tool and the
//! enabled flag in `finance-company-tools.ts`) and the serializable
//! unit (see [`FinanceCompanyToolSetFacts`]); this module rechecks
//! the decided facts and never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const SET_KIND: &str = "collab_finance_company_tool_set";
const SET_OPERATION: &str = "finance.tool.set";

/// Exact browser request shape of `financeToolSchema`. Unknown keys
/// are ignored (Zod strips them); the service validates the tool
/// allow-list, the version bound and the trimmed reason.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct CompanyToolSetInput {
    pub tool: String,
    pub enabled: bool,
    pub expected_version: i64,
    pub reason: String,
}


/// Result retained by the TS set commit (`SetCompanyToolResult`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SetCompanyToolResult {
    pub id: String,
    pub version: i64,
    pub enabled: bool,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds.
#[derive(Clone, Debug)]
pub struct FinanceCompanyToolSetActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Facts composition already proved: the `finance.write` grant and
/// the purchase decision (`withFinancePurchasedCommand` in TS) for
/// the command purpose. When package enforcement is disabled the
/// purchase fact is ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceCompanyToolSetFacts {
    pub has_write_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Validated set facts: trimmed reason pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedCompanyToolSet {
    pub tool: String,
    pub enabled: bool,
    pub expected_version: i64,
    pub reason: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_COMPANY_TOOL_SET_UNAVAILABLE",
        "The company tool set is unavailable.",
    )
    .into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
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

fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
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

/// Snapshot lock for the table the set command reads and writes.
/// Shared mode matches the sibling list read and owner commands.
pub async fn lock_company_tool_set_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_company_tools IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

/// JS string length (UTF-16 code units), the unit Zod min/max measure.
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Purchase capability of the TS adapter: the advanced tools settle
/// under `finance.advanced`, every other tool under
/// `finance.accounting`.
pub fn company_tool_capability(tool: &str) -> &'static str {
    match tool {
        "instruments" | "group_reporting" => "finance.advanced",
        _ => "finance.accounting",
    }
}

fn valid_tool(tool: &str) -> bool {
    matches!(
        tool,
        "planning"
            | "bank_automation"
            | "collections"
            | "business_contracts"
            | "instruments"
            | "asset_policies"
            | "group_reporting"
    )
}

/// Mirror `financeToolSchema`: an allow-listed tool, a boolean
/// enabled flag (type-level), a nonnegative integer expected
/// version and a trimmed reason of 3..=2000 UTF-16 units.
pub fn validate_company_tool_input(
    input: &CompanyToolSetInput,
) -> Result<PreparedCompanyToolSet, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(|| {
        BusinessError::invalid("VALIDATION_FAILED", "Review the company tool change.")
    })?;
    if !valid_tool(&input.tool) || input.expected_version < 0 {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the company tool change.",
        ));
    }
    Ok(PreparedCompanyToolSet {
        tool: input.tool.clone(),
        enabled: input.enabled,
        expected_version: input.expected_version,
        reason,
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Canonical parsed-input JSON in TS schema key order (the byte
/// shape `JSON.stringify` hashes for replay).
fn set_input_json(prepared: &PreparedCompanyToolSet) -> String {
    format!(
        "{{\"tool\":{},\"enabled\":{},\"expectedVersion\":{},\"reason\":{}}}",
        json_string(&prepared.tool),
        prepared.enabled,
        prepared.expected_version,
        json_string(&prepared.reason),
    )
}

fn sha256_hex(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
}

/// Retained workflow fingerprint: SHA-256 of the canonical
/// actor/operation/record/input JSON in TS key order. An absent TS
/// authority omits its key; absent branch/department bind as null,
/// matching the landed collection fingerprint convention.
fn fingerprint(
    actor: &FinanceCompanyToolSetActor,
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
fn authority_value(actor: &FinanceCompanyToolSetActor) -> Value {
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

fn authorize_purchase(facts: &FinanceCompanyToolSetFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceCompanyToolSetFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn actor_coherent(actor: &FinanceCompanyToolSetActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

struct ReceiptRow {
    operation: String,
    request_hash: String,
    record_id: String,
    result_json: String,
}

async fn read_receipt(
    c: &mut PgConnection,
    command: &CommandKey,
) -> Result<Option<ReceiptRow>, Error> {
    let saved = sqlx::query(
        "SELECT operation,request_hash,record_id,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    saved
        .map(|row| {
            Ok(ReceiptRow {
                operation: row.try_get("operation")?,
                request_hash: row.try_get("request_hash")?,
                record_id: row.try_get("record_id")?,
                result_json: row
                    .try_get::<Option<String>, _>("result_json")?
                    .ok_or_else(unavailable)?,
            })
        })
        .transpose()
}

/// Stored-receipt replay (TS `replay` port): a stored receipt is
/// verified with its own record id; a miss returns `None` and the
/// caller mints the fresh record id.
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceCompanyToolSetActor,
    command: &CommandKey,
    operation: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, &receipt.record_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

/// Current tool version (`COALESCE(...,0)` of the retained guard):
/// an absent row reads as version 0.
async fn read_current_version(
    c: &mut PgConnection,
    company: &str,
    tool: &str,
) -> Result<i64, Error> {
    let version: Option<i64> = sqlx::query_scalar(
        "SELECT version FROM finance_company_tools WHERE company_id=$1 AND tool=$2",
    )
    .bind(company)
    .bind(tool)
    .fetch_optional(&mut *c)
    .await?;
    Ok(version.unwrap_or(0))
}

/// Commit one admitted owner write with its workflow receipt
/// envelope on the caller's unit.
struct ToolCommit<'a, T> {
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    record_id: &'a str,
    request_hash: &'a str,
    result: &'a T,
}

async fn commit<T>(
    c: &mut PgConnection,
    actor: &FinanceCompanyToolSetActor,
    arg: ToolCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ToolCommit {
        values,
        key,
        now,
        record_id,
        request_hash,
        result,
    } = arg;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(SET_OPERATION.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let outcome = execute_command(SET_KIND, values, key.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.rows != 1 || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

/// Positional binds of `collab_finance_company_tool_set`, in the
/// retained TS order.
fn set_values(
    prepared: &PreparedCompanyToolSet,
    version: i64,
    actor: &FinanceCompanyToolSetActor,
    now: i64,
) -> Vec<Value> {
    let enabled_flag = if prepared.enabled { 1 } else { 0 };
    vec![
        json!(actor.company_id),
        json!(prepared.tool),
        json!(enabled_flag),
        json!(version),
        json!(actor.user_id),
        json!(prepared.reason),
        json!(now),
    ]
}

/// Set one Company tool flag on the caller's open serializable
/// transaction (lock the sources first with
/// [`lock_company_tool_set_sources`]). Retained order: purchase +
/// write permission, schema validation, replay, version guard,
/// then the set commit.
pub async fn set_company_tool(
    c: &mut PgConnection,
    actor: &FinanceCompanyToolSetActor,
    facts: &FinanceCompanyToolSetFacts,
    command: &CommandKey,
    input: &CompanyToolSetInput,
    now: i64,
) -> Result<SetCompanyToolResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_company_tool_input(input).map_err(Error::from)?;
    let input_json = set_input_json(&prepared);
    let id = format!("{}:{}", actor.company_id, prepared.tool);
    if let Some(raw) = replay_stored(c, actor, command, SET_OPERATION, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let current = read_current_version(c, &actor.company_id, &prepared.tool).await?;
    if current != prepared.expected_version {
        return Err(conflict(
            "STALE_VERSION",
            "Reload the company tools before changing this tool.",
        ));
    }
    let version = prepared.expected_version + 1;
    let request_hash = fingerprint(actor, SET_OPERATION, &id, &input_json);
    let result = SetCompanyToolResult {
        id: id.clone(),
        version,
        enabled: prepared.enabled,
    };
    commit(
        c,
        actor,
        ToolCommit {
            values: set_values(&prepared, version, actor, now),
            key: command,
            now,
            record_id: &id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(error) => error.code,
        }
    }

    fn input(tool: &str, enabled: bool, expected_version: i64, reason: &str) -> CompanyToolSetInput {
        CompanyToolSetInput {
            tool: tool.to_owned(),
            enabled,
            expected_version,
            reason: reason.to_owned(),
        }
    }

    #[test]
    fn validate_mirrors_schema_bounds() {
        let ok = validate_company_tool_input(&input("planning", true, 0, "  Enable planning.  "))
            .unwrap();
        assert_eq!(ok.reason, "Enable planning.");
        assert_eq!(ok.expected_version, 0);
        for bad in [
            input("unknown_tool", true, 0, "Enable planning."),
            input("planning", true, -1, "Enable planning."),
            input("planning", true, 0, "ab"),
            input("planning", true, 0, "   "),
        ] {
            let error = validate_company_tool_input(&bad).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        let long = "x".repeat(2001);
        assert!(validate_company_tool_input(&input("planning", true, 0, &long)).is_err());
    }

    #[test]
    fn capability_maps_advanced_tools_only() {
        assert_eq!(company_tool_capability("instruments"), "finance.advanced");
        assert_eq!(company_tool_capability("group_reporting"), "finance.advanced");
        for tool in [
            "planning",
            "bank_automation",
            "collections",
            "business_contracts",
            "asset_policies",
        ] {
            assert_eq!(company_tool_capability(tool), "finance.accounting", "{tool}");
        }
    }

    #[test]
    fn input_json_pins_schema_key_order() {
        let prepared = PreparedCompanyToolSet {
            tool: "planning".to_owned(),
            enabled: true,
            expected_version: 2,
            reason: "Enable planning.".to_owned(),
        };
        assert_eq!(
            set_input_json(&prepared),
            r#"{"tool":"planning","enabled":true,"expectedVersion":2,"reason":"Enable planning."}"#
        );
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        let unpurchased = authorize_write(&FinanceCompanyToolSetFacts {
            has_write_permission: false,
            purchased: false,
            enforcement_disabled: false,
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");
        let denied = authorize_write(&FinanceCompanyToolSetFacts {
            has_write_permission: false,
            purchased: true,
            enforcement_disabled: false,
        })
        .unwrap_err();
        assert_eq!(code(&denied), "PERMISSION_REQUIRED");
        assert!(
            authorize_write(&FinanceCompanyToolSetFacts {
                has_write_permission: true,
                purchased: false,
                enforcement_disabled: true,
            })
            .is_ok()
        );
    }

    #[test]
    fn set_values_pin_retained_bind_order() {
        let prepared = PreparedCompanyToolSet {
            tool: "collections".to_owned(),
            enabled: false,
            expected_version: 4,
            reason: "Pause collections.".to_owned(),
        };
        let actor = FinanceCompanyToolSetActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "accountant".to_owned(),
            authority: None,
            iam: None,
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
        };
        assert_eq!(
            set_values(&prepared, 5, &actor, 99),
            vec![
                json!("company-1"),
                json!("collections"),
                json!(0),
                json!(5),
                json!("user-1"),
                json!("Pause collections."),
                json!(99),
            ]
        );
        assert_eq!(SET_KIND, "collab_finance_company_tool_set");
        assert_eq!(SET_OPERATION, "finance.tool.set");
    }
}
