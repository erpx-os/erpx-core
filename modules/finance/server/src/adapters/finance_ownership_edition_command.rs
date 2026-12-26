//! Native Finance ownership-edition commands (interest prepare
//! and decide).
//!
//! Owner successors of the retained TS chain
//! `application/finance-group-ownership.ts`
//! (`prepareOwnershipEdition` / `decideOwnershipEdition`) over
//! `adapters/finance-group-ownership.ts` for
//! `POST .../finance/ownership-editions` (201) and
//! `POST .../finance/ownership-editions/{id}/approve|reject`
//! (200). The reads execute the registered plans
//! `finance_rd_group_entities_pair`, `finance_rd_group_ownership_row`
//! and `finance_rd_group_ownership_source_overlap`
//! (`native_finance_read_sql.rs`) verbatim on the caller's
//! serializable unit; the tool gate reads
//! `finance_rd_company_tool_enabled`.
//!
//! Write shape: the TS commit steps bind single values of the
//! admitted kinds `ownership_interest_insert` /
//! `ownership_interest_retire` / `ownership_interest_decide`
//! (`adapters/finance_owner_write.rs` statement SQL). The insert
//! binds `JSON.stringify({input, evidence})` as `source_json`;
//! that value stays small here (two entity rows plus the parent
//! row), but every write executes with typed binds on the
//! caller's unit using the exact admitted statement SQL
//! (landed C5b shape), and the workflow receipt envelope is
//! committed through the admitted `finance_command_receipt` kind
//! with the retained TS `nativeFinanceCommit` values
//! `[operation, recordId, version, userId, now, command, receipt,
//! key]`. The parent retire and the decision update carry the
//! retained guard predicates (`finance_guard_group_ownership_draft_version`
//! condition rechecked) on the update itself. Record id is the
//! TS key-derived `ownership-{key}`. Replay reads
//! `command_receipts` first: prepare recomputes the retained
//! fingerprint (SHA-256 of the canonical actor/operation/record/
//! input JSON) with the stored record id, and decide binds the
//! target id, so a key replayed across the TS/Rust cutover fails
//! closed 409 unless the fingerprint projections match (the
//! authority/iam projections stay unset; lead probe decides).
//! Composition owns the session, the `finance.write` /
//! `finance.approve` permissions, the Holding-scope fact, the
//! `finance.advanced` (actor Company, new-work / settle-existing)
//! and per-source-Company `finance.accounting` history purchase
//! decisions and the serializable unit (see
//! [`FinanceOwnershipEditionCommandFacts`]); this module rechecks
//! the decided facts, the company tool gate and the retained
//! guard conditions through its row reads, and never mints
//! authority. The acquisition-edition arms of the same TS
//! application stay TS-owned (Batch D next slice); this module
//! ports only the two ownership operations above. No money-scale
//! gate applies: the ownership schema carries no currency or
//! amount.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::money::js_trim;
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. Carries no session proof.
#[derive(Clone, Debug)]
pub struct FinanceOwnershipEditionCommandActor {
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

/// Facts composition already proved: the `finance.write` /
/// `finance.approve` grants, the Holding-scope assignment fact and
/// the combined purchase decision (actor Company's
/// `finance.advanced` at the command purpose plus every source
/// Company's `finance.accounting` history; TS
/// `withFinancePurchasedCommand` wrappers). When package
/// enforcement is disabled the purchase fact is ignored, exactly
/// like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceOwnershipEditionCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub has_holding_scope: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Ownership prepare wire input (`ownershipEditionSchema`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnershipEditionInput {
    pub investor_company_id: String,
    pub investee_company_id: String,
    pub method: String,
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub ownership_bps: u64,
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub voting_bps: u64,
    pub control_assessment: String,
    pub effective_from: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_u64"
    )]
    pub parent_version: Option<u64>,
    pub reason: String,
}

