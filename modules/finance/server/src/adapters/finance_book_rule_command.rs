//! Native Finance book-rule commands (prepare + decide).
//!
//! Owner successors of the retained TS chain
//! `application/books.ts` (`prepareBookRule` / `decideBookRule`) over
//! `adapters/finance-books.ts` for `POST .../finance/book-mappings`
//! (201) and `POST .../finance/book-mappings/{id}/approve|reject`
//! (200). The reads execute the registered plans
//! `finance_rd_book_chart_pair`, `finance_rd_book_chain`,
//! `finance_rd_book_primary_chart_by_rule`, `finance_rd_book_posted_chart`,
//! `finance_rd_book_open_period`, `finance_rd_book_accounts`,
//! `finance_rd_book_mapping_changed`, `finance_rd_book_opening_balances`,
//! `finance_rd_book_source_posted_since` and
//! `finance_rd_book_secondary_rule_active` (`native_finance_read_sql.rs`)
//! verbatim on the caller's serializable unit; the rule row is read
//! through the registered `finance_lock_book_rules_rowu` lock and the
//! primary-chart advisory lock through
//! `finance_lock_advisory_xact_hashed` (`native_finance_lock_sql.rs`),
//! exactly like the TS `nativeBookReview` port. The TS prepare commit
//! binds `JSON.stringify(rows)` as one value of the admitted
//! `collab_books_rule` kind; that kind passes the owner-write
//! validator's 8 KiB per-value bound (`MAX_VALUE_BYTES`), which a
//! real opening exceeds beyond roughly one hundred rows, so the
//! prepare writes (rule row + account mappings) and the decide
//! writes (optional opening journal + lines + rule decision, the TS
//! `nativeFinanceCommandCommit` effects) execute here with typed
//! binds on the caller's unit and the workflow receipt envelope is
//! committed through the admitted `finance_command_receipt` kind
//! with the retained TS receipt values
//! `[operation, recordId, version, userId, now, command, receipt, key]`.
//! Replay reads `command_receipts` first: prepare recomputes the
//! retained fingerprint (SHA-256 of the canonical
//! actor/operation/record/input JSON, in the TS key order) with the
//! stored record id, and decide binds the rule id, so a key replayed
//! across the TS/Rust cutover returns the stored result and a
//! mismatched key fails 409 `IDEMPOTENCY_CONFLICT`. Composition owns
//! the session, the `finance.write`/`finance.approve` permissions,
//! the purchase decisions (prepare new work, decide settle-existing,
//! both `finance.accounting`) and the serializable unit (see
//! [`FinanceBookRuleCommandFacts`]); this module rechecks the decided
//! facts and never mints authority.
use super::company_money_read::company_currency_scales;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::money_snapshot_scale;
use super::native_finance_lock_sql::{
    FINANCE_LOCK_ADVISORY_XACT_HASHED, FINANCE_LOCK_BOOK_RULES_ROWU, lock_statement,
};
use super::native_finance_read_sql::{
    RD_BOOK_ACCOUNTS, RD_BOOK_CHAIN, RD_BOOK_CHART_PAIR, RD_BOOK_MAPPING_CHANGED,
    RD_BOOK_OPEN_PERIOD, RD_BOOK_OPENING_BALANCES, RD_BOOK_POSTED_CHART,
    RD_BOOK_PRIMARY_CHART_BY_RULE, RD_BOOK_SECONDARY_RULE_ACTIVE, RD_BOOK_SOURCE_POSTED_SINCE,
    read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeSet;

type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const PREPARE_OPERATION: &str = "finance.book.prepare";

/// Exact browser request shape of `bookRuleSchema` (one mapping).
/// Unknown keys are ignored (Zod strips them); the service validates
/// ids, the calendar date, the trimmed reason and uniqueness.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct BookRuleMappingInput {
    #[serde(rename = "primaryAccountId", default)]
    pub primary_account_id: String,
    #[serde(rename = "secondaryAccountId", default)]
    pub secondary_account_id: String,
}

/// Exact browser request shape of `bookRuleSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BookRulePrepareInput {
    pub primary_chart_id: String,
    pub secondary_chart_id: String,
    pub effective_date: String,
    pub opening_period_id: String,
    pub reason: String,
    pub mappings: Vec<BookRuleMappingInput>,
}

/// Exact browser request shape of `financeReviewSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BookRuleDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// One retained opening row (`OpeningRow`): the `accountId`,
/// `dimensions` and `minor` keys of the TS plan projection, in that
/// order (the stored `opening_json` / hash byte shape).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BookOpeningRow {
    #[serde(rename = "accountId")]
    pub account_id: String,
    pub dimensions: String,
    pub minor: i64,
}

/// Prepare result retained by the TS prepare commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PreparedBookRuleResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "openingHash")]
    pub opening_hash: String,
    pub opening: Vec<BookOpeningRow>,
}

