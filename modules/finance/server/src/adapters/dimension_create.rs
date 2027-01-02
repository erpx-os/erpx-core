//! Native Finance dimension create command.
//!
//! Owner successor of the retained TS chain
//! `application/books.ts` (`createFinanceDimension`) over
//! `adapters/finance-books.ts` for
//! `POST .../finance/dimensions` (201). The write commits through
//! the admitted owner-write kind `collab_books_dimension` with the
//! workflow receipt envelope, exactly like the TS
//! `nativeFinanceCommit` transport. Replay reads `command_receipts`
//! first: the retained fingerprint (SHA-256 of the canonical
//! actor/operation/record/input JSON, in the TS key order) binds the
//! stored dimension id, so a key replayed across the TS/Rust cutover
//! returns the stored result and a mismatched key fails 409
//! `IDEMPOTENCY_CONFLICT`. Composition owns the session, the
//! `finance.write` permission, the shared-configuration purchase
//! decision (any granted Finance reference capability at new-work
//! purpose; see the composition backend) and the serializable unit
//! (see [`FinanceDimensionCreateFacts`]); this module rechecks the
//! decided facts and never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeSet;

type Error = PgTransactionError<BusinessError>;

const DIMENSION_KIND: &str = "collab_books_dimension";
const DIMENSION_OPERATION: &str = "finance.dimension.create";

/// One dimension value input (`values[]` of `dimensionSchema`).
#[derive(Clone, Debug, Default, Deserialize)]
pub struct DimensionValueInput {
    pub code: String,
    pub name: String,
}

/// Exact browser request shape of `dimensionSchema`. Unknown keys
/// are ignored (Zod strips them); `required` defaults to false like
/// the Zod `.default(false)`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DimensionCreateInput {
    pub code: String,
    pub name: String,
    pub required: bool,
    pub values: Vec<DimensionValueInput>,
}

/// Result retained by the TS dimension commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DimensionCreateResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// One validated dimension value: trimmed code and name pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedDimensionValue {
    pub code: String,
    pub name: String,
}

/// Validated dimension facts: trimmed name and value labels pinned;
/// the dimension `code` is kept verbatim (the Zod regex does not
/// trim it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedDimension {
    pub code: String,
    pub name: String,
    pub required: bool,
    pub values: Vec<PreparedDimensionValue>,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds.
#[derive(Clone, Debug)]
pub struct FinanceDimensionCreateActor {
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
/// the shared-configuration purchase decision
/// (`withFinanceConfigurationCommand` in TS) for new work. When
/// package enforcement is disabled the purchase fact is ignored,
/// exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceDimensionCreateFacts {
    pub has_write_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_DIMENSION_CREATE_UNAVAILABLE",
        "The dimension create is unavailable.",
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

/// Snapshot lock for the dimension definition/value tables the
/// create command writes. Shared mode matches the sibling owner
/// commands.
pub async fn lock_dimension_create_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_dimension_definitions,finance_dimension_values IN SHARE MODE",
    )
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

