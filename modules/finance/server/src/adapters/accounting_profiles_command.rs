//! Native Finance accounting-profile commands (prepare + decide).
//!
//! Owner successors of the retained TS chain
//! `application/accounting-profiles.ts` (`prepareAccountingProfile` /
//! `decideAccountingProfile`) over `adapters/accounting-profiles.ts` for
//! `POST .../finance/accounting-profiles` and
//! `POST .../finance/accounting-profiles/{id}/approve|reject`.
//! The reads execute the registered plans
//! `finance_rd_accounting_profile_active_chart`,
//! `finance_rd_profile_approved_exists` and
//! `finance_rd_accounting_profile_row` (`native_finance_read_sql.rs`)
//! verbatim on the caller's serializable unit; the writes commit through
//! the admitted owner-write kinds `collab_finance_accounting_profile_create`
//! / `collab_finance_accounting_profile_decide` with the workflow receipt
//! envelope, exactly like the TS `nativeFinanceCommit` transport. Replay
//! reads `command_receipts` first and compares the retained fingerprint
//! (SHA-256 of the canonical actor/operation/record/input JSON, in the TS
//! key order), so a key replayed across the TS/Rust cutover returns the
//! stored result and a mismatched key fails 409 `IDEMPOTENCY_CONFLICT`.
//! The retained guard conditions (active THB chart, no approved profile,
//! draft version) are rechecked as the application reads above on the same
//! locked unit. Composition owns the session, permissions, the
//! `finance.accounting` configuration purchase decision and the
//! serializable unit (see [`ProfileCommandFacts`]); this module rechecks
//! the decided facts and never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_read_sql::{
    FINANCE_RD_ACCOUNTING_PROFILE_ACTIVE_CHART, FINANCE_RD_ACCOUNTING_PROFILE_ROW,
    RD_PROFILE_APPROVED_EXISTS, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::finance_owner_write::OwnerWriteEnvelope;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const CREATE_KIND: &str = "collab_finance_accounting_profile_create";
const DECIDE_KIND: &str = "collab_finance_accounting_profile_decide";
const PREPARE_OPERATION: &str = "finance.profile.prepare";
const STANDARD: &str = "TFRS for NPAEs";
const TAX_BASIS: &str = "current_tax";
const INVENTORY_POLICY: &str = "moving_average";
const DEPRECIATION_POLICY: &str = "straight_line";

/// Exact browser request shape of `accountingProfileSchema`. Unknown keys
/// are ignored (Zod strips them); the service validates lengths, literals
/// and the calendar date.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountingProfileInput {
    pub statutory_chart_id: String,
    pub standard: String,
    pub fiscal_start_month: i64,
    pub effective_date: String,
    pub eligibility_evidence: String,
    pub policy_evidence: String,
    pub tax_basis: String,
    pub inventory_policy: String,
    pub depreciation_policy: String,
}

impl Default for AccountingProfileInput {
    fn default() -> Self {
        Self {
            statutory_chart_id: String::new(),
            standard: String::new(),
            fiscal_start_month: 0,
            effective_date: String::new(),
            eligibility_evidence: String::new(),
            policy_evidence: String::new(),
            tax_basis: String::new(),
            inventory_policy: String::new(),
            depreciation_policy: String::new(),
        }
    }
}

/// Exact browser request shape of `accountingProfileDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountingProfileDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Command result retained by both TS commits.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AccountingProfileCommandResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds; `person_user_ids`
/// mirrors `iam.personUserIds` for the independent-approver rule.
#[derive(Clone, Debug)]
pub struct ProfileCommandActor {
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
/// `finance.approve` grants and the shared-configuration purchase
/// decision (`withFinanceConfigurationCommand` in TS) for the command
/// purpose. When package enforcement is disabled the purchase fact is
/// ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProfileCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Validated prepare facts: trimmed evidence, literals pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedProfile {
    pub statutory_chart_id: String,
    pub fiscal_start_month: i64,
    pub effective_date: String,
    pub eligibility_evidence: String,
    pub policy_evidence: String,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedDecision {
    pub expected_version: i64,
    pub reason: String,
}

struct ProfileRow {
    statutory_chart_id: String,
    prepared_by: String,
    status: String,
    version: i64,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ACCOUNTING_PROFILE_COMMAND_UNAVAILABLE",
        "The accounting profile command is unavailable.",
    )
    .into()
}

