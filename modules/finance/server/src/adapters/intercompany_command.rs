//! Native Finance intercompany commands (group entity, transactions,
//! document pairs).
//!
//! Owner successors of the retained TS chains
//! `application/intercompany.ts` (`createGroupEntity` /
//! `createIntercompany` / `decideIntercompany`) over
//! `adapters/finance-intercompany.ts` and
//! `application/intercompany-pairs.ts` (`prepareIntercompanyPair` /
//! `decideIntercompanyPair`) over `adapters/finance-intercompany-pairs.ts`
//! for `POST .../finance/group-entities`,
//! `POST .../finance/intercompany[/{id}/{match|settle|eliminate}]` and
//! `POST .../finance/intercompany-pairs[/{id}/{confirm|reverse|reject}]`.
//! Reads execute the registered plans in `native_finance_read_sql.rs`
//! verbatim on the caller's serializable unit (the `_enforced` point
//! variants only in enforced package mode, exactly like the TS
//! `groupHistoryPredicate` selection the sibling workspace read uses);
//! writes commit through the admitted owner-write kinds
//! `collab_finance_group_entity`, `collab_finance_intercompany_create`,
//! `collab_finance_intercompany_decide`, `collab_intercompany_pair_create`,
//! `collab_intercompany_pair_confirm` and `collab_intercompany_pair_void`
//! with the workflow receipt envelope, exactly like the TS
//! `nativeFinanceCommit` transport. Replay reads `command_receipts`
//! first and compares the retained fingerprint (SHA-256 of the canonical
//! actor/operation/record/input JSON in TS key order), so a mismatched
//! key fails 409 `IDEMPOTENCY_CONFLICT`. The retained guard conditions
//! are rechecked as the application reads above on the same locked
//! unit. Composition owns the session, permissions, Holding scope, the
//! `finance.advanced` purchase decision, the enforced-history witness
//! and the Company-money currency scale (the TS `requireFinanceMoneyScale`
//! settings read carries no SQL); this module rechecks the decided
//! facts and never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_read_sql::{
    FINANCE_RD_COMPANY_TOOL_ENABLED, FINANCE_RD_GROUP_ENTITY_HOLDING_COMPANY,
    FINANCE_RD_INTERCOMPANY_PAIR_LINES, FINANCE_RD_INTERCOMPANY_PAIR_POINT,
    FINANCE_RD_INTERCOMPANY_PAIR_POINT_ENFORCED, FINANCE_RD_INTERCOMPANY_POINT,
    FINANCE_RD_INTERCOMPANY_POINT_ENFORCED, RD_INTERCOMPANY_ACTIVE_COMPANY,
    RD_INTERCOMPANY_ENTITIES, RD_INTERCOMPANY_EXISTING_ENTITY, RD_INTERCOMPANY_JOURNAL,
    RD_INTERCOMPANY_JOURNAL_POSTED, RD_INTERCOMPANY_PREVIOUS_ACTOR, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const GROUP_ENTITY_KIND: &str = "collab_finance_group_entity";
const GROUP_ENTITY_CREATE_OPERATION: &str = "finance.group-entity.create";
const INTERCOMPANY_CREATE_KIND: &str = "collab_finance_intercompany_create";
const INTERCOMPANY_CREATE_OPERATION: &str = "finance.intercompany.create";
const INTERCOMPANY_DECIDE_KIND: &str = "collab_finance_intercompany_decide";
const PAIR_CREATE_KIND: &str = "collab_intercompany_pair_create";
const PAIR_CONFIRM_KIND: &str = "collab_intercompany_pair_confirm";
const PAIR_VOID_KIND: &str = "collab_intercompany_pair_void";
const PAIR_PREPARE_OPERATION: &str = "finance.intercompany-pair.prepare";
const GROUP_REPORTING_TOOL: &str = "group_reporting";
const CREATED_EVENT_REASON: &str = "Intercompany item prepared for independent matching.";

/// Exact browser request shape of `groupEntitySchema`. Unknown keys are
/// ignored (Zod strips them); the service validates trimmed lengths.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupEntityInput {
    pub company_id: String,
    pub reporting_name: String,
    pub functional_currency: String,
}

/// Exact browser request shape of `intercompanyTransactionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IntercompanyTransactionInput {
    pub target_company_id: String,
    pub reference: String,
    pub currency: String,
    pub amount: String,
    pub source_journal_id: Option<String>,
    pub target_journal_id: Option<String>,
}

/// Exact browser request shape of `intercompanyDecisionSchema` and
/// `intercompanyPairDecisionSchema` (identical fields).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IntercompanyDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// One side of `intercompanyPairSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct IntercompanyPairSideInput {
    pub company_id: String,
    pub journal_id: String,
    pub account_id: String,
}

/// Exact browser request shape of `intercompanyPairSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IntercompanyPairInput {
    pub reference: String,
    pub source: IntercompanyPairSideInput,
    pub target: IntercompanyPairSideInput,
    pub currency: String,
    pub amount: String,
    pub reason: String,
}

/// Receipt result of the group-entity create commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GroupEntityCommandResult {
    pub id: String,
    #[serde(rename = "companyId")]
    pub company_id: String,
    pub status: String,
    pub version: i64,
}

/// Receipt result of the intercompany create (with `amountMinor`) and
/// decide commits (without it).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct IntercompanyCommandResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(
        rename = "amountMinor",
        skip_serializing_if = "Option::is_none",
        default
    )]
    pub amount_minor: Option<i64>,
}

/// Receipt result of the pair prepare and decide commits.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct IntercompanyPairCommandResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// The decided Finance actor (organization ids only; no session or
/// permission is minted here). `authority` and `iam` mirror the TS
/// WorkContext facts the retained fingerprint binds; `person_user_ids`
/// mirrors `iam.personUserIds` for the pair independent-reviewer rule.
#[derive(Clone, Debug)]
pub struct IntercompanyCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<Value>,
    pub iam: Option<Value>,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
}

/// Facts composition already proved: the per-action Finance grants,
/// Holding scope, the `finance.advanced` purchase decision for the
/// command purpose, the enforced-history witness, and (pairs only) the
/// Company-money currency scale for the actor Company. When package
/// enforcement is disabled the purchase fact is ignored, exactly like
/// the TS boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(Default)]
pub struct IntercompanyCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub has_pay_permission: bool,
    pub holding_scoped: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
    pub history_enforced: bool,
    pub currency_scale: Option<i64>,
}


/// Validated group-entity facts: trimmed names, uppercased currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedGroupEntity {
    pub company_id: String,
    pub reporting_name: String,
    pub functional_currency: String,
}

/// Validated intercompany-create facts: trimmed reference, uppercased
/// currency; the amount stays a decimal string (minor conversion is a
/// service step after the entity reads, like TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedIntercompanyCreate {
    pub target_company_id: String,
    pub reference: String,
    pub currency: String,
    pub amount: String,
    pub source_journal_id: Option<String>,
    pub target_journal_id: Option<String>,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedIntercompanyDecision {
    pub expected_version: i64,
    pub reason: String,
}

/// Validated pair facts: trimmed reference/reason, uppercased currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedIntercompanyPair {
    pub reference: String,
    pub source: IntercompanyPairSideInput,
    pub target: IntercompanyPairSideInput,
    pub currency: String,
    pub amount: String,
    pub reason: String,
}

struct TransactionRow {
    status: String,
    version: i64,
}

struct PairRow {
    status: String,
    version: i64,
    prepared_by: String,
    source_json: String,
    source_hash: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_INTERCOMPANY_COMMAND_UNAVAILABLE",
        "The intercompany command is unavailable.",
    )
    .into()
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn invalid_decision() -> Error {
    validation("Intercompany decision evidence is required.").into()
}

fn invalid_pair_decision() -> Error {
    validation("Review the intercompany pair decision.").into()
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

fn holding_required_pair() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "HOLDING_FINANCE_REQUIRED",
        "Intercompany pairing requires Holding Finance authority.",
    )
    .into()
}