/// Ownership decision wire input (`groupEvidenceDecisionSchema`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnershipEditionDecisionInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PreparedOwnershipEditionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DecidedOwnershipEditionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedOwnershipEdition {
    pub investor_company_id: String,
    pub investee_company_id: String,
    pub method: String,
    pub ownership_bps: i64,
    pub voting_bps: i64,
    pub control_assessment: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedOwnershipDecision {
    pub expected_version: i64,
    pub reason: String,
}

struct OwnershipRow {
    id: String,
    holding_id: String,
    parent_id: Option<String>,
    investor_entity_id: String,
    investee_entity_id: String,
    accounting_method: String,
    ownership_bps: i64,
    voting_bps: i64,
    control_assessment: String,
    effective_from: String,
    effective_to: Option<String>,
    status: String,
    version: i64,
    created_by: String,
    approved_by: Option<String>,
    created_at: i64,
    updated_at: i64,
    company_id: Option<String>,
    source_hash: Option<String>,
    source_json: Option<String>,
    reason: Option<String>,
}

struct EntityRow {
    id: String,
    holding_id: String,
    company_id: String,
    reporting_name: String,
    functional_currency: String,
    status: String,
    created_at: i64,
}

struct OwnershipSource {
    investor_entity_id: String,
    investee_entity_id: String,
    parent: Option<OwnershipRow>,
    hash: String,
    evidence_json: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_OWNERSHIP_EDITION_COMMAND_UNAVAILABLE",
        "The ownership edition command is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn rule(status: u16, code: &'static str, message: &'static str) -> Error {
    let kind = match status {
        404 => FailureKind::NotFound,
        409 => FailureKind::Conflict,
        422 => FailureKind::InvalidInput,
        _ => FailureKind::Unavailable,
    };
    BusinessError::new(kind, code, message).into()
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

fn tool_disabled() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FINANCE_TOOL_DISABLED",
        "Enable this Company tool in Finance setup before preparing new work.",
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

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(day_number: i64) -> (i64, u32, u32) {
    let shifted = day_number + 719_468;
    let era = if shifted >= 0 { shifted } else { shifted - 146_096 } / 146_097;
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn date_days(value: &str) -> Option<i64> {
    let year: i64 = value.get(0..4)?.parse().ok()?;
    let month: u32 = value.get(5..7)?.parse().ok()?;
    let day: u32 = value.get(8..10)?.parse().ok()?;
    Some(days_from_civil(year, month, day))
}

fn iso(day_number: i64) -> String {
    let (year, month, day) = civil_from_days(day_number);
    format!("{year:04}-{month:02}-{day:02}")
}

fn trimmed_in_range(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = js_trim(value);
    (min..=max)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn fingerprint(
    actor: &FinanceOwnershipEditionCommandActor,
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

fn authority_value(actor: &FinanceOwnershipEditionCommandActor) -> Value {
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

fn same_person(actor: &FinanceOwnershipEditionCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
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

async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceOwnershipEditionCommandActor,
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

async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceOwnershipEditionCommandActor,
    command: &CommandKey,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, record_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

struct ReceiptCommit<'a, T> {
    actor: &'a FinanceOwnershipEditionCommandActor,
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
    let plan = super::native_finance_read_sql::read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

async fn read_exists(
    c: &mut PgConnection,
    sql: String,
    binds: Vec<&str>,
) -> Result<bool, Error> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind);
    }
    let row = query.fetch_optional(&mut *c).await?;
    Ok(row.is_some())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_ref()
        .map_or_else(|| "null".to_owned(), |text| json_string(text))
}


fn validation_failed() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the ownership edition details.",
    )
}

fn holding_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "HOLDING_FINANCE_REQUIRED",
        "Group ownership evidence requires Holding Finance authority.",
    )
    .into()
}