fn invalid_prepare() -> Error {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the statutory accounting profile details.",
    )
    .into()
}

fn invalid_decide() -> Error {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the accounting profile decision.",
    )
    .into()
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

fn chart_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "CHART_NOT_FOUND",
        "Select an active Company ledger.",
    )
    .into()
}

fn thai_currency() -> Error {
    BusinessError::invalid(
        "THAI_STATUTORY_CURRENCY",
        "A new Thai NPAEs profile requires a THB statutory ledger.",
    )
    .into()
}

fn statutory_exists() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "STATUTORY_PROFILE_EXISTS",
        "This Company already has an approved statutory ledger. A reviewed migration is required to replace it.",
    )
    .into()
}

fn profile_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "PROFILE_NOT_FOUND",
        "Accounting profile not found in this Company.",
    )
    .into()
}

fn independent_approver() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "INDEPENDENT_APPROVER_REQUIRED",
        "Another Finance approver must review NPAEs eligibility and Company accounting policies.",
    )
    .into()
}

fn version_conflict() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "VERSION_CONFLICT",
        "Refresh the profile before reviewing it.",
    )
    .into()
}

fn idempotency_conflict() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
    .into()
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

/// Snapshot lock for the tables both commands read and write. Shared mode
/// matches the sibling owner reads; the serializable unit plus this lock
/// retire the TS guard race the same way the list reads do.
pub async fn lock_accounting_profile_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_accounting_profiles,finance_charts IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n` (same rewrite as the
/// profiles list; these plans carry no `?` inside literals).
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

/// JS string length (UTF-16 code units), the unit Zod min/max measure.
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn valid_date(value: &str) -> bool {
    value.len() == 10
        && time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .is_ok()
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
}

fn trimmed_evidence(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (10..=4000)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `accountingProfileSchema`: chart id 1..=128, the three policy
/// literals, fiscal month 1..=12, a real calendar date, and trimmed
/// evidence of 10..=4000 UTF-16 units. Returns the trimmed facts the
/// commit binds and the fingerprint hashes.
pub fn validate_prepare_input(
    input: &AccountingProfileInput,
) -> Result<PreparedProfile, BusinessError> {
    let valid = (1..=128).contains(&utf16_len(&input.statutory_chart_id))
        && input.standard == STANDARD
        && (1..=12).contains(&input.fiscal_start_month)
        && valid_date(&input.effective_date)
        && input.tax_basis == TAX_BASIS
        && input.inventory_policy == INVENTORY_POLICY
        && input.depreciation_policy == DEPRECIATION_POLICY;
    let eligibility = trimmed_evidence(&input.eligibility_evidence);
    let policy = trimmed_evidence(&input.policy_evidence);
    if !valid || eligibility.is_none() || policy.is_none() {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the statutory accounting profile details.",
        ));
    }
    Ok(PreparedProfile {
        statutory_chart_id: input.statutory_chart_id.clone(),
        fiscal_start_month: input.fiscal_start_month,
        effective_date: input.effective_date.clone(),
        eligibility_evidence: eligibility.unwrap(),
        policy_evidence: policy.unwrap(),
    })
}

/// Mirror `accountingProfileDecisionSchema`: positive expected version
/// and a trimmed reason of 10..=4000 UTF-16 units.
pub fn validate_decision_input(
    input: &AccountingProfileDecisionInput,
) -> Result<PreparedDecision, BusinessError> {
    let reason = trimmed_evidence(&input.reason);
    if input.expected_version < 1 || reason.is_none() {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the accounting profile decision.",
        ));
    }
    Ok(PreparedDecision {
        expected_version: input.expected_version,
        reason: reason.unwrap(),
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Canonical parsed-input JSON in TS schema key order (the byte shape
/// `JSON.stringify` hashes for replay and decision evidence).
fn prepare_input_json(prepared: &PreparedProfile) -> String {
    format!(
        "{{\"statutoryChartId\":{},\"standard\":{},\"fiscalStartMonth\":{},\"effectiveDate\":{},\"eligibilityEvidence\":{},\"policyEvidence\":{},\"taxBasis\":{},\"inventoryPolicy\":{},\"depreciationPolicy\":{}}}",
        json_string(&prepared.statutory_chart_id),
        json_string(STANDARD),
        prepared.fiscal_start_month,
        json_string(&prepared.effective_date),
        json_string(&prepared.eligibility_evidence),
        json_string(&prepared.policy_evidence),
        json_string(TAX_BASIS),
        json_string(INVENTORY_POLICY),
        json_string(DEPRECIATION_POLICY),
    )
}

fn decision_input_json(decision: &PreparedDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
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
/// matching the landed sales fingerprint convention.
fn fingerprint(
    actor: &ProfileCommandActor,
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

/// Receipt authority object (TS envelope): role, assignment, iam, the
/// authority facts, then the Company scope (scope keys win collisions).
fn authority_value(actor: &ProfileCommandActor) -> Value {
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

fn authorize_purchase(facts: &ProfileCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_prepare(facts: &ProfileCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(facts: &ProfileCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission || !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `samePerson`: the preparer, or any linked person user id.
fn same_person(actor: &ProfileCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &ProfileCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

/// Replay lookup over the caller's unit: a stored receipt whose operation
/// or fingerprint differs from this request is an idempotency conflict,
/// exactly like the TS `replayCommand`.
async fn replay(
    c: &mut PgConnection,
    command: &CommandKey,
    operation: &str,
    request_hash: &str,
) -> Result<Option<AccountingProfileCommandResult>, Error> {
    let saved = sqlx::query(
        "SELECT operation,request_hash,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = saved else {
        return Ok(None);
    };
    let saved_operation: String = row.try_get("operation")?;
    let saved_hash: String = row.try_get("request_hash")?;
    if saved_operation != operation || saved_hash != request_hash {
        return Err(idempotency_conflict());
    }
    let raw: Option<String> = row.try_get("result_json")?;
    raw.and_then(|value| serde_json::from_str::<AccountingProfileCommandResult>(&value).ok())
        .map(Some)
        .ok_or_else(unavailable)
}

/// Active-chart read (`finance_rd_accounting_profile_active_chart`):
/// the chart id's base currency when the ledger is active in the Company.
async fn read_active_chart(
    c: &mut PgConnection,
    chart_id: &str,
    company: &str,
) -> Result<Option<String>, Error> {
    let plan =
        read_statement(FINANCE_RD_ACCOUNTING_PROFILE_ACTIVE_CHART).ok_or_else(unavailable)?;
    if plan.bind_count != 2 {
        return Err(unavailable());
    }
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(postgres_sql(plan.sql)))
        .bind(chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(Error::from)
}

/// Approved-profile existence (`finance_rd_profile_approved_exists`).
async fn read_approved_exists(c: &mut PgConnection, company: &str) -> Result<bool, Error> {
    let plan = read_statement(RD_PROFILE_APPROVED_EXISTS).ok_or_else(unavailable)?;
    if plan.bind_count != 1 {
        return Err(unavailable());
    }
    let exists = sqlx::query_scalar::<_, Option<i32>>(sqlx::AssertSqlSafe(postgres_sql(plan.sql)))
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    Ok(exists.is_some())
}

/// Profile row (`finance_rd_accounting_profile_row`) scoped to the Company.
async fn read_profile_row(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<ProfileRow>, Error> {
    let plan = read_statement(FINANCE_RD_ACCOUNTING_PROFILE_ROW).ok_or_else(unavailable)?;
    if plan.bind_count != 2 {
        return Err(unavailable());
    }
    let row = sqlx::query(sqlx::AssertSqlSafe(postgres_sql(plan.sql)))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ProfileRow {
            statutory_chart_id: row.try_get("statutory_chart_id")?,
            prepared_by: row.try_get("prepared_by")?,
            status: row.try_get("status")?,
            version: row.try_get("version")?,
        })
    })
    .transpose()
}

/// The retained active-THB-chart gate shared by prepare and approve:
/// missing or inactive ledger is the TS `CHART_NOT_FOUND`, a non-THB
/// ledger is `THAI_STATUTORY_CURRENCY`.
async fn require_active_thb_chart(
    c: &mut PgConnection,
    chart_id: &str,
    company: &str,
) -> Result<(), Error> {
    match read_active_chart(c, chart_id, company).await? {
        None => Err(chart_not_found()),
        Some(currency) if currency != "THB" => Err(thai_currency()),
        Some(_) => Ok(()),
    }
}

/// Positional binds of `collab_finance_accounting_profile_create`, in the
/// retained TS order.
fn create_values(
    prepared: &PreparedProfile,
    actor: &ProfileCommandActor,
    id: &str,
    now: i64,
) -> Vec<Value> {
    vec![
        json!(id),
        json!(actor.company_id),
        json!(prepared.statutory_chart_id),
        json!(STANDARD),
        json!(prepared.fiscal_start_month),
        json!(prepared.effective_date),
        json!(prepared.eligibility_evidence),
        json!(prepared.policy_evidence),
        json!(TAX_BASIS),
        json!(INVENTORY_POLICY),
        json!(DEPRECIATION_POLICY),
        json!(actor.user_id),
        json!(now),
    ]
}

/// Positional binds of `collab_finance_accounting_profile_decide`, in the
/// retained TS order.
fn decide_values(
    status: &str,
    actor: &ProfileCommandActor,
    reason: &str,
    now: i64,
    id: &str,
) -> Vec<Value> {
    vec![
        json!(status),
        json!(actor.user_id),
        json!(reason),
        json!(now),
        json!(id),
        json!(actor.company_id),
    ]
}

/// Commit one admitted owner write with its workflow receipt envelope on
/// the caller's unit. The stored result must be the envelope result the
/// TS transport verified (`sameJson` parity in `nativeFinanceCommand`).
async fn commit(
    c: &mut PgConnection,
    actor: &ProfileCommandActor,
    kind: &str,
    values: Vec<Value>,
    key: &CommandKey,
    now: i64,
    operation: &str,
    record_id: &str,
    request_hash: &str,
    result: &AccountingProfileCommandResult,
) -> Result<AccountingProfileCommandResult, Error> {
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = json!({
        "id": result.id,
        "status": result.status,
        "version": result.version,
    });
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let outcome = execute_command(kind, values, key.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.rows != 1 || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

/// Prepare a statutory accounting profile draft on the caller's open
/// serializable transaction (lock the sources first with
/// [`lock_accounting_profile_command_sources`]). Retained order:
/// purchase + write permission, schema validation, replay, active THB
/// chart, no approved profile, then the create commit. The profile id is
/// `accounting-profile-{key}`, exactly like the TS command.
pub async fn prepare_accounting_profile(
    c: &mut PgConnection,
    actor: &ProfileCommandActor,
    facts: &ProfileCommandFacts,
    command: &CommandKey,
    input: &AccountingProfileInput,
    now: i64,
) -> Result<AccountingProfileCommandResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_prepare(facts)?;
    let prepared = validate_prepare_input(input).map_err(Error::from)?;
    let id = format!("accounting-profile-{}", command.as_str());
    let request_hash = fingerprint(
        actor,
        PREPARE_OPERATION,
        &id,
        &prepare_input_json(&prepared),
    );
    if let Some(previous) = replay(c, command, PREPARE_OPERATION, &request_hash).await? {
        return Ok(previous);
    }
    require_active_thb_chart(c, &prepared.statutory_chart_id, &actor.company_id).await?;
    if read_approved_exists(c, &actor.company_id).await? {
        return Err(statutory_exists());
    }
    let result = AccountingProfileCommandResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
    };
    commit(
        c,
        actor,
        CREATE_KIND,
        create_values(&prepared, actor, &id, now),
        command,
        now,
        PREPARE_OPERATION,
        &id,
        &request_hash,
        &result,
    )
    .await
}

/// Decide a prepared profile (`approve` / `reject`) on the caller's open
/// serializable transaction. Retained order: purchase + write/approve
/// permissions, schema validation, replay, Company-scoped row,
/// independent approver, draft + expected version, the approve guards
/// (active THB chart, no approved profile), the retained decision
/// evidence insert, then the decide commit.
pub async fn decide_accounting_profile(
    c: &mut PgConnection,
    actor: &ProfileCommandActor,
    facts: &ProfileCommandFacts,
    command: &CommandKey,
    profile_id: &str,
    action: &str,
    input: &AccountingProfileDecisionInput,
    now: i64,
) -> Result<AccountingProfileCommandResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_decide(facts)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let (status, operation) = match action {
        "approve" => ("approved", "finance.profile.approve"),
        "reject" => ("rejected", "finance.profile.reject"),
        _ => return Err(invalid_decide()),
    };
    let input_json = decision_input_json(&decision);
    let request_hash = fingerprint(actor, operation, profile_id, &input_json);
    if let Some(previous) = replay(c, command, operation, &request_hash).await? {
        return Ok(previous);
    }
    let Some(profile) = read_profile_row(c, profile_id, &actor.company_id).await? else {
        return Err(profile_not_found());
    };
    if same_person(actor, &profile.prepared_by) {
        return Err(independent_approver());
    }
    if profile.status != "draft" || profile.version != decision.expected_version {
        return Err(version_conflict());
    }
    if action == "approve" {
        require_active_thb_chart(c, &profile.statutory_chart_id, &actor.company_id).await?;
        if read_approved_exists(c, &actor.company_id).await? {
            return Err(statutory_exists());
        }
    }
    // Retained layout decision evidence (`wf_native_finance_owner_decision_effects_6`):
    // same decision_evidence row, staged before the profile update.
    let effect_id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await?;
    sqlx::query(
        "INSERT INTO decision_evidence \
         (id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(&effect_id)
    .bind(command.as_str())
    .bind(profile_id)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(decision.expected_version)
    .bind(sha256_hex(&input_json))
    .bind(now)
    .execute(&mut *c)
    .await?;
    let result = AccountingProfileCommandResult {
        id: profile_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
    };
    commit(
        c,
        actor,
        DECIDE_KIND,
        decide_values(status, actor, &decision.reason, now, profile_id),
        command,
        now,
        operation,
        profile_id,
        &request_hash,
        &result,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_input() -> AccountingProfileInput {
        AccountingProfileInput {
            statutory_chart_id: "chart-1".to_owned(),
            standard: STANDARD.to_owned(),
            fiscal_start_month: 1,
            effective_date: "2026-01-01".to_owned(),
            eligibility_evidence: "  Thai NPAEs eligibility confirmed  ".to_owned(),
            policy_evidence: "Company accounting policies approved.".to_owned(),
            tax_basis: TAX_BASIS.to_owned(),
            inventory_policy: INVENTORY_POLICY.to_owned(),
            depreciation_policy: DEPRECIATION_POLICY.to_owned(),
        }
    }

    fn actor() -> ProfileCommandActor {
        ProfileCommandActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "accountant".to_owned(),
            authority: None,
            iam: None,
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
        }
    }

    fn code(error: &Error) -> (&str, Option<FailureKind>) {
        match error {
            Error::Business(error) => (&error.code, Some(error.kind)),
            Error::Persistence(error) => (error.code, None),
        }
    }

    #[test]
    fn prepare_validation_mirrors_the_zod_schema() {
        let prepared = validate_prepare_input(&valid_input()).unwrap();
        assert_eq!(
            prepared.eligibility_evidence,
            "Thai NPAEs eligibility confirmed"
        );
        let reject = |mutate: &dyn Fn(&mut AccountingProfileInput)| {
            let mut input = valid_input();
            mutate(&mut input);
            let error = validate_prepare_input(&input).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        };
        reject(&|input| input.statutory_chart_id = String::new());
        reject(&|input| input.statutory_chart_id = "x".repeat(129));
        reject(&|input| input.standard = "IFRS".to_owned());
        reject(&|input| input.fiscal_start_month = 0);
        reject(&|input| input.fiscal_start_month = 13);
        reject(&|input| input.effective_date = "2026-02-30".to_owned());
        reject(&|input| input.effective_date = "2026/01/01".to_owned());
        reject(&|input| input.eligibility_evidence = "too short".to_owned());
        reject(&|input| input.policy_evidence = "   ".to_owned());
        reject(&|input| input.tax_basis = "cash".to_owned());
        reject(&|input| input.inventory_policy = "fifo".to_owned());
        reject(&|input| input.depreciation_policy = "declining".to_owned());
        // UTF-16 units: 2050 astral characters measure 4100 units.
        reject(&|input| input.eligibility_evidence = "\u{1f600}".repeat(2050));
        assert!(
            validate_prepare_input(&AccountingProfileInput {
                fiscal_start_month: 12,
                eligibility_evidence: "1234567890".to_owned(),
                ..valid_input()
            })
            .is_ok()
        );
    }

    #[test]
    fn decision_validation_mirrors_the_zod_schema() {
        let ok = validate_decision_input(&AccountingProfileDecisionInput {
            expected_version: 1,
            reason: "  Reviewed eligibility evidence.  ".to_owned(),
        })
        .unwrap();
        assert_eq!(ok.reason, "Reviewed eligibility evidence.");
        for bad in [
            AccountingProfileDecisionInput {
                expected_version: 0,
                reason: "1234567890".to_owned(),
            },
            AccountingProfileDecisionInput {
                expected_version: -1,
                reason: "1234567890".to_owned(),
            },
            AccountingProfileDecisionInput {
                expected_version: 1,
                reason: "short".to_owned(),
            },
        ] {
            let error = validate_decision_input(&bad).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
        }
    }

    #[test]
    fn canonical_input_json_uses_ts_schema_order() {
        let prepared = validate_prepare_input(&valid_input()).unwrap();
        assert_eq!(
            prepare_input_json(&prepared),
            r#"{"statutoryChartId":"chart-1","standard":"TFRS for NPAEs","fiscalStartMonth":1,"effectiveDate":"2026-01-01","eligibilityEvidence":"Thai NPAEs eligibility confirmed","policyEvidence":"Company accounting policies approved.","taxBasis":"current_tax","inventoryPolicy":"moving_average","depreciationPolicy":"straight_line"}"#
        );
        let decision = PreparedDecision {
            expected_version: 2,
            reason: "Reviewed and approved.".to_owned(),
        };
        assert_eq!(
            decision_input_json(&decision),
            r#"{"expectedVersion":2,"reason":"Reviewed and approved."}"#
        );
    }

    #[test]
    fn fingerprint_pins_the_ts_canonical_shape() {
        let prepared = validate_prepare_input(&valid_input()).unwrap();
        let input_json = prepare_input_json(&prepared);
        let expected = sha256_hex(&format!(
            "{{\"actor\":\"user-1\",\"assignment\":\"assignment-1\",\"role\":\"accountant\",\"company\":\"company-1\",\"branch\":null,\"department\":null,\"operation\":\"finance.profile.prepare\",\"recordId\":\"accounting-profile-key-1\",\"input\":{input_json}}}"
        ));
        assert_eq!(
            fingerprint(
                &actor(),
                PREPARE_OPERATION,
                "accounting-profile-key-1",
                &input_json
            ),
            expected
        );
        // A present authority object is bound after role, before company.
        let mut with_authority = actor();
        with_authority.authority = Some(json!({"revision":3,"assignmentVersion":2}));
        let hashed = fingerprint(&with_authority, PREPARE_OPERATION, "r", "{}");
        let expected = sha256_hex(
            r#"{"actor":"user-1","assignment":"assignment-1","role":"accountant","authority":{"assignmentVersion":2,"revision":3},"company":"company-1","branch":null,"department":null,"operation":"finance.profile.prepare","recordId":"r","input":{}}"#,
        );
        assert_eq!(hashed, expected);
    }

    #[test]
    fn retained_errors_pin_codes_kinds_and_messages() {
        let cases: Vec<(Error, FailureKind, &str, &str)> = vec![
            (
                chart_not_found(),
                FailureKind::NotFound,
                "CHART_NOT_FOUND",
                "Select an active Company ledger.",
            ),
            (
                thai_currency(),
                FailureKind::InvalidInput,
                "THAI_STATUTORY_CURRENCY",
                "A new Thai NPAEs profile requires a THB statutory ledger.",
            ),
            (
                statutory_exists(),
                FailureKind::Conflict,
                "STATUTORY_PROFILE_EXISTS",
                "This Company already has an approved statutory ledger. A reviewed migration is required to replace it.",
            ),
            (
                profile_not_found(),
                FailureKind::NotFound,
                "PROFILE_NOT_FOUND",
                "Accounting profile not found in this Company.",
            ),
            (
                independent_approver(),
                FailureKind::Forbidden,
                "INDEPENDENT_APPROVER_REQUIRED",
                "Another Finance approver must review NPAEs eligibility and Company accounting policies.",
            ),
            (
                version_conflict(),
                FailureKind::Conflict,
                "VERSION_CONFLICT",
                "Refresh the profile before reviewing it.",
            ),
            (
                idempotency_conflict(),
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            ),
            (
                permission_required(),
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ),
            (
                package_required(),
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "An accounting product or included foundation is required.",
            ),
        ];
        for (error, kind, error_code, message) in cases {
            match &error {
                Error::Business(business) => {
                    assert_eq!(business.kind, kind);
                    assert_eq!(business.code, error_code);
                    assert_eq!(business.message, message);
                }
                Error::Persistence(_) => panic!("{error_code} must stay a business error"),
            }
        }
        assert_eq!(
            code(&unavailable()).0,
            "FINANCE_ACCOUNTING_PROFILE_COMMAND_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_checks_purchase_then_permissions() {
        let none = ProfileCommandFacts::default();
        assert_eq!(
            code(&authorize_prepare(&none).unwrap_err()).0,
            "PACKAGE_REQUIRED"
        );
        let purchased_no_write = ProfileCommandFacts {
            purchased: true,
            ..Default::default()
        };
        assert_eq!(
            code(&authorize_prepare(&purchased_no_write).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            code(&authorize_decide(&purchased_no_write).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        let write_only = ProfileCommandFacts {
            has_write_permission: true,
            purchased: true,
            ..Default::default()
        };
        assert!(authorize_prepare(&write_only).is_ok());
        assert_eq!(
            code(&authorize_decide(&write_only).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        let full = ProfileCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            ..Default::default()
        };
        assert!(authorize_decide(&full).is_ok());
        let disabled = ProfileCommandFacts {
            enforcement_disabled: true,
            has_write_permission: true,
            has_approve_permission: true,
            ..Default::default()
        };
        assert!(authorize_decide(&disabled).is_ok());
    }

    #[test]
    fn same_person_covers_linked_person_ids() {
        let mut linked = actor();
        linked.person_user_ids = vec!["person-user-9".to_owned()];
        assert!(same_person(&linked, "user-1"));
        assert!(same_person(&linked, "person-user-9"));
        assert!(!same_person(&linked, "user-2"));
    }

    #[test]
    fn commit_values_match_the_collab_binds() {
        let prepared = validate_prepare_input(&valid_input()).unwrap();
        let created = create_values(&prepared, &actor(), "accounting-profile-key-1", 42);
        assert_eq!(created.len(), 13);
        assert_eq!(created[0], json!("accounting-profile-key-1"));
        assert_eq!(created[3], json!("TFRS for NPAEs"));
        assert_eq!(created[6], json!("Thai NPAEs eligibility confirmed"));
        assert_eq!(created[11], json!("user-1"));
        assert_eq!(created[12], json!(42));
        let decided = decide_values(
            "approved",
            &actor(),
            "Reviewed and approved.",
            43,
            "profile-1",
        );
        assert_eq!(
            decided,
            vec![
                json!("approved"),
                json!("user-1"),
                json!("Reviewed and approved."),
                json!(43),
                json!("profile-1"),
                json!("company-1")
            ]
        );
    }

    #[test]
    fn read_plans_resolve_with_registered_bind_counts() {
        let chart = read_statement(FINANCE_RD_ACCOUNTING_PROFILE_ACTIVE_CHART).unwrap();
        assert_eq!(chart.bind_count, 2);
        assert!(
            chart
                .sql
                .contains("FROM finance_charts WHERE id=? AND company_id=? AND status='active'")
        );
        let approved = read_statement(RD_PROFILE_APPROVED_EXISTS).unwrap();
        assert_eq!(approved.bind_count, 1);
        assert!(approved.sql.contains("status='approved'"));
        let row = read_statement(FINANCE_RD_ACCOUNTING_PROFILE_ROW).unwrap();
        assert_eq!(row.bind_count, 2);
        assert!(
            row.sql
                .contains("FROM finance_accounting_profiles WHERE id=? AND company_id=?")
        );
        assert!(crate::domain::finance_owner_write::supported(CREATE_KIND));
        assert!(crate::domain::finance_owner_write::supported(DECIDE_KIND));
    }

    #[test]
    fn postgres_sql_renumbers_placeholders_in_order() {
        assert_eq!(
            postgres_sql("SELECT * FROM t WHERE a=? AND b=?"),
            "SELECT * FROM t WHERE a=$1 AND b=$2"
        );
    }

    #[test]
    fn result_roundtrips_the_receipt_shape() {
        let result = AccountingProfileCommandResult {
            id: "accounting-profile-key-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
        };
        let parsed: AccountingProfileCommandResult =
            serde_json::from_str(&serde_json::to_string(&result).unwrap()).unwrap();
        assert_eq!(parsed, result);
        assert_eq!(authority_value(&actor())["companyId"], json!("company-1"));
        assert!(actor_coherent(&actor()));
        assert!(!actor_coherent(&ProfileCommandActor {
            user_id: String::new(),
            ..actor()
        }));
    }
}