/// Decide result retained by the TS decision commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DecidedBookRuleResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds;
/// `person_user_ids` mirrors `iam.personUserIds` for the
/// independent-approver rule.
#[derive(Clone, Debug)]
pub struct FinanceBookRuleCommandActor {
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
/// decision (`withFinancePurchasedCommand` in TS) for the command
/// purpose. When package enforcement is disabled the purchase fact
/// is ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceBookRuleCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Validated mapping facts: ids pinned verbatim (Zod `min(1)` does
/// not trim ids).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookMapping {
    pub primary_account_id: String,
    pub secondary_account_id: String,
}

/// Validated prepare facts: trimmed reason pinned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookRule {
    pub primary_chart_id: String,
    pub secondary_chart_id: String,
    pub effective_date: String,
    pub opening_period_id: String,
    pub reason: String,
    pub mappings: Vec<PreparedBookMapping>,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookRuleDecision {
    pub expected_version: i64,
    pub reason: String,
}

struct ChartRow {
    base_currency: String,
}

struct AccountRow {
    id: String,
    chart_id: String,
    category: String,
    control_kind: String,
    currency: Option<String>,
    status: String,
}

struct RuleRow {
    id: String,
    status: String,
    version: i64,
    primary_chart_id: String,
    secondary_chart_id: String,
    effective_date: String,
    opening_json: String,
    opening_hash: String,
    opening_period_id: String,
    prepared_by: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_BOOK_RULE_COMMAND_UNAVAILABLE",
        "The book rule command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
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

fn rule_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "BOOK_RULE_NOT_FOUND",
        "Book rule not found.",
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

/// Snapshot lock for the tables the book-rule commands read and
/// write. Shared mode matches the sibling owner commands; the
/// serializable unit plus this lock retire the TS guard races. The
/// decide row lock and primary advisory lock are taken inside
/// [`decide_book_rule`] at the retained point.
pub async fn lock_finance_book_rule_command_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_book_rules,finance_book_account_mappings,finance_charts,finance_accounts,finance_periods,finance_journals,finance_journal_lines IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

/// JS string length (UTF-16 code units), the unit Zod min/max measure.
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn valid_date(value: &str) -> bool {
    value.chars().count() == 10
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
        && time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .is_ok()
}

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `bookRuleSchema`: chart and period ids of at least one
/// UTF-16 unit (untrimmed), a real calendar date, a trimmed reason
/// of 3..=2000 UTF-16 units, 2..=2000 mappings with ids of at least
/// one unit, and each source/target account mapped at most once
/// (the TS `superRefine`).
pub fn validate_book_rule_input(
    input: &BookRulePrepareInput,
) -> Result<PreparedBookRule, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(|| {
        BusinessError::invalid("VALIDATION_FAILED", "Review the book rule details.")
    })?;
    if utf16_len(&input.primary_chart_id) < 1
        || utf16_len(&input.secondary_chart_id) < 1
        || utf16_len(&input.opening_period_id) < 1
        || !valid_date(&input.effective_date)
        || !(2..=2000).contains(&input.mappings.len())
    {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the book rule details.",
        ));
    }
    let mut primaries = BTreeSet::new();
    let mut secondaries = BTreeSet::new();
    let mut mappings = Vec::with_capacity(input.mappings.len());
    for mapping in &input.mappings {
        if utf16_len(&mapping.primary_account_id) < 1
            || utf16_len(&mapping.secondary_account_id) < 1
            || !primaries.insert(mapping.primary_account_id.clone())
            || !secondaries.insert(mapping.secondary_account_id.clone())
        {
            return Err(BusinessError::invalid(
                "VALIDATION_FAILED",
                "Review the book rule details.",
            ));
        }
        mappings.push(PreparedBookMapping {
            primary_account_id: mapping.primary_account_id.clone(),
            secondary_account_id: mapping.secondary_account_id.clone(),
        });
    }
    Ok(PreparedBookRule {
        primary_chart_id: input.primary_chart_id.clone(),
        secondary_chart_id: input.secondary_chart_id.clone(),
        effective_date: input.effective_date.clone(),
        opening_period_id: input.opening_period_id.clone(),
        reason,
        mappings,
    })
}