fn authorize_purchase(facts: &FinanceOwnershipEditionCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceOwnershipEditionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    if !facts.has_holding_scope {
        return Err(holding_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceOwnershipEditionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    if !facts.has_holding_scope {
        return Err(holding_required());
    }
    Ok(())
}

fn actor_coherent(actor: &FinanceOwnershipEditionCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.holding_id.is_empty()
        && actor.holding_id.encode_utf16().count() <= 200
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

/// Mirror `ownershipEditionSchema` plus its `superRefine`: ids are
/// length-checked verbatim (Zod `min(1)` does not trim them),
/// `controlAssessment` / `reason` are the trimmed 3..2000 `reason`
/// schema, bps are ints in 0..=10000, dates are calendar dates,
/// the parent pair is retained together, investor and investee
/// differ, the effective end does not precede its start, and an
/// equity-method interest needs a positive ownership percentage.
pub fn validate_edition_input(
    input: &OwnershipEditionInput,
) -> Result<PreparedOwnershipEdition, BusinessError> {
    let fail = validation_failed;
    if utf16_len(&input.investor_company_id) < 1
        || utf16_len(&input.investee_company_id) < 1
        || input.investor_company_id == input.investee_company_id
        || !matches!(
            input.method.as_str(),
            "subsidiary" | "equity" | "cost" | "excluded"
        )
    {
        return Err(fail());
    }
    let ownership_bps = i64::try_from(input.ownership_bps)
        .ok()
        .filter(|bps| (0..=10_000).contains(bps))
        .ok_or_else(fail)?;
    let voting_bps = i64::try_from(input.voting_bps)
        .ok()
        .filter(|bps| (0..=10_000).contains(bps))
        .ok_or_else(fail)?;
    if input.method == "equity" && ownership_bps == 0 {
        return Err(fail());
    }
    let control_assessment =
        trimmed_in_range(&input.control_assessment, 3, 2000).ok_or_else(fail)?;
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    if !valid_date(&input.effective_from) {
        return Err(fail());
    }
    if let Some(effective_to) = &input.effective_to
        && (!valid_date(effective_to) || effective_to.as_str() < input.effective_from.as_str()) {
            return Err(fail());
        }
    if input.parent_id.is_some() != input.parent_version.is_some() {
        return Err(fail());
    }
    if let Some(parent_id) = &input.parent_id
        && utf16_len(parent_id) < 1 {
            return Err(fail());
        }
    let parent_version = match input.parent_version {
        Some(version) => Some(
            i64::try_from(version)
                .ok()
                .filter(|version| *version >= 1)
                .ok_or_else(fail)?,
        ),
        None => None,
    };
    Ok(PreparedOwnershipEdition {
        investor_company_id: input.investor_company_id.clone(),
        investee_company_id: input.investee_company_id.clone(),
        method: input.method.clone(),
        ownership_bps,
        voting_bps,
        control_assessment,
        effective_from: input.effective_from.clone(),
        effective_to: input.effective_to.clone(),
        parent_id: input.parent_id.clone(),
        parent_version,
        reason,
    })
}

/// Mirror `groupEvidenceDecisionSchema`: a positive expected
/// version and the trimmed 3..2000 reason.
pub fn validate_decision_input(
    input: &OwnershipEditionDecisionInput,
) -> Result<PreparedOwnershipDecision, BusinessError> {
    let fail = || {
        BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the ownership edition decision.",
        )
    };
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    let expected_version = i64::try_from(input.expected_version)
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(fail)?;
    Ok(PreparedOwnershipDecision {
        expected_version,
        reason,
    })
}

/// Canonical input JSON in the TS schema key order (the parsed
/// Zod object `JSON.stringify` order): optionals appear only
/// when present.
fn edition_input_json(prepared: &PreparedOwnershipEdition) -> String {
    let mut out = format!(
        "{{\"investorCompanyId\":{},\"investeeCompanyId\":{},\"method\":{},\"ownershipBps\":{},\"votingBps\":{},\"controlAssessment\":{},\"effectiveFrom\":{}",
        json_string(&prepared.investor_company_id),
        json_string(&prepared.investee_company_id),
        json_string(&prepared.method),
        prepared.ownership_bps,
        prepared.voting_bps,
        json_string(&prepared.control_assessment),
        json_string(&prepared.effective_from),
    );
    if let Some(effective_to) = &prepared.effective_to {
        out.push_str(&format!(",\"effectiveTo\":{}", json_string(effective_to)));
    }
    if let (Some(parent_id), Some(parent_version)) = (&prepared.parent_id, prepared.parent_version) {
        out.push_str(&format!(
            ",\"parentId\":{},\"parentVersion\":{}",
            json_string(parent_id),
            parent_version,
        ));
    }
    out.push_str(&format!(",\"reason\":{}}}", json_string(&prepared.reason)));
    out
}

fn decision_input_json(decision: &PreparedOwnershipDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
    )
}

/// Snapshot lock for the tables the commands read and write:
/// the ownership interests, the group entities they reference
/// and the company tools. Shared mode matches the sibling owner
/// commands; the serializable unit retires the TS guard races.
pub async fn lock_finance_ownership_edition_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_ownership_interests,finance_group_entities,finance_company_tools IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

async fn require_tool(c: &mut PgConnection, company: &str) -> Result<(), Error> {
    let sql = plan_sql("finance_rd_company_tool_enabled", 2).await?;
    let enabled = read_exists(c, sql, vec![company, "group_reporting"]).await?;
    if !enabled {
        return Err(tool_disabled());
    }
    Ok(())
}

fn evidence_not_found() -> Error {
    rule(
        404,
        "GROUP_EVIDENCE_NOT_FOUND",
        "Owned group evidence was not found in this Company.",
    )
}

/// Read one ownership row through the plain registered plan
/// (`finance_rd_group_ownership_row`). The TS adapter selects
/// the enforced twin plan when package enforcement is on; the
/// composition purchase inspection on both entity Companies
/// already ran before this read, so the plain read keeps the
/// draft row visible and the purchase facts gate the command
/// (lead probe P6 decides the enforced-visibility parity).
async fn get_ownership(
    c: &mut PgConnection,
    actor: &FinanceOwnershipEditionCommandActor,
    id: &str,
) -> Result<OwnershipRow, Error> {
    let sql = plan_sql("finance_rd_group_ownership_row", 3).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&actor.holding_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(evidence_not_found)?;
    Ok(OwnershipRow {
        id: row.try_get("id")?,
        holding_id: row.try_get("holding_id")?,
        parent_id: row.try_get("parent_id")?,
        investor_entity_id: row.try_get("investor_entity_id")?,
        investee_entity_id: row.try_get("investee_entity_id")?,
        accounting_method: row.try_get("accounting_method")?,
        ownership_bps: row.try_get("ownership_bps")?,
        voting_bps: row.try_get("voting_bps")?,
        control_assessment: row.try_get("control_assessment")?,
        effective_from: row.try_get("effective_from")?,
        effective_to: row.try_get("effective_to")?,
        status: row.try_get("status")?,
        version: row.try_get("version")?,
        created_by: row.try_get("created_by")?,
        approved_by: row.try_get("approved_by")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        company_id: row.try_get("company_id")?,
        source_hash: row.try_get("source_hash")?,
        source_json: row.try_get("source_json")?,
        reason: row.try_get("reason")?,
    })
}

fn entity_evidence_json(entity: &EntityRow) -> String {
    format!(
        "{{\"id\":{},\"holding_id\":{},\"company_id\":{},\"reporting_name\":{},\"functional_currency\":{},\"status\":{},\"created_at\":{}}}",
        json_string(&entity.id),
        json_string(&entity.holding_id),
        json_string(&entity.company_id),
        json_string(&entity.reporting_name),
        json_string(&entity.functional_currency),
        json_string(&entity.status),
        entity.created_at,
    )
}

fn optional_json(value: &Option<String>) -> String {
    value
        .as_ref()
        .map_or_else(|| "null".to_owned(), |text| json_string(text))
}

fn parent_evidence_json(row: &OwnershipRow) -> String {
    format!(
        "{{\"id\":{},\"holding_id\":{},\"investor_entity_id\":{},\"investee_entity_id\":{},\"accounting_method\":{},\"ownership_bps\":{},\"voting_bps\":{},\"control_assessment\":{},\"effective_from\":{},\"effective_to\":{},\"status\":{},\"version\":{},\"created_by\":{},\"approved_by\":{},\"created_at\":{},\"updated_at\":{},\"company_id\":{},\"parent_id\":{},\"source_hash\":{},\"source_json\":{},\"reason\":{}}}",
        json_string(&row.id),
        json_string(&row.holding_id),
        json_string(&row.investor_entity_id),
        json_string(&row.investee_entity_id),
        json_string(&row.accounting_method),
        row.ownership_bps,
        row.voting_bps,
        json_string(&row.control_assessment),
        json_string(&row.effective_from),
        optional_json(&row.effective_to),
        json_string(&row.status),
        row.version,
        json_string(&row.created_by),
        optional_json(&row.approved_by),
        row.created_at,
        row.updated_at,
        optional_json(&row.company_id),
        optional_json(&row.parent_id),
        optional_json(&row.source_hash),
        optional_json(&row.source_json),
        optional_json(&row.reason),
    )
}

/// TS `ownershipSource`: both active Companies registered, the
/// retained parent (when revising) still the current approved
/// interest for the same entities with a later effective start,
/// and no overlapping approved interest. The evidence/hash
/// projection is the draft's typed mirror of the TS
/// `JSON.stringify({input, evidence})` over PG rows (lead probe
/// P4 decides cross-cutover hash parity; SQL column order for
/// both tables is the migration order).
async fn ownership_source(
    c: &mut PgConnection,
    actor: &FinanceOwnershipEditionCommandActor,
    prepared: &PreparedOwnershipEdition,
) -> Result<OwnershipSource, Error> {
    let sql = plan_sql("finance_rd_group_entities_pair", 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&actor.holding_id)
        .bind(&prepared.investor_company_id)
        .bind(&prepared.investee_company_id)
        .fetch_all(&mut *c)
        .await?;
    let entities: Vec<EntityRow> = rows
        .iter()
        .map(|row| {
            Ok(EntityRow {
                id: row.try_get("id")?,
                holding_id: row.try_get("holding_id")?,
                company_id: row.try_get("company_id")?,
                reporting_name: row.try_get("reporting_name")?,
                functional_currency: row.try_get("functional_currency")?,
                status: row.try_get("status")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    if entities.len() != 2 {
        return Err(invalid(
            "GROUP_ENTITY_REQUIRED",
            "Register both active Companies before preparing ownership evidence.",
        ));
    }
    let investor = entities
        .iter()
        .find(|entity| entity.company_id == prepared.investor_company_id)
        .ok_or_else(|| {
            invalid(
                "GROUP_ENTITY_REQUIRED",
                "Register both active Companies before preparing ownership evidence.",
            )
        })?;
    let investee = entities
        .iter()
        .find(|entity| entity.company_id == prepared.investee_company_id)
        .ok_or_else(|| {
            invalid(
                "GROUP_ENTITY_REQUIRED",
                "Register both active Companies before preparing ownership evidence.",
            )
        })?;
    let parent = match &prepared.parent_id {
        Some(parent_id) => {
            let row = get_ownership(c, actor, parent_id).await?;
            let changed = row.status != "approved"
                || Some(row.version) != prepared.parent_version
                || row.investor_entity_id != investor.id
                || row.investee_entity_id != investee.id
                || row.effective_from.as_str() >= prepared.effective_from.as_str()
                || row
                    .effective_to
                    .as_ref()
                    .is_some_and(|end| end.as_str() < prepared.effective_from.as_str());
            if changed {
                return Err(conflict(
                    "OWNERSHIP_PARENT_CHANGED",
                    "Revise the current approved interest with the same entities and a later effective start.",
                ));
            }
            Some(row)
        }
        None => None,
    };
    let sql = plan_sql("finance_rd_group_ownership_source_overlap", 6).await?;
    let parent_id = parent.as_ref().map_or("", |row| row.id.as_str());
    let effective_to = prepared.effective_to.as_deref().unwrap_or("9999-12-31");
    let overlap = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&actor.holding_id)
        .bind(&investor.id)
        .bind(&investee.id)
        .bind(parent_id)
        .bind(effective_to)
        .bind(&prepared.effective_from)
        .fetch_optional(&mut *c)
        .await?;
    if overlap.is_some() {
        return Err(conflict(
            "OWNERSHIP_EFFECTIVE_OVERLAP",
            "An approved interest already covers this date range. Prepare a dated revision.",
        ));
    }
    let entities_json: Vec<String> = entities.iter().map(entity_evidence_json).collect();
    let evidence_json = format!(
        "{{\"entities\":[{}],\"parent\":{}}}",
        entities_json.join(","),
        parent
            .as_ref()
            .map_or_else(|| "null".to_owned(), parent_evidence_json),
    );
    let input_json = edition_input_json(prepared);
    let hash = sha256_hex(&format!(
        "{{\"input\":{input_json},\"evidence\":{evidence_json}}}"
    ));
    Ok(OwnershipSource {
        investor_entity_id: investor.id.clone(),
        investee_entity_id: investee.id.clone(),
        parent,
        hash,
        evidence_json,
    })
}

pub async fn prepare_ownership_edition(
    c: &mut PgConnection,
    actor: &FinanceOwnershipEditionCommandActor,
    facts: &FinanceOwnershipEditionCommandFacts,
    command: &CommandKey,
    input: &OwnershipEditionInput,
    now: i64,
) -> Result<PreparedOwnershipEditionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_edition_input(input).map_err(Error::from)?;
    let operation = "finance.ownership.prepare";
    let id = format!("ownership-{}", command.as_str());
    let input_json = edition_input_json(&prepared);
    if let Some(raw) = replay_stored(c, actor, command, operation, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let source = ownership_source(c, actor, &prepared).await?;
    let source_json = format!(
        "{{\"input\":{input_json},\"evidence\":{}}}",
        source.evidence_json
    );
    // Exact admitted statement SQL (`ownership_interest_insert`,
    // 18 binds), renumbered, with typed binds.
    sqlx::query(
        "INSERT INTO finance_ownership_interests(id,holding_id,company_id,parent_id,investor_entity_id,investee_entity_id,accounting_method,ownership_bps,voting_bps,control_assessment,effective_from,effective_to,created_by,created_at,updated_at,source_hash,source_json,reason) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)",
    )
    .bind(&id)
    .bind(&actor.holding_id)
    .bind(&actor.company_id)
    .bind(prepared.parent_id.as_deref())
    .bind(&source.investor_entity_id)
    .bind(&source.investee_entity_id)
    .bind(&prepared.method)
    .bind(prepared.ownership_bps)
    .bind(prepared.voting_bps)
    .bind(&prepared.control_assessment)
    .bind(&prepared.effective_from)
    .bind(prepared.effective_to.as_deref())
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .bind(&source.hash)
    .bind(&source_json)
    .bind(&prepared.reason)
    .execute(&mut *c)
    .await?;
    let result = PreparedOwnershipEditionResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
    };
    let request_hash = fingerprint(actor, operation, &id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation,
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

fn stored_edition(source_json: &str) -> Result<PreparedOwnershipEdition, Error> {
    let value: Value = serde_json::from_str(source_json).map_err(|_| unavailable())?;
    let input = value.get("input").ok_or_else(unavailable)?;
    let wire: OwnershipEditionInput =
        serde_json::from_value(input.clone()).map_err(|_| unavailable())?;
    validate_edition_input(&wire).map_err(|_| unavailable())
}

pub struct OwnershipEditionDecisionRequest<'a> {
    pub actor: &'a FinanceOwnershipEditionCommandActor,
    pub facts: &'a FinanceOwnershipEditionCommandFacts,
    pub command: &'a CommandKey,
    pub ownership_id: &'a str,
    pub action: &'a str,
    pub input: &'a OwnershipEditionDecisionInput,
    pub now: i64,
}

pub async fn decide_ownership_edition(
    c: &mut PgConnection,
    req: OwnershipEditionDecisionRequest<'_>,
) -> Result<DecidedOwnershipEditionResult, Error> {
    let OwnershipEditionDecisionRequest {
        actor,
        facts,
        command,
        ownership_id,
        action,
        input,
        now,
    } = req;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "approve" => ("approved", "finance.ownership.approve"),
        "reject" => ("rejected", "finance.ownership.reject"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the ownership edition decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, operation, ownership_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let row = get_ownership(c, actor, ownership_id).await?;
    if row.status != "draft"
        || row.version != decision.expected_version
        || row.source_json.is_none()
    {
        return Err(conflict(
            "OWNERSHIP_CHANGED",
            "Review the current owned ownership draft.",
        ));
    }
    if same_person(actor, &row.created_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must review ownership evidence.",
        ));
    }
    let definition = stored_edition(row.source_json.as_deref().unwrap_or_default())?;
    let mut source: Option<OwnershipSource> = None;
    if action == "approve" {
        let recomputed = ownership_source(c, actor, &definition).await?;
        if Some(recomputed.hash.as_str()) != row.source_hash.as_deref() {
            return Err(conflict(
                "OWNERSHIP_SOURCE_CHANGED",
                "Entity or earlier ownership evidence changed. Reject and prepare again.",
            ));
        }
        source = Some(recomputed);
    }
    if let Some(parent) = source.as_ref().and_then(|source| source.parent.as_ref()) {
        let start_days = date_days(&definition.effective_from).ok_or_else(unavailable)?;
        let end = iso(start_days - 1);
        // Exact admitted statement SQL (`ownership_interest_retire`),
        // renumbered; the version predicate is the retained
        // parent condition, mapped to the parent-changed code.
        let retired = sqlx::query(
            "UPDATE finance_ownership_interests SET status='retired',effective_to=$1,version=version+1,updated_at=$2 WHERE id=$3 AND version=$4",
        )
        .bind(&end)
        .bind(now)
        .bind(&parent.id)
        .bind(parent.version)
        .execute(&mut *c)
        .await?;
        if retired.rows_affected() != 1 {
            return Err(conflict(
                "OWNERSHIP_PARENT_CHANGED",
                "Revise the current approved interest with the same entities and a later effective start.",
            ));
        }
    }
    // Retained draft guard condition
    // (`finance_guard_group_ownership_draft_version`: draft at
    // the expected version in this holding/company), rechecked
    // from the row read above on this unit and predicated on
    // the decision update itself (exact admitted statement SQL
    // `ownership_interest_decide`, renumbered, plus the guard
    // predicates).
    let updated = sqlx::query(
        "UPDATE finance_ownership_interests SET status=$1,approved_by=$2,version=version+1,updated_at=$3 WHERE id=$4 AND holding_id=$5 AND company_id=$6 AND status='draft' AND version=$7",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(now)
    .bind(ownership_id)
    .bind(&actor.holding_id)
    .bind(&actor.company_id)
    .bind(decision.expected_version)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(conflict(
            "OWNERSHIP_CHANGED",
            "Review the current owned ownership draft.",
        ));
    }
    let result = DecidedOwnershipEditionResult {
        id: ownership_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
    };
    let hash = fingerprint(actor, operation, ownership_id, &input_json);
    commit_receipt(
        c,
        ReceiptCommit {
            actor,
            operation,
            record_id: ownership_id,
            version: decision.expected_version + 1,
            request_hash: &hash,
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

    fn error_code(error: &Error) -> &str {
        match error {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(_) => "PERSISTENCE",
        }
    }

    fn edition() -> OwnershipEditionInput {
        serde_json::from_value(json!({
            "investorCompanyId": "investor-company",
            "investeeCompanyId": "investee-company",
            "method": "subsidiary",
            "ownershipBps": 6000,
            "votingBps": 6000,
            "controlAssessment": "Majority voting control retained",
            "effectiveFrom": "2026-01-01",
            "reason": "Register the controlling interest"
        }))
        .expect("wire edition parses")
    }

    fn facts() -> FinanceOwnershipEditionCommandFacts {
        FinanceOwnershipEditionCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            has_holding_scope: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    #[test]
    fn validate_mirrors_ownership_schema() {
        let prepared = validate_edition_input(&edition()).expect("edition validates");
        assert_eq!(prepared.ownership_bps, 6000);
        assert_eq!(prepared.parent_id, None);
        let mut same = edition();
        same.investee_company_id = same.investor_company_id.clone();
        assert_eq!(validate_edition_input(&same).unwrap_err().code, "VALIDATION_FAILED");
        let mut half_parent = edition();
        half_parent.parent_id = Some("ownership-parent".to_owned());
        assert_eq!(
            validate_edition_input(&half_parent).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut inverted = edition();
        inverted.effective_to = Some("2025-01-01".to_owned());
        assert_eq!(
            validate_edition_input(&inverted).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut equity_zero = edition();
        equity_zero.method = "equity".to_owned();
        equity_zero.ownership_bps = 0;
        assert_eq!(
            validate_edition_input(&equity_zero).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut trimmed = edition();
        trimmed.reason = "  Register the controlling interest  ".to_owned();
        assert_eq!(
            validate_edition_input(&trimmed).expect("trimmed reason").reason,
            "Register the controlling interest"
        );
    }

    #[test]
    fn input_json_keeps_schema_key_order() {
        let mut wire = edition();
        wire.effective_to = Some("2026-12-31".to_owned());
        wire.parent_id = Some("ownership-parent".to_owned());
        wire.parent_version = Some(2);
        let prepared = validate_edition_input(&wire).expect("edition validates");
        assert_eq!(
            edition_input_json(&prepared),
            "{\"investorCompanyId\":\"investor-company\",\"investeeCompanyId\":\"investee-company\",\"method\":\"subsidiary\",\"ownershipBps\":6000,\"votingBps\":6000,\"controlAssessment\":\"Majority voting control retained\",\"effectiveFrom\":\"2026-01-01\",\"effectiveTo\":\"2026-12-31\",\"parentId\":\"ownership-parent\",\"parentVersion\":2,\"reason\":\"Register the controlling interest\"}"
        );
    }

    #[test]
    fn authorize_checks_purchase_then_permission_then_holding_scope() {
        let denied = FinanceOwnershipEditionCommandFacts {
            has_write_permission: false,
            has_approve_permission: false,
            has_holding_scope: false,
            purchased: false,
            enforcement_disabled: false,
        };
        assert_eq!(error_code(&authorize_write(&denied).unwrap_err()), "PACKAGE_REQUIRED");
        let unscoped = FinanceOwnershipEditionCommandFacts {
            has_write_permission: true,
            purchased: true,
            ..denied
        };
        assert_eq!(
            error_code(&authorize_write(&unscoped).unwrap_err()),
            "HOLDING_FINANCE_REQUIRED"
        );
        assert!(authorize_write(&facts()).is_ok());
        assert!(authorize_decide(&facts()).is_ok());
    }

    #[test]
    fn retire_end_is_day_before_effective_start() {
        let start = date_days("2026-03-01").expect("valid date");
        assert_eq!(iso(start - 1), "2026-02-28");
        let leap = date_days("2028-03-01").expect("valid date");
        assert_eq!(iso(leap - 1), "2028-02-29");
    }
}