fn holding_required_transaction() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "HOLDING_FINANCE_REQUIRED",
        "Intercompany finance requires a Holding-scoped Finance assignment.",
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

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn unprocessable(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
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

/// Snapshot lock for the tables the intercompany commands read and
/// write. SHARE mode matches the sibling owner reads; the enforced
/// history variants additionally scan the package grant tables.
pub async fn lock_intercompany_command_sources(
    c: &mut PgConnection,
    history_enforced: bool,
) -> Result<(), Error> {
    serializable(c).await?;
    let sql = if history_enforced {
        "LOCK TABLE finance_intercompany_transactions,finance_intercompany_events,finance_group_entities,finance_intercompany_document_pairs,finance_intercompany_pair_claims,finance_journals,finance_journal_lines,finance_accounts,organization_nodes,finance_company_tools,company_package_grants,company_package_history_rights IN SHARE MODE"
    } else {
        "LOCK TABLE finance_intercompany_transactions,finance_intercompany_events,finance_group_entities,finance_intercompany_document_pairs,finance_intercompany_pair_claims,finance_journals,finance_journal_lines,finance_accounts,organization_nodes,finance_company_tools IN SHARE MODE"
    };
    sqlx::query(sql).execute(c).await?;
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n` (same rewrite as the
/// sibling owner reads; these plans carry no `?` inside literals).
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

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

fn plain_in_range(value: &str, min: usize, max: Option<usize>) -> bool {
    let len = utf16_len(value);
    len >= min && max.is_none_or(|max| len <= max)
}

/// Mirror `groupEntitySchema`: trimmed company 1..=160, trimmed
/// reporting name 2..=160, trimmed currency of exactly 3 UTF-16 units,
/// uppercased by the Zod transform.
pub fn validate_group_entity_input(
    input: &GroupEntityInput,
) -> Result<PreparedGroupEntity, BusinessError> {
    let company_id = trimmed_in_range(&input.company_id, 1, 160);
    let reporting_name = trimmed_in_range(&input.reporting_name, 2, 160);
    let currency = input.functional_currency.trim();
    if company_id.is_none() || reporting_name.is_none() || utf16_len(currency) != 3 {
        return Err(validation("Group entity details are invalid."));
    }
    Ok(PreparedGroupEntity {
        company_id: company_id.unwrap(),
        reporting_name: reporting_name.unwrap(),
        functional_currency: currency.to_uppercase(),
    })
}

/// Decimal-string shape shared by both amount schemas:
/// `^\d+(\.\d{1,MAX})?$` (ASCII digits, exactly like the JS regex).
fn amount_shape(value: &str, max_fraction: usize) -> bool {
    let Some((whole, fraction)) = value.split_once('.') else {
        return !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
    };
    !whole.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && !fraction.is_empty()
        && fraction.chars().count() <= max_fraction
        && fraction.bytes().all(|b| b.is_ascii_digit())
}

/// Exact `decimalToUnits` at scale 2 for an already-shaped amount:
/// fraction digits past scale 2 must be zero (the pair schema caps the
/// fraction at 2, so this only ever pads). Returns `None` when the
/// shape is not a plain non-negative decimal.
fn decimal_to_units(value: &str) -> Option<i128> {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (value, ""),
    };
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if fraction.chars().count() > 2 {
        if fraction[2..].bytes().any(|b| b != b'0') {
            return None;
        }
    } else if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut padded = fraction.to_owned();
    while padded.len() < 2 {
        padded.push('0');
    }
    let units: i128 = whole.parse().ok()?;
    let minor: i128 = padded[..2].parse().ok()?;
    units.checked_mul(100)?.checked_add(minor)
}

/// Exact `decimalToMinor(value, 2)` with the retained finance-policy
/// error mapping. The policy picks `INVALID_MONEY` when the message
/// includes "decimal", which both the malformed and the scale messages
/// do, so the scale failure also surfaces as `INVALID_MONEY` (the
/// policy's `MONEY_SCALE` branch is unreachable); only overflow lands
/// on `MONEY_OVERFLOW`.
fn decimal_to_minor(value: &str) -> Result<i64, Error> {
    let trimmed = value.trim();
    let (negative, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (digits, ""),
    };
    let shaped = !whole.is_empty()
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.bytes().all(|b| b.is_ascii_digit());
    if !shaped {
        return Err(unprocessable(
            "INVALID_MONEY",
            "Money must be a decimal string.",
        ));
    }
    if fraction.chars().count() > 2 && fraction[2..].bytes().any(|b| b != b'0') {
        return Err(unprocessable(
            "INVALID_MONEY",
            "Money supports at most 2 decimal places.",
        ));
    }
    let mut padded = fraction.to_owned();
    while padded.len() < 2 {
        padded.push('0');
    }
    let Ok(units) = whole.parse::<i128>() else {
        return Err(unprocessable(
            "MONEY_OVERFLOW",
            "Money amount is too large.",
        ));
    };
    let minor: i128 = padded[..2].parse().unwrap_or(0);
    let Some(amount) = units.checked_mul(100).and_then(|u| u.checked_add(minor)) else {
        return Err(unprocessable(
            "MONEY_OVERFLOW",
            "Money amount is too large.",
        ));
    };
    let signed = if negative { -amount } else { amount };
    if signed > i64::MAX as i128 || signed < i64::MIN as i128 {
        return Err(unprocessable(
            "MONEY_OVERFLOW",
            "Money amount is too large.",
        ));
    }
    Ok(signed as i64)
}

/// Mirror `intercompanyTransactionSchema`: target 1..=160 (untrimmed),
/// trimmed reference 2..=120, untrimmed currency of exactly 3 units
/// uppercased, amount matching `^\d+(\.\d{1,6})?$`, optional journal
/// ids of 1..=160 (untrimmed).
pub fn validate_intercompany_create_input(
    input: &IntercompanyTransactionInput,
) -> Result<PreparedIntercompanyCreate, BusinessError> {
    let reference = trimmed_in_range(&input.reference, 2, 120);
    let valid = plain_in_range(&input.target_company_id, 1, Some(160))
        && reference.is_some()
        && utf16_len(&input.currency) == 3
        && amount_shape(&input.amount, 6)
        && input
            .source_journal_id
            .as_deref()
            .is_none_or(|v| plain_in_range(v, 1, Some(160)))
        && input
            .target_journal_id
            .as_deref()
            .is_none_or(|v| plain_in_range(v, 1, Some(160)));
    if !valid {
        return Err(validation("Invalid intercompany transaction."));
    }
    Ok(PreparedIntercompanyCreate {
        target_company_id: input.target_company_id.clone(),
        reference: reference.unwrap(),
        currency: input.currency.to_uppercase(),
        amount: input.amount.clone(),
        source_journal_id: input.source_journal_id.clone(),
        target_journal_id: input.target_journal_id.clone(),
    })
}

/// Mirror `intercompanyDecisionSchema` /
/// `intercompanyPairDecisionSchema`: positive expected version and a
/// trimmed reason of 3..=2000 UTF-16 units.
pub fn validate_intercompany_decision_input(
    input: &IntercompanyDecisionInput,
) -> Result<PreparedIntercompanyDecision, BusinessError> {
    validate_decision(input, "Intercompany decision evidence is required.")
}

fn validate_decision(
    input: &IntercompanyDecisionInput,
    message: &'static str,
) -> Result<PreparedIntercompanyDecision, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000);
    if input.expected_version < 1 || reason.is_none() {
        return Err(validation(message));
    }
    Ok(PreparedIntercompanyDecision {
        expected_version: input.expected_version,
        reason: reason.unwrap(),
    })
}

/// Mirror `intercompanyPairDecisionSchema` (same fields, pair message).
pub fn validate_pair_decision_input(
    input: &IntercompanyDecisionInput,
) -> Result<PreparedIntercompanyDecision, BusinessError> {
    validate_decision(input, "Review the intercompany pair decision.")
}

fn valid_pair_side(side: &IntercompanyPairSideInput) -> bool {
    plain_in_range(&side.company_id, 1, None)
        && plain_in_range(&side.journal_id, 1, None)
        && plain_in_range(&side.account_id, 1, None)
}

/// Mirror `intercompanyPairSchema`: trimmed reference 2..=200, sides
/// with non-empty ids, untrimmed currency of exactly 3 units
/// uppercased, amount matching `^\d+(\.\d{1,2})?$` and greater than
/// zero units, trimmed reason 3..=2000, distinct side companies.
pub fn validate_pair_input(
    input: &IntercompanyPairInput,
) -> Result<PreparedIntercompanyPair, BusinessError> {
    let reference = trimmed_in_range(&input.reference, 2, 200);
    let reason = trimmed_in_range(&input.reason, 3, 2000);
    let amount_ok = amount_shape(&input.amount, 2)
        && decimal_to_units(&input.amount).is_some_and(|units| units > 0);
    let valid = reference.is_some()
        && reason.is_some()
        && valid_pair_side(&input.source)
        && valid_pair_side(&input.target)
        && utf16_len(&input.currency) == 3
        && amount_ok
        && input.source.company_id != input.target.company_id;
    if !valid {
        return Err(validation("Review the intercompany pair details."));
    }
    Ok(PreparedIntercompanyPair {
        reference: reference.unwrap(),
        source: input.source.clone(),
        target: input.target.clone(),
        currency: input.currency.to_uppercase(),
        amount: input.amount.clone(),
        reason: reason.unwrap(),
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_string)
}

/// Canonical parsed-input JSON in TS schema key order (the byte shape
/// `JSON.stringify` hashes for replay).
fn group_entity_input_json(prepared: &PreparedGroupEntity) -> String {
    format!(
        "{{\"companyId\":{},\"reportingName\":{},\"functionalCurrency\":{}}}",
        json_string(&prepared.company_id),
        json_string(&prepared.reporting_name),
        json_string(&prepared.functional_currency),
    )
}

/// Canonical parsed-input JSON in TS schema key order; absent optional
/// journal ids are omitted exactly like `JSON.stringify` drops
/// `undefined` values from the Zod parse output.
fn intercompany_create_input_json(prepared: &PreparedIntercompanyCreate) -> String {
    let mut out = format!(
        "{{\"targetCompanyId\":{},\"reference\":{},\"currency\":{},\"amount\":{}",
        json_string(&prepared.target_company_id),
        json_string(&prepared.reference),
        json_string(&prepared.currency),
        json_string(&prepared.amount),
    );
    if let Some(source) = &prepared.source_journal_id {
        out.push_str(&format!(",\"sourceJournalId\":{}", json_string(source)));
    }
    if let Some(target) = &prepared.target_journal_id {
        out.push_str(&format!(",\"targetJournalId\":{}", json_string(target)));
    }
    out.push('}');
    out
}

fn decision_input_json(decision: &PreparedIntercompanyDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
    )
}

fn pair_side_json(side: &IntercompanyPairSideInput) -> String {
    format!(
        "{{\"companyId\":{},\"journalId\":{},\"accountId\":{}}}",
        json_string(&side.company_id),
        json_string(&side.journal_id),
        json_string(&side.account_id),
    )
}

fn pair_input_json(prepared: &PreparedIntercompanyPair) -> String {
    format!(
        "{{\"reference\":{},\"source\":{},\"target\":{},\"currency\":{},\"amount\":{},\"reason\":{}}}",
        json_string(&prepared.reference),
        pair_side_json(&prepared.source),
        pair_side_json(&prepared.target),
        json_string(&prepared.currency),
        json_string(&prepared.amount),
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

/// Retained workflow fingerprint: SHA-256 of the canonical
/// actor/operation/record/input JSON in TS key order. An absent TS
/// authority omits its key; absent branch/department bind as null,
/// matching the landed sales fingerprint convention.
fn fingerprint(
    actor: &IntercompanyCommandActor,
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
fn authority_value(actor: &IntercompanyCommandActor) -> Value {
    let mut authority = Map::new();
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

fn actor_coherent(actor: &IntercompanyCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.holding_id.is_empty()
        && actor.holding_id.encode_utf16().count() <= 200
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

/// TS `samePerson`: the preparer, or any linked person user id.
fn same_person(actor: &IntercompanyCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

/// Retained gate order: purchased command, permission, Holding scope.
fn authorize(
    facts: &IntercompanyCommandFacts,
    permission_ok: bool,
    pair: bool,
) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    if !permission_ok {
        return Err(permission_required());
    }
    if !facts.holding_scoped {
        return Err(if pair {
            holding_required_pair()
        } else {
            holding_required_transaction()
        });
    }
    Ok(())
}

/// Replay lookup over the caller's unit: a stored receipt whose
/// operation or fingerprint differs from this request is an
/// idempotency conflict, exactly like the TS `replayCommand`.
async fn replay(
    c: &mut PgConnection,
    command: &CommandKey,
    operation: &str,
    request_hash: &str,
) -> Result<Option<String>, Error> {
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
    raw.map(Some).ok_or_else(unavailable)
}

fn parse_row(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

/// Execute a registered plan whose binds are all text (or null) and
/// return the row objects, exactly like the sibling workspace read:
/// the plan runs verbatim inside a `to_jsonb(t)` wrapper.
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    statement
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse_row)
        .collect()
}

async fn json_row(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Option<Value>, Error> {
    Ok(json_rows(c, kind, binds).await?.into_iter().next())
}

/// Existence over a registered plan returning at least one row.
async fn exists(c: &mut PgConnection, kind: &str, binds: &[Option<&str>]) -> Result<bool, Error> {
    Ok(json_row(c, kind, binds).await?.is_some())
}

fn transaction_point_plan(history_enforced: bool) -> &'static str {
    if history_enforced {
        FINANCE_RD_INTERCOMPANY_POINT_ENFORCED
    } else {
        FINANCE_RD_INTERCOMPANY_POINT
    }
}

fn pair_point_plan(history_enforced: bool) -> &'static str {
    if history_enforced {
        FINANCE_RD_INTERCOMPANY_PAIR_POINT_ENFORCED
    } else {
        FINANCE_RD_INTERCOMPANY_PAIR_POINT
    }
}

fn row_version(row: &Value) -> Option<i64> {
    match row.get("version") {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|v| v as i64)),
        Some(Value::String(text)) => text.parse().ok(),
        _ => None,
    }
}

async fn read_transaction_row(
    c: &mut PgConnection,
    id: &str,
    actor: &IntercompanyCommandActor,
    facts: &IntercompanyCommandFacts,
) -> Result<Option<TransactionRow>, Error> {
    let row = json_row(
        c,
        transaction_point_plan(facts.history_enforced),
        &[Some(id), Some(&actor.holding_id)],
    )
    .await?;
    row.map(|row| {
        Ok(TransactionRow {
            status: row
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            version: row_version(&row).ok_or_else(unavailable)?,
        })
    })
    .transpose()
}

async fn read_pair_row(
    c: &mut PgConnection,
    id: &str,
    actor: &IntercompanyCommandActor,
    facts: &IntercompanyCommandFacts,
) -> Result<Option<PairRow>, Error> {
    let row = json_row(
        c,
        pair_point_plan(facts.history_enforced),
        &[Some(id), Some(&actor.holding_id), Some(&actor.company_id)],
    )
    .await?;
    row.map(|row| {
        Ok(PairRow {
            status: row
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            version: row_version(&row).ok_or_else(unavailable)?,
            prepared_by: row
                .get("prepared_by")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            source_json: row
                .get("source_json")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            source_hash: row
                .get("source_hash")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
        })
    })
    .transpose()
}

/// The retained `group_reporting` tool gate (409
/// `FINANCE_TOOL_DISABLED` when the Company tool row is not enabled).
async fn require_group_reporting_tool(c: &mut PgConnection, company: &str) -> Result<(), Error> {
    if exists(
        c,
        FINANCE_RD_COMPANY_TOOL_ENABLED,
        &[Some(company), Some(GROUP_REPORTING_TOOL)],
    )
    .await?
    {
        return Ok(());
    }
    Err(conflict(
        "FINANCE_TOOL_DISABLED",
        "Enable this Company tool in Finance setup before preparing new work.",
    ))
}

/// The retained Company-money scale gate (pairs source step one): the
/// composition-supplied scale must resolve and equal 2.
fn require_currency_scale(facts: &IntercompanyCommandFacts) -> Result<(), Error> {
    match facts.currency_scale {
        None => Err(unprocessable(
            "CURRENCY_SCALE_REQUIRED",
            "Configure the currency's minor units.",
        )),
        Some(2) => Ok(()),
        Some(_) => Err(unprocessable(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        )),
    }
}

fn minor_part(row: &Value, field: &str) -> Option<i128> {
    match row.get(field)? {
        Value::Number(number) => number
            .as_i64()
            .map(i128::from)
            .or_else(|| number.as_u64().map(i128::from)),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// One side of the retained pair-source evidence: active group entity,
/// posted journal and its account lines in the pair currency, with the
/// signed net (debit - credit) over those lines.
struct PairSideEvidence {
    entity: Value,
    journal: Value,
    lines: Vec<Value>,
    net: i128,
}

async fn pair_side_evidence(
    c: &mut PgConnection,
    actor: &IntercompanyCommandActor,
    side: &IntercompanyPairSideInput,
    currency: &str,
    amount_units: i128,
) -> Result<PairSideEvidence, Error> {
    let entity = json_row(
        c,
        FINANCE_RD_GROUP_ENTITY_HOLDING_COMPANY,
        &[Some(&actor.holding_id), Some(&side.company_id)],
    )
    .await?;
    let journal = json_row(
        c,
        RD_INTERCOMPANY_JOURNAL_POSTED,
        &[
            Some(&side.journal_id),
            Some(&side.company_id),
            Some(currency),
        ],
    )
    .await?;
    let lines = json_rows(
        c,
        FINANCE_RD_INTERCOMPANY_PAIR_LINES,
        &[
            Some(&side.journal_id),
            Some(&side.account_id),
            Some(&side.company_id),
        ],
    )
    .await?;
    let (Some(entity), Some(journal)) = (entity, journal) else {
        return Err(conflict(
            "INTERCOMPANY_POSTED_DOCUMENT_REQUIRED",
            "Select original posted document accounts from two active Group Companies in the same transaction currency.",
        ));
    };
    if lines.is_empty() {
        return Err(conflict(
            "INTERCOMPANY_POSTED_DOCUMENT_REQUIRED",
            "Select original posted document accounts from two active Group Companies in the same transaction currency.",
        ));
    }
    let mut net: i128 = 0;
    for line in &lines {
        let debit = minor_part(line, "debit_minor").ok_or_else(unavailable)?;
        let credit = minor_part(line, "credit_minor").ok_or_else(unavailable)?;
        net += debit - credit;
    }
    if net.abs() != amount_units {
        return Err(conflict(
            "INTERCOMPANY_DOCUMENT_AMOUNT_CHANGED",
            "Pair the complete signed account amount from each posted document.",
        ));
    }
    Ok(PairSideEvidence {
        entity,
        journal,
        lines,
        net,
    })
}

fn evidence_json(evidence: &[PairSideEvidence]) -> String {
    let sides: Vec<Value> = evidence
        .iter()
        .map(|side| {
            json!({
                "entity": side.entity,
                "journal": side.journal,
                "lines": side.lines,
                "net": side.net.to_string(),
            })
        })
        .collect();
    Value::Array(sides).to_string()
}

/// Retained pair source: currency-scale gate, both sides' posted
/// evidence, equal-opposite nets, and the balance/P&L category rule.
/// Returns the stored source JSON and its SHA-256 (the TS
/// `JSON.stringify({input, evidence})` preimage shape; row objects
/// serialize in this crate's map order, so a TS-prepared pair's stored
/// hash can differ after cutover and safely fails the confirm
/// re-verification instead of double-writing).
async fn pair_source(
    c: &mut PgConnection,
    actor: &IntercompanyCommandActor,
    facts: &IntercompanyCommandFacts,
    prepared: &PreparedIntercompanyPair,
) -> Result<(String, String), Error> {
    require_currency_scale(facts)?;
    let amount_units = decimal_to_units(&prepared.amount).ok_or_else(unavailable)?;
    let source =
        pair_side_evidence(c, actor, &prepared.source, &prepared.currency, amount_units).await?;
    let target =
        pair_side_evidence(c, actor, &prepared.target, &prepared.currency, amount_units).await?;
    if source.net + target.net != 0 {
        return Err(unprocessable(
            "INTERCOMPANY_DOCUMENT_DIRECTIONS",
            "The two posted document accounts must have equal opposite signed amounts.",
        ));
    }
    let category = |side: &PairSideEvidence| {
        side.lines
            .first()
            .and_then(|line| line.get("category"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let categories = [category(&source), category(&target)];
    let balance = categories
        .iter()
        .all(|c| matches!(c.as_str(), "asset" | "liability"));
    let profit = categories.iter().all(|c| {
        matches!(
            c.as_str(),
            "revenue" | "expense" | "other_income" | "other_expense"
        )
    });
    if !balance && !profit {
        return Err(unprocessable(
            "INTERCOMPANY_DOCUMENT_CATEGORIES",
            "Pair balance-sheet balances or income and expense documents within the same statement.",
        ));
    }
    let source_json = format!(
        "{{\"input\":{},\"evidence\":{}}}",
        pair_input_json(prepared),
        evidence_json(&[source, target]),
    );
    let hash = sha256_hex(&source_json);
    Ok((source_json, hash))
}

struct CommitParams<'a, T> {
    actor: &'a IntercompanyCommandActor,
    kind: &'a str,
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    request_hash: &'a str,
    result: &'a T,
}

/// Commit one admitted owner write with its workflow receipt envelope
/// on the caller's unit. The stored result must be the envelope result
/// the TS transport verified.
async fn commit<T>(c: &mut PgConnection, params: CommitParams<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let CommitParams {
        actor,
        kind,
        values,
        key,
        now,
        operation,
        record_id,
        request_hash,
        result,
    } = params;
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
    let outcome = execute_command(kind, values, key.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.rows == 0 || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

fn group_entity_values(
    prepared: &PreparedGroupEntity,
    actor: &IntercompanyCommandActor,
    id: &str,
    now: i64,
) -> Vec<Value> {
    vec![
        json!(id),
        json!(actor.holding_id),
        json!(prepared.company_id),
        json!(prepared.reporting_name),
        json!(prepared.functional_currency),
        json!(actor.user_id),
        json!(now),
        json!(now),
    ]
}

fn intercompany_create_values(
    prepared: &PreparedIntercompanyCreate,
    actor: &IntercompanyCommandActor,
    id: &str,
    key: &CommandKey,
    amount_minor: i64,
    now: i64,
) -> Vec<Value> {
    let evidence = json!({
        "sourceJournalId": prepared.source_journal_id,
        "targetJournalId": prepared.target_journal_id,
    });
    vec![
        json!(id),
        json!(actor.holding_id),
        json!(actor.company_id),
        json!(prepared.target_company_id),
        json!(prepared.reference),
        json!(prepared.currency),
        json!(amount_minor),
        json!(prepared.source_journal_id),
        json!(prepared.target_journal_id),
        json!(actor.user_id),
        json!(now),
        json!(format!("intercompany-event-{}", key.as_str())),
        json!(id),
        json!(actor.holding_id),
        json!("created"),
        Value::Null,
        json!("unmatched"),
        json!(actor.user_id),
        json!(1),
        json!(CREATED_EVENT_REASON),
        json!(evidence.to_string()),
        json!(now),
    ]
}

struct IntercompanyDecideValues<'a> {
    rule: &'a TransitionRule,
    row_status: &'a str,
    decision: &'a PreparedIntercompanyDecision,
    actor: &'a IntercompanyCommandActor,
    id: &'a str,
    key: &'a CommandKey,
    version: i64,
    now: i64,
}

fn intercompany_decide_values(params: IntercompanyDecideValues<'_>) -> Vec<Value> {
    let IntercompanyDecideValues {
        rule,
        row_status,
        decision,
        actor,
        id,
        key,
        version,
        now,
    } = params;
    let evidence = json!({"previousVersion": decision.expected_version});
    vec![
        json!(rule.to),
        json!(id),
        json!(actor.holding_id),
        json!(format!("intercompany-event-{}", key.as_str())),
        json!(id),
        json!(actor.holding_id),
        json!(rule.event),
        json!(row_status),
        json!(rule.to),
        json!(actor.user_id),
        json!(version),
        json!(decision.reason),
        json!(evidence.to_string()),
        json!(now),
    ]
}

fn pair_create_values(
    prepared: &PreparedIntercompanyPair,
    actor: &IntercompanyCommandActor,
    id: &str,
    source_json: &str,
    hash: &str,
    amount_units: i128,
    now: i64,
) -> Vec<Value> {
    vec![
        json!(id),
        json!(actor.holding_id),
        json!(actor.company_id),
        json!(prepared.reference),
        json!(prepared.source.company_id),
        json!(prepared.source.journal_id),
        json!(prepared.source.account_id),
        json!(prepared.target.company_id),
        json!(prepared.target.journal_id),
        json!(prepared.target.account_id),
        json!(prepared.currency),
        json!(amount_units.to_string()),
        json!(source_json),
        json!(hash),
        json!(actor.user_id),
        json!(prepared.reason),
        json!(now),
        json!(now),
        json!(id),
        json!(prepared.source.journal_id),
        json!(prepared.source.account_id),
        json!(id),
        json!(prepared.target.journal_id),
        json!(prepared.target.account_id),
    ]
}

/// Retained intercompany status transition (`transition` in the TS
/// domain): expected from-status, target status, event and operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransitionRule {
    pub from: &'static str,
    pub to: &'static str,
    pub event: &'static str,
    pub operation: &'static str,
}

fn transition_rule(action: &str) -> Option<TransitionRule> {
    match action {
        "match" => Some(TransitionRule {
            from: "unmatched",
            to: "matched",
            event: "matched",
            operation: "finance.intercompany.match",
        }),
        "settle" => Some(TransitionRule {
            from: "matched",
            to: "settled",
            event: "settled",
            operation: "finance.intercompany.settle",
        }),
        "eliminate" => Some(TransitionRule {
            from: "settled",
            to: "eliminated",
            event: "eliminated",
            operation: "finance.intercompany.eliminate",
        }),
        _ => None,
    }
}

/// Create a Holding group entity on the caller's open serializable
/// transaction (lock the sources first with
/// [`lock_intercompany_command_sources`]). Retained order: purchase +
/// write permission + Holding scope, schema validation, replay, active
/// Company, no existing entity, then the create commit. The entity id
/// is `group-entity-{key}`, exactly like the TS command.
pub async fn create_group_entity(
    c: &mut PgConnection,
    actor: &IntercompanyCommandActor,
    facts: &IntercompanyCommandFacts,
    command: &CommandKey,
    input: &GroupEntityInput,
    now: i64,
) -> Result<GroupEntityCommandResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts, facts.has_write_permission, false)?;
    let prepared = validate_group_entity_input(input).map_err(Error::from)?;
    let id = format!("group-entity-{}", command.as_str());
    let request_hash = fingerprint(
        actor,
        GROUP_ENTITY_CREATE_OPERATION,
        &id,
        &group_entity_input_json(&prepared),
    );
    if let Some(raw) = replay(c, command, GROUP_ENTITY_CREATE_OPERATION, &request_hash).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    if !exists(
        c,
        RD_INTERCOMPANY_ACTIVE_COMPANY,
        &[Some(&prepared.company_id)],
    )
    .await?
    {
        return Err(unprocessable(
            "GROUP_COMPANY_REQUIRED",
            "Choose an active Company organization node in this Holding.",
        ));
    }
    if exists(
        c,
        RD_INTERCOMPANY_EXISTING_ENTITY,
        &[Some(&actor.holding_id), Some(&prepared.company_id)],
    )
    .await?
    {
        return Err(conflict(
            "GROUP_ENTITY_EXISTS",
            "This company is already registered as a Group Finance entity.",
        ));
    }
    let result = GroupEntityCommandResult {
        id: id.clone(),
        company_id: prepared.company_id.clone(),
        status: "active".to_owned(),
        version: 1,
    };
    commit(
        c,
        CommitParams {
            actor,
            kind: GROUP_ENTITY_KIND,
            values: group_entity_values(&prepared, actor, &id, now),
            key: command,
            now,
            operation: GROUP_ENTITY_CREATE_OPERATION,
            record_id: &id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Create an intercompany transaction draft (`unmatched`) on the
/// caller's open serializable transaction. Retained order: purchase +
/// write permission + Holding scope, schema validation, replay,
/// different target Company, both group entities, amount conversion
/// and positivity, posted-journal guards, journal pairing, then the
/// create + created-event commit. The transaction id is
/// `intercompany-{key}`, exactly like the TS command.
pub async fn create_intercompany(
    c: &mut PgConnection,
    actor: &IntercompanyCommandActor,
    facts: &IntercompanyCommandFacts,
    command: &CommandKey,
    input: &IntercompanyTransactionInput,
    now: i64,
) -> Result<IntercompanyCommandResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts, facts.has_write_permission, false)?;
    let prepared = validate_intercompany_create_input(input).map_err(Error::from)?;
    let id = format!("intercompany-{}", command.as_str());
    let request_hash = fingerprint(
        actor,
        INTERCOMPANY_CREATE_OPERATION,
        &id,
        &intercompany_create_input_json(&prepared),
    );
    if let Some(raw) = replay(c, command, INTERCOMPANY_CREATE_OPERATION, &request_hash).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    if prepared.target_company_id == actor.company_id {
        return Err(unprocessable(
            "INTERCOMPANY_SAME_COMPANY",
            "Choose a different target company.",
        ));
    }
    let entities = json_rows(
        c,
        RD_INTERCOMPANY_ENTITIES,
        &[
            Some(&actor.holding_id),
            Some(&actor.company_id),
            Some(&prepared.target_company_id),
        ],
    )
    .await?;
    if entities.len() != 2 {
        return Err(unprocessable(
            "GROUP_ENTITY_REQUIRED",
            "Both companies must have active Group Finance entities before recording an intercompany item.",
        ));
    }
    let amount_minor = decimal_to_minor(&prepared.amount)?;
    if amount_minor <= 0 {
        return Err(unprocessable(
            "INTERCOMPANY_AMOUNT_INVALID",
            "Intercompany amount must be greater than zero.",
        ));
    }
    for (journal_id, company_id) in [
        (
            prepared.source_journal_id.as_deref(),
            actor.company_id.as_str(),
        ),
        (
            prepared.target_journal_id.as_deref(),
            prepared.target_company_id.as_str(),
        ),
    ] {
        if let Some(journal_id) = journal_id
            && !exists(
                c,
                RD_INTERCOMPANY_JOURNAL,
                &[Some(journal_id), Some(company_id), Some(&prepared.currency)],
            )
            .await?
            {
                return Err(unprocessable(
                    "INTERCOMPANY_JOURNAL_INVALID",
                    "Source and target journals must be posted in the matching company and currency.",
                ));
            }
    }
    if prepared.source_journal_id.is_some() != prepared.target_journal_id.is_some() {
        return Err(unprocessable(
            "INTERCOMPANY_JOURNAL_PAIR_REQUIRED",
            "Provide both posted journals or neither journal.",
        ));
    }
    let result = IntercompanyCommandResult {
        id: id.clone(),
        status: "unmatched".to_owned(),
        version: 1,
        amount_minor: Some(amount_minor),
    };
    commit(
        c,
        CommitParams {
            actor,
            kind: INTERCOMPANY_CREATE_KIND,
            values: intercompany_create_values(&prepared, actor, &id, command, amount_minor, now),
            key: command,
            now,
            operation: INTERCOMPANY_CREATE_OPERATION,
            record_id: &id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

pub struct IntercompanyDecideParams<'a> {
    pub actor: &'a IntercompanyCommandActor,
    pub facts: &'a IntercompanyCommandFacts,
    pub command: &'a CommandKey,
    pub transaction_id: &'a str,
    pub action: &'a str,
    pub input: &'a IntercompanyDecisionInput,
    pub now: i64,
}

/// Decide an intercompany transaction (`match` / `settle` /
/// `eliminate`) on the caller's open serializable transaction.
/// Retained order: purchase + the rule permission + Holding scope,
/// schema validation, replay, Holding-scoped row, from-status and
/// version, previous-event independence, then the status + event
/// commit.
pub async fn decide_intercompany(
    c: &mut PgConnection,
    params: IntercompanyDecideParams<'_>,
) -> Result<IntercompanyCommandResult, Error> {
    let IntercompanyDecideParams {
        actor,
        facts,
        command,
        transaction_id,
        action,
        input,
        now,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let Some(rule) = transition_rule(action) else {
        return Err(invalid_decision());
    };
    let permission_ok = if action == "settle" {
        facts.has_pay_permission
    } else {
        facts.has_approve_permission
    };
    authorize(facts, permission_ok, false)?;
    let decision = validate_intercompany_decision_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(
        actor,
        rule.operation,
        transaction_id,
        &decision_input_json(&decision),
    );
    if let Some(raw) = replay(c, command, rule.operation, &request_hash).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(row) = read_transaction_row(c, transaction_id, actor, facts).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "INTERCOMPANY_NOT_FOUND",
            "Intercompany transaction not found in this Holding.",
        )
        .into());
    };
    if row.status != rule.from || row.version != decision.expected_version {
        return Err(conflict(
            "INTERCOMPANY_CHANGED",
            match rule.from {
                "unmatched" => {
                    "The intercompany item is no longer unmatched; reload before deciding."
                }
                "matched" => "The intercompany item is no longer matched; reload before deciding.",
                _ => "The intercompany item is no longer settled; reload before deciding.",
            },
        ));
    }
    let previous = json_row(c, RD_INTERCOMPANY_PREVIOUS_ACTOR, &[Some(transaction_id)]).await?;
    if previous
        .as_ref()
        .and_then(|row| row.get("actor_id"))
        .and_then(Value::as_str)
        .is_some_and(|previous_actor| previous_actor == actor.user_id)
    {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different authorized Finance colleague must perform this handoff.",
        ));
    }
    let version = decision.expected_version + 1;
    let result = IntercompanyCommandResult {
        id: transaction_id.to_owned(),
        status: rule.to.to_owned(),
        version,
        amount_minor: None,
    };
    commit(
        c,
        CommitParams {
            actor,
            kind: INTERCOMPANY_DECIDE_KIND,
            values: intercompany_decide_values(IntercompanyDecideValues {
                rule: &rule,
                row_status: &row.status,
                decision: &decision,
                actor,
                id: transaction_id,
                key: command,
                version,
                now,
            }),
            key: command,
            now,
            operation: rule.operation,
            record_id: transaction_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

/// Prepare an intercompany document pair draft on the caller's open
/// serializable transaction. Retained order: purchase + write
/// permission + Holding scope, schema validation, replay, the
/// `group_reporting` tool gate, then the pair-source evidence and the
/// pair + claims commit. The pair id is `intercompany-pair-{key}`,
/// exactly like the TS command.
pub async fn prepare_intercompany_pair(
    c: &mut PgConnection,
    actor: &IntercompanyCommandActor,
    facts: &IntercompanyCommandFacts,
    command: &CommandKey,
    input: &IntercompanyPairInput,
    now: i64,
) -> Result<IntercompanyPairCommandResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize(facts, facts.has_write_permission, true)?;
    let prepared = validate_pair_input(input).map_err(Error::from)?;
    let id = format!("intercompany-pair-{}", command.as_str());
    let request_hash = fingerprint(
        actor,
        PAIR_PREPARE_OPERATION,
        &id,
        &pair_input_json(&prepared),
    );
    if let Some(raw) = replay(c, command, PAIR_PREPARE_OPERATION, &request_hash).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_group_reporting_tool(c, &actor.company_id).await?;
    let (source_json, hash) = pair_source(c, actor, facts, &prepared).await?;
    let amount_units = decimal_to_units(&prepared.amount).ok_or_else(unavailable)?;
    let result = IntercompanyPairCommandResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
    };
    commit(
        c,
        CommitParams {
            actor,
            kind: PAIR_CREATE_KIND,
            values: pair_create_values(
                &prepared,
                actor,
                &id,
                &source_json,
                &hash,
                amount_units,
                now,
            ),
            key: command,
            now,
            operation: PAIR_PREPARE_OPERATION,
            record_id: &id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

pub struct IntercompanyPairDecideParams<'a> {
    pub actor: &'a IntercompanyCommandActor,
    pub facts: &'a IntercompanyCommandFacts,
    pub command: &'a CommandKey,
    pub pair_id: &'a str,
    pub action: &'a str,
    pub input: &'a IntercompanyDecisionInput,
    pub now: i64,
}

/// Decide an intercompany document pair (`confirm` / `reject` /
/// `reverse`) on the caller's open serializable transaction. Retained
/// order: purchase + approve permission + Holding scope, schema
/// validation, replay, scoped pair row, expected status and version,
/// independent reviewer, the confirm source re-verification, then the
/// decide commit (confirm keeps the claims; reject/reverse clear
/// them through the void kind).
pub async fn decide_intercompany_pair(
    c: &mut PgConnection,
    params: IntercompanyPairDecideParams<'_>,
) -> Result<IntercompanyPairCommandResult, Error> {
    let IntercompanyPairDecideParams {
        actor,
        facts,
        command,
        pair_id,
        action,
        input,
        now,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (expected_status, status, kind) = match action {
        "confirm" => ("draft", "confirmed", PAIR_CONFIRM_KIND),
        "reverse" => ("confirmed", "reversed", PAIR_VOID_KIND),
        "reject" => ("draft", "rejected", PAIR_VOID_KIND),
        _ => return Err(invalid_pair_decision()),
    };
    let operation = format!("finance.intercompany-pair.{action}");
    authorize(facts, facts.has_approve_permission, true)?;
    let decision = validate_pair_decision_input(input).map_err(Error::from)?;
    let request_hash = fingerprint(actor, &operation, pair_id, &decision_input_json(&decision));
    if let Some(raw) = replay(c, command, &operation, &request_hash).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(pair) = read_pair_row(c, pair_id, actor, facts).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "INTERCOMPANY_PAIR_NOT_FOUND",
            "Intercompany document pair was not found.",
        )
        .into());
    };
    if pair.status != expected_status || pair.version != decision.expected_version {
        return Err(conflict(
            "INTERCOMPANY_PAIR_CHANGED",
            "Refresh the paired document evidence before deciding.",
        ));
    }
    if same_person(actor, &pair.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must confirm or reverse this document pair.",
        ));
    }
    if action == "confirm" {
        let stored: Value = serde_json::from_str(&pair.source_json).map_err(|_| unavailable())?;
        let stored_input = stored.get("input").ok_or_else(unavailable)?.clone();
        let definition: IntercompanyPairInput =
            serde_json::from_value(stored_input).map_err(|_| unavailable())?;
        let prepared = validate_pair_input(&definition).map_err(|_| unavailable())?;
        let (_, hash) = pair_source(c, actor, facts, &prepared).await?;
        if hash != pair.source_hash {
            return Err(conflict(
                "INTERCOMPANY_PAIR_SOURCE_CHANGED",
                "A posted document or account changed. Reject and prepare again.",
            ));
        }
    }
    let result = IntercompanyPairCommandResult {
        id: pair_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
    };
    let mut values = vec![
        json!(status),
        json!(actor.user_id),
        json!(now),
        json!(pair_id),
    ];
    if action != "confirm" {
        values.push(json!(pair_id));
    }
    commit(
        c,
        CommitParams {
            actor,
            kind,
            values,
            key: command,
            now,
            operation: &operation,
            record_id: pair_id,
            request_hash: &request_hash,
            result: &result,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> IntercompanyCommandActor {
        IntercompanyCommandActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "accountant".to_owned(),
            authority: None,
            iam: None,
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
        }
    }

    fn granted() -> IntercompanyCommandFacts {
        IntercompanyCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            has_pay_permission: true,
            holding_scoped: true,
            purchased: true,
            enforcement_disabled: false,
            history_enforced: false,
            currency_scale: Some(2),
        }
    }

    fn code(error: &Error) -> (&str, Option<FailureKind>) {
        match error {
            Error::Business(error) => (&error.code, Some(error.kind)),
            Error::Persistence(error) => (error.code, None),
        }
    }

    fn valid_group_entity() -> GroupEntityInput {
        GroupEntityInput {
            company_id: " company-2 ".to_owned(),
            reporting_name: " Sister Company ".to_owned(),
            functional_currency: "thb".to_owned(),
        }
    }

    fn valid_create() -> IntercompanyTransactionInput {
        IntercompanyTransactionInput {
            target_company_id: "company-2".to_owned(),
            reference: " Loan 2026-01 ".to_owned(),
            currency: "thb".to_owned(),
            amount: "1250.50".to_owned(),
            source_journal_id: None,
            target_journal_id: None,
        }
    }

    fn valid_pair() -> IntercompanyPairInput {
        IntercompanyPairInput {
            reference: " Pair loan ".to_owned(),
            source: IntercompanyPairSideInput {
                company_id: "company-1".to_owned(),
                journal_id: "journal-1".to_owned(),
                account_id: "account-1".to_owned(),
            },
            target: IntercompanyPairSideInput {
                company_id: "company-2".to_owned(),
                journal_id: "journal-2".to_owned(),
                account_id: "account-2".to_owned(),
            },
            currency: "thb".to_owned(),
            amount: "10.00".to_owned(),
            reason: " Reciprocal loan entries ".to_owned(),
        }
    }

    #[test]
    fn group_entity_validation_mirrors_the_zod_schema() {
        let prepared = validate_group_entity_input(&valid_group_entity()).unwrap();
        assert_eq!(prepared.company_id, "company-2");
        assert_eq!(prepared.reporting_name, "Sister Company");
        assert_eq!(prepared.functional_currency, "THB");
        let reject = |mutate: &dyn Fn(&mut GroupEntityInput)| {
            let mut input = valid_group_entity();
            mutate(&mut input);
            let error = validate_group_entity_input(&input).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.message, "Group entity details are invalid.");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        };
        reject(&|input| input.company_id = "  ".to_owned());
        reject(&|input| input.company_id = "x".repeat(161));
        reject(&|input| input.reporting_name = "x".to_owned());
        reject(&|input| input.reporting_name = "x".repeat(161));
        reject(&|input| input.functional_currency = "TH".to_owned());
        reject(&|input| input.functional_currency = " THB1".to_owned());
        reject(&|input| input.functional_currency = "ÉÉ".to_owned());
    }

    #[test]
    fn create_validation_mirrors_the_zod_schema() {
        let prepared = validate_intercompany_create_input(&valid_create()).unwrap();
        assert_eq!(prepared.reference, "Loan 2026-01");
        assert_eq!(prepared.currency, "THB");
        let reject = |mutate: &dyn Fn(&mut IntercompanyTransactionInput)| {
            let mut input = valid_create();
            mutate(&mut input);
            let error = validate_intercompany_create_input(&input).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.message, "Invalid intercompany transaction.");
        };
        reject(&|input| input.target_company_id = String::new());
        reject(&|input| input.target_company_id = "x".repeat(161));
        reject(&|input| input.reference = "x".to_owned());
        reject(&|input| input.reference = "x".repeat(121));
        reject(&|input| input.currency = "TH".to_owned());
        reject(&|input| input.amount = "12.3456789".to_owned());
        reject(&|input| input.amount = "-1.00".to_owned());
        reject(&|input| input.amount = "1,000.00".to_owned());
        reject(&|input| input.source_journal_id = Some(String::new()));
        assert!(
            validate_intercompany_create_input(&IntercompanyTransactionInput {
                amount: "1.123456".to_owned(),
                ..valid_create()
            })
            .is_ok()
        );
    }

    #[test]
    fn decision_validation_mirrors_the_zod_schemas() {
        let ok = validate_intercompany_decision_input(&IntercompanyDecisionInput {
            expected_version: 2,
            reason: "  Matched both sides.  ".to_owned(),
        })
        .unwrap();
        assert_eq!(ok.reason, "Matched both sides.");
        let error = validate_intercompany_decision_input(&IntercompanyDecisionInput {
            expected_version: 0,
            reason: "Matched both sides.".to_owned(),
        })
        .unwrap_err();
        assert_eq!(error.message, "Intercompany decision evidence is required.");
        let error = validate_pair_decision_input(&IntercompanyDecisionInput {
            expected_version: 1,
            reason: "no".to_owned(),
        })
        .unwrap_err();
        assert_eq!(error.message, "Review the intercompany pair decision.");
    }

    #[test]
    fn pair_validation_mirrors_the_zod_schema() {
        let prepared = validate_pair_input(&valid_pair()).unwrap();
        assert_eq!(prepared.reference, "Pair loan");
        assert_eq!(prepared.currency, "THB");
        assert_eq!(prepared.reason, "Reciprocal loan entries");
        let reject = |mutate: &dyn Fn(&mut IntercompanyPairInput)| {
            let mut input = valid_pair();
            mutate(&mut input);
            let error = validate_pair_input(&input).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.message, "Review the intercompany pair details.");
        };
        reject(&|input| input.reference = "x".to_owned());
        reject(&|input| input.source.company_id = String::new());
        reject(&|input| input.target.account_id = String::new());
        reject(&|input| input.amount = "10.001".to_owned());
        reject(&|input| input.amount = "0.00".to_owned());
        reject(&|input| input.amount = "0".to_owned());
        reject(&|input| input.reason = "no".to_owned());
        reject(&|input| input.target.company_id = "company-1".to_owned());
    }

    #[test]
    fn money_conversions_match_the_ts_helpers() {
        assert_eq!(decimal_to_minor("1250.50").unwrap(), 125_050);
        assert_eq!(decimal_to_minor("1.200000").unwrap(), 120);
        assert_eq!(decimal_to_minor("7").unwrap(), 700);
        assert_eq!(
            code(&decimal_to_minor("1.234").unwrap_err()).0,
            "INVALID_MONEY"
        );
        assert_eq!(
            code(&decimal_to_minor("99999999999999999999").unwrap_err()).0,
            "MONEY_OVERFLOW"
        );
        assert_eq!(decimal_to_units("10.00"), Some(1000));
        assert_eq!(decimal_to_units("10"), Some(1000));
        assert_eq!(decimal_to_units("10.1"), Some(1010));
        assert_eq!(decimal_to_units("0.001"), None);
    }

    #[test]
    fn canonical_input_json_uses_ts_schema_order() {
        let group = validate_group_entity_input(&valid_group_entity()).unwrap();
        assert_eq!(
            group_entity_input_json(&group),
            r#"{"companyId":"company-2","reportingName":"Sister Company","functionalCurrency":"THB"}"#
        );
        let create = validate_intercompany_create_input(&valid_create()).unwrap();
        assert_eq!(
            intercompany_create_input_json(&create),
            r#"{"targetCompanyId":"company-2","reference":"Loan 2026-01","currency":"THB","amount":"1250.50"}"#
        );
        let with_journals = validate_intercompany_create_input(&IntercompanyTransactionInput {
            source_journal_id: Some("journal-1".to_owned()),
            target_journal_id: Some("journal-2".to_owned()),
            ..valid_create()
        })
        .unwrap();
        assert_eq!(
            intercompany_create_input_json(&with_journals),
            r#"{"targetCompanyId":"company-2","reference":"Loan 2026-01","currency":"THB","amount":"1250.50","sourceJournalId":"journal-1","targetJournalId":"journal-2"}"#
        );
        let pair = validate_pair_input(&valid_pair()).unwrap();
        assert_eq!(
            pair_input_json(&pair),
            r#"{"reference":"Pair loan","source":{"companyId":"company-1","journalId":"journal-1","accountId":"account-1"},"target":{"companyId":"company-2","journalId":"journal-2","accountId":"account-2"},"currency":"THB","amount":"10.00","reason":"Reciprocal loan entries"}"#
        );
        let decision = PreparedIntercompanyDecision {
            expected_version: 3,
            reason: "Reviewed and matched.".to_owned(),
        };
        assert_eq!(
            decision_input_json(&decision),
            r#"{"expectedVersion":3,"reason":"Reviewed and matched."}"#
        );
    }

    #[test]
    fn fingerprint_pins_the_ts_canonical_shape() {
        let input_json = r#"{"expectedVersion":1,"reason":"Matched."}"#;
        let expected = sha256_hex(&format!(
            "{{\"actor\":\"user-1\",\"assignment\":\"assignment-1\",\"role\":\"accountant\",\"company\":\"company-1\",\"branch\":null,\"department\":null,\"operation\":\"finance.intercompany.match\",\"recordId\":\"tx-1\",\"input\":{input_json}}}"
        ));
        assert_eq!(
            fingerprint(&actor(), "finance.intercompany.match", "tx-1", input_json),
            expected
        );
    }

    #[test]
    fn retained_errors_pin_codes_kinds_and_messages() {
        let cases: Vec<(Error, FailureKind, &str, &str)> = vec![
            (
                holding_required_pair(),
                FailureKind::Forbidden,
                "HOLDING_FINANCE_REQUIRED",
                "Intercompany pairing requires Holding Finance authority.",
            ),
            (
                holding_required_transaction(),
                FailureKind::Forbidden,
                "HOLDING_FINANCE_REQUIRED",
                "Intercompany finance requires a Holding-scoped Finance assignment.",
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
            (
                idempotency_conflict(),
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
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
        assert_eq!(code(&invalid_decision()).0, "VALIDATION_FAILED");
        assert_eq!(code(&invalid_pair_decision()).0, "VALIDATION_FAILED");
    }

    #[test]
    fn authorize_checks_purchase_then_permission_then_holding() {
        let none = IntercompanyCommandFacts::default();
        assert_eq!(
            code(&authorize(&none, false, false).unwrap_err()).0,
            "PACKAGE_REQUIRED"
        );
        let purchased_no_write = IntercompanyCommandFacts {
            purchased: true,
            ..Default::default()
        };
        assert_eq!(
            code(&authorize(&purchased_no_write, false, false).unwrap_err()).0,
            "PERMISSION_REQUIRED"
        );
        let write_company_scope = IntercompanyCommandFacts {
            has_write_permission: true,
            purchased: true,
            ..Default::default()
        };
        assert_eq!(
            code(&authorize(&write_company_scope, true, false).unwrap_err()).0,
            "HOLDING_FINANCE_REQUIRED"
        );
        assert!(authorize(&granted(), true, true).is_ok());
        let disabled = IntercompanyCommandFacts {
            enforcement_disabled: true,
            ..granted()
        };
        assert!(authorize(&disabled, true, false).is_ok());
        assert_eq!(
            code(&require_currency_scale(&IntercompanyCommandFacts::default()).unwrap_err()).0,
            "CURRENCY_SCALE_REQUIRED"
        );
        assert_eq!(
            code(
                &require_currency_scale(&IntercompanyCommandFacts {
                    currency_scale: Some(3),
                    ..IntercompanyCommandFacts::default()
                })
                .unwrap_err()
            )
            .0,
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED"
        );
        assert!(require_currency_scale(&granted()).is_ok());
    }

    #[test]
    fn commit_values_match_the_collab_binds() {
        let key = CommandKey::new("command-key-1").unwrap();
        let group = validate_group_entity_input(&valid_group_entity()).unwrap();
        let created_entity = group_entity_values(&group, &actor(), "group-entity-key-1", 42);
        assert_eq!(created_entity.len(), 8);
        assert_eq!(created_entity[2], json!("company-2"));
        assert_eq!(created_entity[4], json!("THB"));
        assert_eq!(created_entity[7], json!(42));

        let create = validate_intercompany_create_input(&IntercompanyTransactionInput {
            source_journal_id: Some("journal-1".to_owned()),
            target_journal_id: Some("journal-2".to_owned()),
            ..valid_create()
        })
        .unwrap();
        let created =
            intercompany_create_values(&create, &actor(), "intercompany-key-1", &key, 125_050, 42);
        assert_eq!(created.len(), 22);
        assert_eq!(created[6], json!(125_050));
        assert_eq!(created[11], json!("intercompany-event-command-key-1"));
        assert_eq!(created[14], json!("created"));
        assert_eq!(created[15], Value::Null);
        assert_eq!(
            created[20],
            json!(r#"{"sourceJournalId":"journal-1","targetJournalId":"journal-2"}"#)
        );

        let rule = transition_rule("settle").unwrap();
        let decision = PreparedIntercompanyDecision {
            expected_version: 2,
            reason: "Settled in cash.".to_owned(),
        };
        let decided = intercompany_decide_values(IntercompanyDecideValues {
            rule: &rule,
            row_status: "matched",
            decision: &decision,
            actor: &actor(),
            id: "tx-1",
            key: &key,
            version: 3,
            now: 43,
        });
        assert_eq!(decided.len(), 14);
        assert_eq!(decided[0], json!("settled"));
        assert_eq!(decided[6], json!("settled"));
        assert_eq!(decided[7], json!("matched"));
        assert_eq!(decided[12], json!(r#"{"previousVersion":2}"#));

        let pair = validate_pair_input(&valid_pair()).unwrap();
        let paired = pair_create_values(
            &pair,
            &actor(),
            "intercompany-pair-key-1",
            "{}",
            "hash",
            1000,
            44,
        );
        assert_eq!(paired.len(), 24);
        assert_eq!(paired[11], json!("1000"));
        assert_eq!(paired[18], json!("intercompany-pair-key-1"));
        assert_eq!(paired[22], json!("intercompany-pair-key-1"));
    }

    #[test]
    fn read_plans_resolve_with_registered_bind_counts() {
        let count = |kind: &str| read_statement(kind).unwrap().bind_count;
        assert_eq!(count(RD_INTERCOMPANY_ACTIVE_COMPANY), 1);
        assert_eq!(count(RD_INTERCOMPANY_EXISTING_ENTITY), 2);
        assert_eq!(count(RD_INTERCOMPANY_ENTITIES), 3);
        assert_eq!(count(RD_INTERCOMPANY_JOURNAL), 3);
        assert_eq!(count(RD_INTERCOMPANY_JOURNAL_POSTED), 3);
        assert_eq!(count(FINANCE_RD_INTERCOMPANY_PAIR_LINES), 3);
        assert_eq!(count(FINANCE_RD_INTERCOMPANY_POINT), 2);
        assert_eq!(count(FINANCE_RD_INTERCOMPANY_PAIR_POINT), 3);
        assert_eq!(count(FINANCE_RD_COMPANY_TOOL_ENABLED), 2);
        assert_eq!(count(RD_INTERCOMPANY_PREVIOUS_ACTOR), 1);
        assert_eq!(count(FINANCE_RD_GROUP_ENTITY_HOLDING_COMPANY), 2);
        for kind in [
            GROUP_ENTITY_KIND,
            INTERCOMPANY_CREATE_KIND,
            INTERCOMPANY_DECIDE_KIND,
            PAIR_CREATE_KIND,
            PAIR_CONFIRM_KIND,
            PAIR_VOID_KIND,
        ] {
            assert!(
                crate::domain::finance_owner_write::supported(kind),
                "{kind}"
            );
        }
        assert_eq!(
            read_statement(RD_INTERCOMPANY_ACTIVE_COMPANY).unwrap().sql,
            "SELECT id FROM organization_nodes WHERE id=? AND kind='company' AND status='active'"
        );
    }

    #[test]
    fn transition_rules_match_the_ts_domain() {
        assert_eq!(transition_rule("match").unwrap().from, "unmatched");
        assert_eq!(
            transition_rule("settle").unwrap().operation,
            "finance.intercompany.settle"
        );
        assert_eq!(transition_rule("eliminate").unwrap().to, "eliminated");
        assert!(transition_rule("confirm").is_none());
        let mut linked = actor();
        linked.person_user_ids = vec!["person-9".to_owned()];
        assert!(same_person(&linked, "person-9"));
        assert!(!same_person(&linked, "user-2"));
        assert!(actor_coherent(&linked));
    }

    #[test]
    fn results_roundtrip_the_receipt_shapes() {
        let entity = GroupEntityCommandResult {
            id: "group-entity-key-1".to_owned(),
            company_id: "company-2".to_owned(),
            status: "active".to_owned(),
            version: 1,
        };
        let parsed: GroupEntityCommandResult =
            serde_json::from_str(&serde_json::to_string(&entity).unwrap()).unwrap();
        assert_eq!(parsed, entity);
        let created = IntercompanyCommandResult {
            id: "intercompany-key-1".to_owned(),
            status: "unmatched".to_owned(),
            version: 1,
            amount_minor: Some(125_050),
        };
        assert_eq!(
            serde_json::to_string(&created).unwrap(),
            r#"{"id":"intercompany-key-1","status":"unmatched","version":1,"amountMinor":125050}"#
        );
        let decided = IntercompanyCommandResult {
            amount_minor: None,
            ..created.clone()
        };
        assert_eq!(
            serde_json::to_string(&decided).unwrap(),
            r#"{"id":"intercompany-key-1","status":"unmatched","version":1}"#
        );
        assert_eq!(authority_value(&actor())["companyId"], json!("company-1"));
    }
}