/// Mirror `financeReviewSchema`: positive expected version and a
/// trimmed reason of 3..=2000 UTF-16 units.
pub fn validate_book_rule_decision_input(
    input: &BookRuleDecisionInput,
) -> Result<PreparedBookRuleDecision, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(|| {
        BusinessError::invalid("VALIDATION_FAILED", "Review the book rule decision.")
    })?;
    if input.expected_version < 1 {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the book rule decision.",
        ));
    }
    Ok(PreparedBookRuleDecision {
        expected_version: input.expected_version,
        reason,
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Canonical parsed-input JSON in TS schema key order (the byte
/// shape `JSON.stringify` hashes for replay).
fn prepare_input_json(prepared: &PreparedBookRule) -> String {
    let mappings = prepared
        .mappings
        .iter()
        .map(|mapping| {
            format!(
                "{{\"primaryAccountId\":{},\"secondaryAccountId\":{}}}",
                json_string(&mapping.primary_account_id),
                json_string(&mapping.secondary_account_id),
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"primaryChartId\":{},\"secondaryChartId\":{},\"effectiveDate\":{},\"openingPeriodId\":{},\"reason\":{},\"mappings\":[{}]}}",
        json_string(&prepared.primary_chart_id),
        json_string(&prepared.secondary_chart_id),
        json_string(&prepared.effective_date),
        json_string(&prepared.opening_period_id),
        json_string(&prepared.reason),
        mappings,
    )
}

fn decision_input_json(decision: &PreparedBookRuleDecision) -> String {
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
/// matching the landed collection fingerprint convention.
fn fingerprint(
    actor: &FinanceBookRuleCommandActor,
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
fn authority_value(actor: &FinanceBookRuleCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceBookRuleCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceBookRuleCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceBookRuleCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `samePerson`: the preparer, or any linked person user id.
fn same_person(actor: &FinanceBookRuleCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceBookRuleCommandActor) -> bool {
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

/// Prepare replay (TS `commandReplay` port): a stored receipt is
/// verified with its own record id; a miss returns `None` and the
/// caller mints the fresh record id.
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceBookRuleCommandActor,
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

/// Decide replay (TS `reviewReplay` port): the fingerprint always
/// binds the rule id the caller is deciding.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceBookRuleCommandActor,
    command: &CommandKey,
    operation: &str,
    rule_id: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, rule_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

/// Commit the workflow receipt envelope on the caller's unit through
/// the admitted `finance_command_receipt` kind, with the retained TS
/// `nativeFinanceCommandCommit` values. The business writes already
/// executed on this unit share its transaction, so receipt and
/// effects commit or roll back together. The receipt statement is a
/// ledger-only `SELECT 1`, so only the stored result is verified
/// (the retained kind writes no business rows).
struct ReceiptCommit<'a, T> {
    actor: &'a FinanceBookRuleCommandActor,
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

async fn commit_receipt<T>(c: &mut PgConnection, commit: ReceiptCommit<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        actor,
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = commit;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let values = vec![
        json!(operation),
        json!(record_id),
        json!(version.to_string()),
        json!(actor.user_id),
        json!(now.to_string()),
        json!("command"),
        json!("receipt"),
        json!(command.as_str()),
    ];
    let outcome = execute_command(RECEIPT_KIND, values, command.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

/// Renumber plan `?` placeholders to Postgres `$n` (same rewrite as
/// the sibling owner reads; these plans carry no `?` in literals).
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

async fn plan_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

async fn lock_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let lock = lock_statement(kind).ok_or_else(unavailable)?;
    if lock.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(lock.sql))
}

async fn fresh_id(c: &mut PgConnection) -> Result<String, Error> {
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await?;
    Ok(id)
}

/// Existence probe (`SELECT 1` plans): any returned row is a hit.
async fn read_exists(c: &mut PgConnection, sql: String, binds: Vec<&str>) -> Result<bool, Error> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind);
    }
    let exists = query.fetch_optional(&mut *c).await?;
    Ok(exists.is_some())
}

/// Active chart pair (`finance_rd_book_chart_pair`).
async fn read_charts(
    c: &mut PgConnection,
    company: &str,
    primary: &str,
    secondary: &str,
) -> Result<Vec<ChartRow>, Error> {
    let sql = plan_sql(RD_BOOK_CHART_PAIR, 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(primary)
        .bind(secondary)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(ChartRow {
                base_currency: row.try_get("base_currency")?,
            })
        })
        .collect()
}

/// Existing approved rule for the secondary chart
/// (`finance_rd_book_primary_chart_by_rule`); the retained TS bind
/// list carries no Company scope.
async fn read_existing_primary(
    c: &mut PgConnection,
    secondary: &str,
) -> Result<Option<String>, Error> {
    let sql = plan_sql(RD_BOOK_PRIMARY_CHART_BY_RULE, 1).await?;
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
        .bind(secondary)
        .fetch_optional(&mut *c)
        .await
        .map_err(Error::from)
}

/// Accounts of both charts (`finance_rd_book_accounts`).
async fn read_accounts(
    c: &mut PgConnection,
    company: &str,
    primary: &str,
    secondary: &str,
) -> Result<Vec<AccountRow>, Error> {
    let sql = plan_sql(RD_BOOK_ACCOUNTS, 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(primary)
        .bind(secondary)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(AccountRow {
                id: row.try_get("id")?,
                chart_id: row.try_get("chart_id")?,
                category: row.try_get("category")?,
                control_kind: row.try_get("control_kind")?,
                currency: row.try_get("currency")?,
                status: row.try_get("status")?,
            })
        })
        .collect()
}

/// Source opening rows before the effective date
/// (`finance_rd_book_opening_balances`), projected through
/// `to_jsonb` like the sibling workspace reads so the numeric
/// `minor` sum decodes exactly.
async fn read_opening(
    c: &mut PgConnection,
    company: &str,
    chart: &str,
    date: &str,
) -> Result<Vec<BookOpeningRow>, Error> {
    let plan = plan_sql(RD_BOOK_OPENING_BALANCES, 3).await?;
    let sql = format!("SELECT to_jsonb(t)::text FROM ({plan}) t");
    let texts = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart)
        .bind(date)
        .fetch_all(&mut *c)
        .await?;
    let mut rows = Vec::with_capacity(texts.len());
    for text in &texts {
        let value: Value = serde_json::from_str(text).map_err(|_| unavailable())?;
        let minor = match value.get("minor") {
            Some(Value::Number(number)) => number.as_i64().ok_or_else(unavailable)?,
            Some(Value::String(text)) => text.parse::<i64>().map_err(|_| unavailable())?,
            _ => return Err(unavailable()),
        };
        rows.push(BookOpeningRow {
            account_id: value
                .get("accountId")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            dimensions: value
                .get("dimensions")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            minor,
        });
    }
    Ok(rows)
}

/// Canonical `JSON.stringify(rows)` in TS key order
/// (`accountId`, `dimensions`, `minor`): the exact text stored as
/// `opening_json` and hashed as `openingHash`.
fn opening_json(rows: &[BookOpeningRow]) -> String {
    let items = rows
        .iter()
        .map(|row| {
            format!(
                "{{\"accountId\":{},\"dimensions\":{},\"minor\":{}}}",
                json_string(&row.account_id),
                json_string(&row.dimensions),
                row.minor,
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("[{items}]")
}

/// Retained TS money-scale gate: the Company/ISO scale must resolve
/// and must be two decimals. The unresolved-scale message collapses
/// to the landed Rust static text (the TS application forwards the
/// dynamic `currencyScale` error message, which `BusinessError`
/// cannot carry); the code and status match.
async fn require_two_decimal_scale(
    c: &mut PgConnection,
    company: &str,
    currency: &str,
) -> Result<(), Error> {
    let scales = company_currency_scales(c, company).await?;
    let configured = scales.get(currency).copied();
    let scale = money_snapshot_scale(currency, configured)
        .map_err(|_| invalid("CURRENCY_SCALE_REQUIRED", "Use a configured ISO currency scale."))?;
    if scale != 2 {
        return Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        ));
    }
    Ok(())
}

/// Insert the drafted rule row (`books_rule_prepare` statement) with
/// typed binds; the `opening_json` text may exceed the owner-write
/// per-value bound, which is why this write does not ride the
/// admitted-kind values array.
async fn insert_rule(
    c: &mut PgConnection,
    actor: &FinanceBookRuleCommandActor,
    prepared: &PreparedBookRule,
    id: &str,
    opening_text: &str,
    opening_hash: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "INSERT INTO finance_book_rules(id,company_id,primary_chart_id,secondary_chart_id,effective_date,prepared_by,reason,opening_json,opening_hash,opening_period_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(id)
    .bind(&actor.company_id)
    .bind(&prepared.primary_chart_id)
    .bind(&prepared.secondary_chart_id)
    .bind(&prepared.effective_date)
    .bind(&actor.user_id)
    .bind(&prepared.reason)
    .bind(opening_text)
    .bind(opening_hash)
    .bind(&prepared.opening_period_id)
    .bind(now)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

/// Insert the drafted account mappings (`books_account_mapping`).
async fn insert_mappings(
    c: &mut PgConnection,
    id: &str,
    mappings: &[PreparedBookMapping],
) -> Result<(), Error> {
    for mapping in mappings {
        let result = sqlx::query(
            "INSERT INTO finance_book_account_mappings(rule_id,primary_account_id,secondary_account_id) VALUES($1,$2,$3)",
        )
        .bind(id)
        .bind(&mapping.primary_account_id)
        .bind(&mapping.secondary_account_id)
        .execute(&mut *c)
        .await?;
        if result.rows_affected() != 1 {
            return Err(unavailable());
        }
    }
    Ok(())
}

/// Insert the reviewed opening journal (`books_opening_journal`
/// statement) for the first approved activation.
async fn insert_opening_journal(
    c: &mut PgConnection,
    rule: &RuleRow,
    reviewer: &str,
    now: i64,
) -> Result<String, Error> {
    let journal_id = format!("book-opening-{}", rule.id);
    let result = sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,is_opening,created_by,posted_by,posted_at,created_at,updated_at) SELECT $1,company_id,id,$2,$3,$4,base_currency,1000000,'book_opening',$5,'Reviewed secondary book opening','posted',1,$6,$7,$8,$9,$10 FROM finance_charts WHERE id=$11",
    )
    .bind(&journal_id)
    .bind(&rule.opening_period_id)
    .bind(&journal_id)
    .bind(&rule.effective_date)
    .bind(&rule.id)
    .bind(&rule.prepared_by)
    .bind(reviewer)
    .bind(now)
    .bind(now)
    .bind(now)
    .bind(&rule.secondary_chart_id)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(journal_id)
}

/// Insert one opening journal line per retained opening row
/// (`books_opening_journal_lines` statement). Unlike the TS steps,
/// a line whose mapping no longer resolves fails closed here
/// instead of silently posting a short journal.
async fn insert_opening_lines(
    c: &mut PgConnection,
    journal_id: &str,
    rule_id: &str,
    rows: &[BookOpeningRow],
) -> Result<(), Error> {
    for (index, row) in rows.iter().enumerate() {
        let debit = row.minor.max(0);
        let credit = (-row.minor).max(0);
        let result = sqlx::query(
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) SELECT $1,$2,secondary_account_id,$3,$4,$5,$6,$7,$8 FROM finance_book_account_mappings WHERE rule_id=$9 AND primary_account_id=$10",
        )
        .bind(format!("{journal_id}-{index}"))
        .bind(journal_id)
        .bind(debit)
        .bind(credit)
        .bind(debit)
        .bind(credit)
        .bind(&row.dimensions)
        .bind(i64::try_from(index).map_err(|_| unavailable())?)
        .bind(rule_id)
        .bind(&row.account_id)
        .execute(&mut *c)
        .await?;
        if result.rows_affected() != 1 {
            return Err(unavailable());
        }
    }
    Ok(())
}

/// Apply the reviewed decision to the rule row
/// (`books_rule_decision` statement).
async fn apply_rule_decision(
    c: &mut PgConnection,
    status: &str,
    actor: &FinanceBookRuleCommandActor,
    reason: &str,
    now: i64,
    rule_id: &str,
) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_book_rules SET status=$1,version=version+1,reviewed_by=$2,review_reason=$3,reviewed_at=$4 WHERE id=$5",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(reason)
    .bind(now)
    .bind(rule_id)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

/// Locked rule row (`finance_lock_book_rules_rowu`): `SELECT * ...
/// FOR UPDATE` scoped to the Company; `None` is the TS 404 miss.
async fn read_rule(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<RuleRow>, Error> {
    let sql = lock_sql(FINANCE_LOCK_BOOK_RULES_ROWU, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(RuleRow {
            id: row.try_get("id")?,
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            primary_chart_id: row.try_get("primary_chart_id")?,
            secondary_chart_id: row.try_get("secondary_chart_id")?,
            effective_date: row.try_get("effective_date")?,
            opening_json: row.try_get("opening_json")?,
            opening_hash: row.try_get("opening_hash")?,
            opening_period_id: row.try_get("opening_period_id")?,
            prepared_by: row.try_get("prepared_by")?,
        })
    })
    .transpose()
}

/// Primary-chart advisory lock (`finance_lock_advisory_xact_hashed`
/// on `finance-book-{primaryChartId}`), the TS `lockPrimary` port.
async fn lock_primary(c: &mut PgConnection, primary_chart_id: &str) -> Result<(), Error> {
    let sql = lock_sql(FINANCE_LOCK_ADVISORY_XACT_HASHED, 1).await?;
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(format!("finance-book-{primary_chart_id}"))
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// Prepare a secondary-book rule draft on the caller's open
/// serializable transaction (lock the sources first with
/// [`lock_finance_book_rule_command_sources`]). Retained order:
/// purchase + write permission, schema validation, replay, chart
/// pair, money scales, currency equality, chain, immutable source,
/// empty target, opening period, per-mapping account checks,
/// unmapped source accounts, balanced opening, then the rule,
/// mapping and receipt writes.
#[allow(clippy::too_many_lines)]
pub async fn prepare_book_rule(
    c: &mut PgConnection,
    actor: &FinanceBookRuleCommandActor,
    facts: &FinanceBookRuleCommandFacts,
    command: &CommandKey,
    input: &BookRulePrepareInput,
    now: i64,
) -> Result<PreparedBookRuleResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_book_rule_input(input).map_err(Error::from)?;
    let input_json = prepare_input_json(&prepared);
    if let Some(raw) = replay_stored(c, actor, command, PREPARE_OPERATION, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let charts = read_charts(
        c,
        &actor.company_id,
        &prepared.primary_chart_id,
        &prepared.secondary_chart_id,
    )
    .await?;
    if charts.len() != 2 {
        return Err(invalid(
            "BOOK_CHART_REQUIRED",
            "Select two active Company books.",
        ));
    }
    require_two_decimal_scale(c, &actor.company_id, &charts[0].base_currency).await?;
    require_two_decimal_scale(c, &actor.company_id, &charts[1].base_currency).await?;
    if charts[0].base_currency != charts[1].base_currency {
        return Err(invalid(
            "BOOK_CURRENCY_ADAPTER_REQUIRED",
            "The initial book adapter requires the same functional currency to preserve settled carrying amounts.",
        ));
    }
    // Retained TS bind order: company, primary, secondary (the plan
    // binds them to secondary_chart_id, then primary_chart_id).
    let chain_sql = plan_sql(RD_BOOK_CHAIN, 3).await?;
    if read_exists(
        c,
        chain_sql,
        vec![
            &actor.company_id,
            &prepared.primary_chart_id,
            &prepared.secondary_chart_id,
        ],
    )
    .await?
    {
        return Err(invalid(
            "BOOK_CHAIN_FORBIDDEN",
            "A secondary book cannot be another book's source.",
        ));
    }
    let existing_primary = read_existing_primary(c, &prepared.secondary_chart_id).await?;
    if let Some(primary) = &existing_primary {
        if *primary != prepared.primary_chart_id {
            return Err(invalid(
                "BOOK_SOURCE_IMMUTABLE",
                "An active secondary book keeps its original primary book.",
            ));
        }
    } else {
        let posted_sql = plan_sql(RD_BOOK_POSTED_CHART, 1).await?;
        if read_exists(c, posted_sql, vec![&prepared.secondary_chart_id]).await? {
            return Err(invalid(
                "BOOK_TARGET_NOT_EMPTY",
                "Start the secondary book with a reviewed opening; existing posted ledgers cannot be attached.",
            ));
        }
    }
    let period_sql = plan_sql(RD_BOOK_OPEN_PERIOD, 4).await?;
    if !read_exists(
        c,
        period_sql,
        vec![
            &actor.company_id,
            &prepared.opening_period_id,
            &prepared.effective_date,
            &prepared.effective_date,
        ],
    )
    .await?
    {
        return Err(invalid(
            "BOOK_OPENING_PERIOD_REQUIRED",
            "The opening date must be in an open Company period.",
        ));
    }
    let accounts = read_accounts(
        c,
        &actor.company_id,
        &prepared.primary_chart_id,
        &prepared.secondary_chart_id,
    )
    .await?;
    for mapping in &prepared.mappings {
        let source = accounts
            .iter()
            .find(|account| account.id == mapping.primary_account_id);
        let target = accounts
            .iter()
            .find(|account| account.id == mapping.secondary_account_id);
        let invalid_mapping = match (source, target) {
            (Some(source), Some(target)) => {
                source.chart_id != prepared.primary_chart_id
                    || target.chart_id != prepared.secondary_chart_id
                    || source.status != "active"
                    || target.status != "active"
                    || source.category != target.category
                    || source.control_kind != target.control_kind
                    || source.currency != target.currency
            }
            _ => true,
        };
        if invalid_mapping {
            return Err(invalid(
                "BOOK_ACCOUNT_MAPPING_INVALID",
                "Map active Company accounts with the same category, currency and control kind.",
            ));
        }
        if existing_primary.is_some() {
            let changed_sql = plan_sql(RD_BOOK_MAPPING_CHANGED, 3).await?;
            if read_exists(
                c,
                changed_sql,
                vec![
                    &prepared.secondary_chart_id,
                    &mapping.primary_account_id,
                    &mapping.secondary_account_id,
                ],
            )
            .await?
            {
                return Err(invalid(
                    "BOOK_CARRYING_MAPPING_CHANGED",
                    "Keep existing account mappings; moving carrying balances requires a reviewed book transition.",
                ));
            }
        }
    }
    let mapped: BTreeSet<&str> = prepared
        .mappings
        .iter()
        .map(|mapping| mapping.primary_account_id.as_str())
        .collect();
    if accounts.iter().any(|account| {
        account.chart_id == prepared.primary_chart_id
            && account.status == "active"
            && !mapped.contains(account.id.as_str())
    }) {
        return Err(invalid(
            "BOOK_ACCOUNT_MAPPING_REQUIRED",
            "Map every active source account before enabling the book.",
        ));
    }
    let rows = read_opening(
        c,
        &actor.company_id,
        &prepared.primary_chart_id,
        &prepared.effective_date,
    )
    .await?;
    let mut total: i64 = 0;
    for row in &rows {
        if !(-9007199254740991..=9007199254740991).contains(&row.minor) {
            return Err(invalid(
                "BOOK_OPENING_UNBALANCED",
                "The source opening must balance within supported money precision.",
            ));
        }
        total = total.checked_add(row.minor).ok_or_else(|| {
            invalid(
                "BOOK_OPENING_UNBALANCED",
                "The source opening must balance within supported money precision.",
            )
        })?;
    }
    if total != 0 {
        return Err(invalid(
            "BOOK_OPENING_UNBALANCED",
            "The source opening must balance within supported money precision.",
        ));
    }
    let id = fresh_id(c).await?;
    let opening_text = opening_json(&rows);
    let opening_hash = sha256_hex(&opening_text);
    let result = PreparedBookRuleResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        opening_hash: opening_hash.clone(),
        opening: rows.clone(),
    };
    insert_rule(c, actor, &prepared, &id, &opening_text, &opening_hash, now).await?;
    insert_mappings(c, &id, &prepared.mappings).await?;
    let request_hash = fingerprint(actor, PREPARE_OPERATION, &id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation: PREPARE_OPERATION,
            record_id: &id,
            version: 1,
            request_hash: &request_hash,
            command,
            now,
            result: &result,
        },
    )
    .await
}

pub struct DecideBookRule<'a> {
    pub actor: &'a FinanceBookRuleCommandActor,
    pub facts: &'a FinanceBookRuleCommandFacts,
    pub command: &'a CommandKey,
    pub rule_id: &'a str,
    pub action: &'a str,
    pub input: &'a BookRuleDecisionInput,
    pub now: i64,
}