/// `^[a-z][a-z0-9_]{0,39}$` on the raw (untrimmed) code.
fn valid_dimension_code(code: &str) -> bool {
    let mut chars = code.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && code.chars().count() <= 40
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

/// Mirror `dimensionSchema`: a `^[a-z][a-z0-9_]{0,39}$` code, a
/// trimmed name of 1..=160 UTF-16 units, 1..=1000 values with
/// trimmed code/name of 1..=160 units, and unique value codes
/// (after trimming, the TS `superRefine`).
pub fn validate_dimension_input(
    input: &DimensionCreateInput,
) -> Result<PreparedDimension, BusinessError> {
    let name = trimmed_in_range(&input.name, 1, 160).ok_or_else(|| {
        BusinessError::invalid("VALIDATION_FAILED", "Review the dimension details.")
    })?;
    if !valid_dimension_code(&input.code) || !(1..=1000).contains(&input.values.len()) {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the dimension details.",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut values = Vec::with_capacity(input.values.len());
    for value in &input.values {
        let code = trimmed_in_range(&value.code, 1, 160).ok_or_else(|| {
            BusinessError::invalid("VALIDATION_FAILED", "Review the dimension details.")
        })?;
        let value_name = trimmed_in_range(&value.name, 1, 160).ok_or_else(|| {
            BusinessError::invalid("VALIDATION_FAILED", "Review the dimension details.")
        })?;
        if !seen.insert(code.clone()) {
            return Err(BusinessError::invalid(
                "VALIDATION_FAILED",
                "Review the dimension details.",
            ));
        }
        values.push(PreparedDimensionValue {
            code,
            name: value_name,
        });
    }
    Ok(PreparedDimension {
        code: input.code.clone(),
        name,
        required: input.required,
        values,
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Canonical parsed-input JSON in TS schema key order (the byte
/// shape `JSON.stringify` hashes for replay).
fn dimension_input_json(prepared: &PreparedDimension) -> String {
    let values = prepared
        .values
        .iter()
        .map(|value| {
            format!(
                "{{\"code\":{},\"name\":{}}}",
                json_string(&value.code),
                json_string(&value.name),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"code\":{},\"name\":{},\"required\":{},\"values\":[{}]}}",
        json_string(&prepared.code),
        json_string(&prepared.name),
        prepared.required,
        values,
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
    actor: &FinanceDimensionCreateActor,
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
fn authority_value(actor: &FinanceDimensionCreateActor) -> Value {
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

fn authorize_write(facts: &FinanceDimensionCreateFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn actor_coherent(actor: &FinanceDimensionCreateActor) -> bool {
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

/// Stored-receipt replay (TS `commandReplay` port): a stored
/// receipt is verified with its own record id; a miss returns
/// `None` and the caller mints the fresh record ids.
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceDimensionCreateActor,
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

async fn fresh_id(c: &mut PgConnection) -> Result<String, Error> {
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await?;
    Ok(id)
}

/// Commit one admitted owner write with its workflow receipt
/// envelope on the caller's unit.
struct Commit<'a, T> {
    actor: &'a FinanceDimensionCreateActor,
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    record_id: &'a str,
    request_hash: &'a str,
    expected_rows: u64,
    result: &'a T,
}

async fn commit<T>(c: &mut PgConnection, commit: Commit<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let Commit {
        actor,
        values,
        key,
        now,
        record_id,
        request_hash,
        expected_rows,
        result,
    } = commit;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(DIMENSION_OPERATION.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let outcome = execute_command(
        DIMENSION_KIND,
        values,
        key.as_str(),
        now,
        &mut repository,
    )
    .await
    .map_err(Error::from)?;
    if outcome.rows != expected_rows || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

/// Positional binds of `collab_books_dimension`, in the retained TS
/// order.
fn dimension_values(
    prepared: &PreparedDimension,
    actor: &FinanceDimensionCreateActor,
    id: &str,
    value_ids: &[String],
    now: i64,
) -> Vec<Value> {
    let mut values = vec![
        json!(id),
        json!(actor.company_id),
        json!(prepared.code),
        json!(prepared.name),
        json!(if prepared.required { 1 } else { 0 }),
        json!(actor.user_id),
        json!(now),
        json!(prepared.values.len()),
    ];
    for (index, value) in prepared.values.iter().enumerate() {
        values.push(json!(value_ids[index]));
        values.push(json!(id));
        values.push(json!(actor.company_id));
        values.push(json!(value.code));
        values.push(json!(value.name));
        values.push(json!(now));
    }
    values
}

/// Create one Company dimension definition with its values on the
/// caller's open serializable transaction (lock the sources first
/// with [`lock_dimension_create_sources`]). Retained order:
/// purchase + write permission, schema validation, replay, then
/// the dimension commit with fresh definition/value ids.
pub async fn create_dimension(
    c: &mut PgConnection,
    actor: &FinanceDimensionCreateActor,
    facts: &FinanceDimensionCreateFacts,
    command: &CommandKey,
    input: &DimensionCreateInput,
    now: i64,
) -> Result<DimensionCreateResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_dimension_input(input).map_err(Error::from)?;
    let input_json = dimension_input_json(&prepared);
    if let Some(raw) =
        replay_stored(c, actor, command, DIMENSION_OPERATION, &input_json).await?
    {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let id = fresh_id(c).await?;
    let mut value_ids = Vec::with_capacity(prepared.values.len());
    for _ in &prepared.values {
        value_ids.push(fresh_id(c).await?);
    }
    let result = DimensionCreateResult {
        id: id.clone(),
        status: "active".to_owned(),
        version: 1,
    };
    let request_hash = fingerprint(actor, DIMENSION_OPERATION, &id, &input_json);
    let expected_rows = 1 + i64::try_from(prepared.values.len()).map_err(|_| unavailable())? as u64;
    commit(
        c,
        Commit {
            actor,
            values: dimension_values(&prepared, actor, &id, &value_ids, now),
            key: command,
            now,
            record_id: &id,
            request_hash: &request_hash,
            expected_rows,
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

    fn value(code: &str, name: &str) -> DimensionValueInput {
        DimensionValueInput {
            code: code.to_owned(),
            name: name.to_owned(),
        }
    }

    fn input() -> DimensionCreateInput {
        DimensionCreateInput {
            code: "branch".to_owned(),
            name: "  Branch  ".to_owned(),
            required: false,
            values: vec![value(" A ", "Alpha"), value("B", "Beta")],
        }
    }

    fn actor() -> FinanceDimensionCreateActor {
        FinanceDimensionCreateActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "accountant".to_owned(),
            authority: None,
            iam: None,
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
        }
    }

    #[test]
    fn validate_mirrors_dimension_schema() {
        let ok = validate_dimension_input(&input()).unwrap();
        assert_eq!(ok.name, "Branch");
        assert_eq!(ok.values[0].code, "A");
        assert!(!ok.required);
        let mut duplicate = input();
        duplicate.values[1].code = "A".to_owned();
        let mut bad_code = input();
        bad_code.code = "Branch".to_owned();
        let mut spaced_code = input();
        spaced_code.code = " branch".to_owned();
        let mut empty_values = input();
        empty_values.values.clear();
        let mut blank_name = input();
        blank_name.values[0].name = "   ".to_owned();
        for bad in [duplicate, bad_code, spaced_code, empty_values, blank_name] {
            let error = validate_dimension_input(&bad).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn input_json_pins_schema_key_order() {
        let prepared = validate_dimension_input(&input()).unwrap();
        assert_eq!(
            dimension_input_json(&prepared),
            r#"{"code":"branch","name":"Branch","required":false,"values":[{"code":"A","name":"Alpha"},{"code":"B","name":"Beta"}]}"#
        );
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        let unpurchased = FinanceDimensionCreateFacts {
            has_write_permission: false,
            purchased: false,
            enforcement_disabled: false,
        };
        assert_eq!(code(&authorize_write(&unpurchased).unwrap_err()), "PACKAGE_REQUIRED");
        assert!(
            authorize_write(&FinanceDimensionCreateFacts {
                has_write_permission: true,
                purchased: false,
                enforcement_disabled: true,
            })
            .is_ok()
        );
    }

    #[test]
    fn dimension_values_pin_retained_bind_order() {
        let prepared = validate_dimension_input(&input()).unwrap();
        assert_eq!(
            dimension_values(
                &prepared,
                &actor(),
                "dim-1",
                &["val-1".to_owned(), "val-2".to_owned()],
                99,
            ),
            vec![
                json!("dim-1"),
                json!("company-1"),
                json!("branch"),
                json!("Branch"),
                json!(0),
                json!("user-1"),
                json!(99),
                json!(2),
                json!("val-1"),
                json!("dim-1"),
                json!("company-1"),
                json!("A"),
                json!("Alpha"),
                json!(99),
                json!("val-2"),
                json!("dim-1"),
                json!("company-1"),
                json!("B"),
                json!("Beta"),
                json!(99),
            ]
        );
        assert_eq!(DIMENSION_KIND, "collab_books_dimension");
        assert_eq!(DIMENSION_OPERATION, "finance.dimension.create");
    }
}