/// Decide a book-rule draft (`approve` / `reject`) on the caller's
/// open serializable transaction. Retained order: purchase +
/// approve permission, schema validation, replay, locked rule row,
/// draft/version check, independent approver, primary advisory
/// lock, retained opening parse, approve-only opening hash /
/// activation date / empty target checks and the opening-period
/// guard recheck, then the journal (first activation only), rule
/// decision and receipt writes.
#[allow(clippy::too_many_lines)]
pub async fn decide_book_rule(
    c: &mut PgConnection,
    args: DecideBookRule<'_>,
) -> Result<DecidedBookRuleResult, Error> {
    let DecideBookRule {
        actor,
        facts,
        command,
        rule_id,
        action,
        input,
        now,
    } = args;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "approve" => ("approved", "finance.book.approve"),
        "reject" => ("rejected", "finance.book.reject"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the book rule decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    let decision = validate_book_rule_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, operation, rule_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(rule) = read_rule(c, rule_id, &actor.company_id).await? else {
        return Err(rule_not_found());
    };
    if rule.status != "draft" || rule.version != decision.expected_version {
        return Err(conflict(
            "STALE_VERSION",
            "Reload this book rule before review.",
        ));
    }
    if same_person(actor, &rule.prepared_by) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "SELF_REVIEW_FORBIDDEN",
            "Another person must approve the book rule and opening.",
        )
        .into());
    }
    lock_primary(c, &rule.primary_chart_id).await?;
    // The retained TS parses the stored opening for both actions
    // before the approve branch; a malformed stored opening fails
    // closed here as well.
    let rows: Vec<BookOpeningRow> =
        serde_json::from_str(&rule.opening_json).map_err(|_| unavailable())?;
    let mut create_opening = false;
    if action == "approve" {
        let current = read_opening(
            c,
            &actor.company_id,
            &rule.primary_chart_id,
            &rule.effective_date,
        )
        .await?;
        if sha256_hex(&opening_json(&current)) != rule.opening_hash {
            return Err(conflict(
                "STALE_BOOK_OPENING",
                "Source balances changed. Prepare a fresh opening for review.",
            ));
        }
        let since_sql = plan_sql(RD_BOOK_SOURCE_POSTED_SINCE, 2).await?;
        if read_exists(
            c,
            since_sql,
            vec![&rule.primary_chart_id, &rule.effective_date],
        )
        .await?
        {
            return Err(conflict(
                "BOOK_ACTIVATION_DATE_USED",
                "Choose an activation date after all existing source postings.",
            ));
        }
        let active_sql = plan_sql(RD_BOOK_SECONDARY_RULE_ACTIVE, 1).await?;
        let already_active =
            read_exists(c, active_sql, vec![&rule.secondary_chart_id]).await?;
        if !already_active {
            let posted_sql = plan_sql(RD_BOOK_POSTED_CHART, 1).await?;
            if read_exists(c, posted_sql, vec![&rule.secondary_chart_id]).await? {
                return Err(conflict(
                    "BOOK_TARGET_NOT_EMPTY",
                    "The target ledger changed. Prepare a new rule.",
                ));
            }
        }
        create_opening = !rows.is_empty() && !already_active;
        // Retained opening-period guard rechecked as the identical
        // open-period read before the commit writes.
        let guard_sql = plan_sql(RD_BOOK_OPEN_PERIOD, 4).await?;
        if !read_exists(
            c,
            guard_sql,
            vec![
                &actor.company_id,
                &rule.opening_period_id,
                &rule.effective_date,
                &rule.effective_date,
            ],
        )
        .await?
        {
            return Err(conflict(
                "PERIOD_CLOSED",
                "The posting date is covered by a closed or closing Company period. Use the next open date or independently reopen it.",
            ));
        }
    }
    if create_opening {
        let journal_id = insert_opening_journal(c, &rule, &actor.user_id, now).await?;
        insert_opening_lines(c, &journal_id, rule_id, &rows).await?;
    }
    apply_rule_decision(c, status, actor, &decision.reason, now, rule_id).await?;
    let result = DecidedBookRuleResult {
        id: rule_id.to_owned(),
        status: status.to_owned(),
        version: rule.version + 1,
    };
    let request_hash = fingerprint(actor, operation, rule_id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation,
            record_id: rule_id,
            version: result.version,
            request_hash: &request_hash,
            command,
            now,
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

    fn mapping(primary: &str, secondary: &str) -> BookRuleMappingInput {
        BookRuleMappingInput {
            primary_account_id: primary.to_owned(),
            secondary_account_id: secondary.to_owned(),
        }
    }

    fn input() -> BookRulePrepareInput {
        BookRulePrepareInput {
            primary_chart_id: "primary".to_owned(),
            secondary_chart_id: "secondary".to_owned(),
            effective_date: "2026-01-01".to_owned(),
            opening_period_id: "period-1".to_owned(),
            reason: "  Open the secondary book.  ".to_owned(),
            mappings: vec![
                mapping("cash-p", "cash-s"),
                mapping("bank-p", "bank-s"),
            ],
        }
    }

    fn actor() -> FinanceBookRuleCommandActor {
        FinanceBookRuleCommandActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "accountant".to_owned(),
            authority: None,
            iam: None,
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: vec!["user-1-alias".to_owned()],
        }
    }

    #[test]
    fn validate_mirrors_book_rule_schema() {
        let ok = validate_book_rule_input(&input()).unwrap();
        assert_eq!(ok.reason, "Open the secondary book.");
        assert_eq!(ok.mappings.len(), 2);
        let mut duplicate_source = input();
        duplicate_source.mappings[1].primary_account_id = "cash-p".to_owned();
        let mut duplicate_target = input();
        duplicate_target.mappings[1].secondary_account_id = "cash-s".to_owned();
        let mut short_date = input();
        short_date.effective_date = "2026-02-29".to_owned();
        let mut one_mapping = input();
        one_mapping.mappings.pop();
        let mut empty_id = input();
        empty_id.primary_chart_id.clear();
        for bad in [
            duplicate_source,
            duplicate_target,
            short_date,
            one_mapping,
            empty_id,
        ] {
            let error = validate_book_rule_input(&bad).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn validate_decision_mirrors_review_schema() {
        let ok = validate_book_rule_decision_input(&BookRuleDecisionInput {
            expected_version: 1,
            reason: "  Reviewed the opening.  ".to_owned(),
        })
        .unwrap();
        assert_eq!(ok.reason, "Reviewed the opening.");
        for bad in [
            BookRuleDecisionInput {
                expected_version: 0,
                reason: "Reviewed the opening.".to_owned(),
            },
            BookRuleDecisionInput {
                expected_version: 1,
                reason: "no".to_owned(),
            },
        ] {
            assert_eq!(
                validate_book_rule_decision_input(&bad).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        }
    }

    #[test]
    fn input_json_pins_schema_key_order() {
        let prepared = validate_book_rule_input(&input()).unwrap();
        assert_eq!(
            prepare_input_json(&prepared),
            r#"{"primaryChartId":"primary","secondaryChartId":"secondary","effectiveDate":"2026-01-01","openingPeriodId":"period-1","reason":"Open the secondary book.","mappings":[{"primaryAccountId":"cash-p","secondaryAccountId":"cash-s"},{"primaryAccountId":"bank-p","secondaryAccountId":"bank-s"}]}"#
        );
        let decision = PreparedBookRuleDecision {
            expected_version: 1,
            reason: "Reviewed the opening.".to_owned(),
        };
        assert_eq!(
            decision_input_json(&decision),
            r#"{"expectedVersion":1,"reason":"Reviewed the opening."}"#
        );
    }

    #[test]
    fn opening_json_pins_retained_row_shape() {
        let rows = vec![
            BookOpeningRow {
                account_id: "cash-p".to_owned(),
                dimensions: "{}".to_owned(),
                minor: 1500,
            },
            BookOpeningRow {
                account_id: "bank-p".to_owned(),
                dimensions: "{\"branch\":\"A\"}".to_owned(),
                minor: -1500,
            },
        ];
        assert_eq!(
            opening_json(&rows),
            r#"[{"accountId":"cash-p","dimensions":"{}","minor":1500},{"accountId":"bank-p","dimensions":"{\"branch\":\"A\"}","minor":-1500}]"#
        );
        let parsed: Vec<BookOpeningRow> =
            serde_json::from_str(&opening_json(&rows)).unwrap();
        assert_eq!(parsed, rows);
    }

    #[test]
    fn authorize_checks_purchase_before_permission() {
        let facts = |write: bool, approve: bool, purchased: bool, disabled: bool| {
            FinanceBookRuleCommandFacts {
                has_write_permission: write,
                has_approve_permission: approve,
                purchased,
                enforcement_disabled: disabled,
            }
        };
        assert_eq!(
            code(&authorize_write(&facts(false, false, false, false)).unwrap_err()),
            "PACKAGE_REQUIRED"
        );
        assert_eq!(
            code(&authorize_write(&facts(false, false, true, false)).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            code(&authorize_decide(&facts(true, false, true, false)).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert!(authorize_decide(&facts(false, true, true, false)).is_ok());
        assert!(authorize_write(&facts(true, false, false, true)).is_ok());
    }

    #[test]
    fn same_person_covers_linked_person_ids() {
        assert!(same_person(&actor(), "user-1"));
        assert!(same_person(&actor(), "user-1-alias"));
        assert!(!same_person(&actor(), "user-2"));
    }
}
