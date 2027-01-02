//! Native Finance acquisition-edition commands (prepare and
//! decide).
//!
//! Owner successors of the retained TS chain
//! `application/finance-group-ownership.ts`
//! (`prepareAcquisitionEdition` / `decideAcquisitionEdition`) over
//! `adapters/finance-group-ownership.ts` for
//! `POST .../finance/acquisition-editions` (201) and
//! `POST .../finance/acquisition-editions/{id}/approve|reject`
//! (200). The reads execute the registered plans
//! `finance_rd_group_ownership_row`,
//! `finance_rd_group_acquisition_row`,
//! `finance_rd_acquisition_source_effect` and
//! `finance_rd_group_calc_run_prepared`
//! (`native_finance_read_sql.rs`) verbatim on the caller's
//! serializable unit; the tool gate reads
//! `finance_rd_company_tool_enabled` and the money-scale gate
//! reuses the landed `company_currency_scales` +
//! `money_snapshot_scale` resolution (book-rule precedent).
//!
//! Write shape: the TS commit steps bind single values of the
//! admitted kinds `group_calc_run_insert` /
//! `group_calc_event_prepare` / `acquisition_insert` /
//! `acquisition_supersede` / `acquisition_decide` /
//! `group_calc_run_decide` / `group_calc_event_decide`
//! (`adapters/finance_owner_write.rs` statement SQL). Every write
//! executes with typed binds on the caller's unit using the exact
//! admitted statement SQL (landed C5b shape), and the workflow
//! receipt envelope is committed through the admitted
//! `finance_command_receipt` kind with the retained TS
//! `nativeFinanceCommandCommit` values `[operation, recordId,
//! version, userId, now, command, receipt, key]`. The parent
//! supersede and the decision update carry the retained guard
//! predicates (`finance_guard_acquisition_approved_version` /
//! `finance_guard_acquisition_draft_version` conditions
//! rechecked) on the update itself. Record id is the TS
//! key-derived `acquisition-{key}`, calculation run id
//! `acquisition-calc-{key}`. Replay reads `command_receipts`
//! first: prepare recomputes the retained fingerprint (SHA-256
//! of the canonical actor/operation/record/input JSON) with the
//! stored record id, and decide binds the target id, so a key
//! replayed across the TS/Rust cutover fails closed 409 unless
//! the fingerprint projections match (the authority/iam
//! projections stay unset; lead probe decides). Composition
//! owns the session, the `finance.write` / `finance.approve`
//! permissions, the Holding-scope fact, the `finance.advanced`
//! (actor Company, new-work / settle-existing) and
//! per-source-Company `finance.accounting` history purchase
//! decisions and the serializable unit (see
//! [`FinanceAcquisitionEditionCommandFacts`]); this module
//! rechecks the decided facts, the company tool gate, the money
//! scale and the retained guard conditions through its row
//! reads, and never mints authority. The ownership-edition arms
//! of the same TS application stay TS-owned (r70k01 draft, not
//! landed); this module ports only the two acquisition
//! operations above and consumes approved ownership interests
//! as retained data. The consolidation result reimplements the
//! retained TS `calculateFinance("consolidation", ..., 2)` for
//! the acquisition input shape (zero subsidiary/associate
//! terms), in i128 minor units (TS BigInt is unbounded; the
//! BIGINT minor columns bound the durable range, overflow past
//! i64 fails closed unavailable).
use super::company_money_read::company_currency_scales;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use super::money_snapshot::money_snapshot_scale;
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
pub struct FinanceAcquisitionEditionCommandActor {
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
pub struct FinanceAcquisitionEditionCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub has_holding_scope: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Acquisition prepare wire input (`acquisitionEditionSchema`).
/// Schema order is load-bearing for the canonical input JSON:
/// parent pair first, then the ownership interest, date,
/// currency and money fields (three with Zod `"0"` defaults),
/// the NCI measurement, CGU reference and reason.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AcquisitionEditionInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_optional_safe_u64"
    )]
    pub parent_version: Option<u64>,
    pub ownership_id: String,
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub ownership_version: u64,
    pub acquisition_date: String,
    pub currency: String,
    pub consideration: String,
    #[serde(default = "default_money_zero")]
    pub previous_interest: String,
    pub nci_measurement: String,
    #[serde(default = "default_money_zero")]
    pub nci_fair_value: String,
    pub identifiable_net_assets: String,
    #[serde(default = "default_money_zero")]
    pub deferred_tax: String,
    pub cgu_reference: String,
    pub reason: String,
}

fn default_money_zero() -> String {
    "0".to_owned()
}

/// Acquisition decision wire input (`groupEvidenceDecisionSchema`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AcquisitionEditionDecisionInput {
    #[serde(deserialize_with = "erpx_platform_shared_server::public::json_numbers::deserialize_safe_u64")]
    pub expected_version: u64,
    pub reason: String,
}

/// Consolidation calculation result (`calculateFinance` result
/// object, TS key order preserved by field order).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcquisitionCalculationResult {
    pub goodwill: String,
    pub bargain_purchase: String,
    pub nci_closing: String,
    pub nci_profit_share: String,
    pub equity_method_closing: String,
    pub unrecognized_associate_loss: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedAcquisitionEditionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub calculation_run_id: String,
    pub result: AcquisitionCalculationResult,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DecidedAcquisitionEditionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Validated acquisition input: money strings verbatim (the Zod
/// money schema neither trims nor transforms), currency
/// uppercased (the schema transform), CGU reference and reason
/// trimmed (the schema transforms).
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedAcquisitionEdition {
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub ownership_id: String,
    pub ownership_version: i64,
    pub acquisition_date: String,
    pub currency: String,
    pub consideration: String,
    pub previous_interest: String,
    pub nci_measurement: String,
    pub nci_fair_value: String,
    pub identifiable_net_assets: String,
    pub deferred_tax: String,
    pub cgu_reference: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreparedAcquisitionDecision {
    pub expected_version: i64,
    pub reason: String,
}

/// The owned consolidation calculation in TS key order. The
/// subsidiary/associate terms are the acquisition source's
/// hard-coded zero terms; they stay in the shape so stored
/// evidence re-serialization is byte-identical.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct AcquisitionCalculation {
    consideration: String,
    previous_interest: String,
    fair_value_net_assets: String,
    nci_fair_value: String,
    parent_bps: i64,
    opening_nci: String,
    subsidiary_profit: String,
    subsidiary_oci: String,
    subsidiary_dividends: String,
    nci_ownership_change: String,
    associate_opening: String,
    associate_bps: i64,
    associate_profit: String,
    associate_oci: String,
    associate_dividends: String,
    associate_impairment: String,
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

struct AcquisitionRow {
    id: String,
    holding_id: String,
    investee_entity_id: String,
    acquisition_date: String,
    currency: String,
    consideration_minor: i64,
    previous_interest_minor: i64,
    nci_measurement: String,
    nci_minor: i64,
    identifiable_net_assets_minor: i64,
    deferred_tax_minor: i64,
    goodwill_minor: i64,
    bargain_purchase_minor: i64,
    cgu_reference: Option<String>,
    calculation_run_id: Option<String>,
    status: String,
    version: i64,
    created_by: String,
    approved_by: Option<String>,
    created_at: i64,
    updated_at: i64,
    company_id: Option<String>,
    ownership_id: Option<String>,
    source_hash: Option<String>,
    source_json: Option<String>,
    reason: Option<String>,
    parent_id: Option<String>,
    parent_version: Option<i64>,
}

struct CalcRunRow {
    input_json: String,
    result_json: String,
    explanation_json: String,
}

struct AcquisitionSource {
    ownership: OwnershipRow,
    parent: Option<AcquisitionRow>,
    calculation_json: String,
    result: AcquisitionCalculationResult,
    result_json: String,
    goodwill_units: i128,
    bargain_units: i128,
    nci_units: i128,
    hash: String,
    evidence_json: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ACQUISITION_EDITION_COMMAND_UNAVAILABLE",
        "The acquisition edition command is unavailable.",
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


async fn new_uuid(c: &mut PgConnection) -> Result<String, Error> {
    sqlx::query_scalar::<_, String>("SELECT gen_random_uuid()::text")
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())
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
    actor: &FinanceAcquisitionEditionCommandActor,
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

fn authority_value(actor: &FinanceAcquisitionEditionCommandActor) -> Value {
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

fn same_person(actor: &FinanceAcquisitionEditionCommandActor, prepared_by: &str) -> bool {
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
    actor: &FinanceAcquisitionEditionCommandActor,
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
    actor: &FinanceAcquisitionEditionCommandActor,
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
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

async fn commit_receipt<T>(
    c: &mut PgConnection,
    actor: &FinanceAcquisitionEditionCommandActor,
    input: ReceiptCommit<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let ReceiptCommit {
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = input;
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
        "Review the acquisition edition details.",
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

fn authorize_purchase(facts: &FinanceAcquisitionEditionCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceAcquisitionEditionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    if !facts.has_holding_scope {
        return Err(holding_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceAcquisitionEditionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    if !facts.has_holding_scope {
        return Err(holding_required());
    }
    Ok(())
}

fn actor_coherent(actor: &FinanceAcquisitionEditionCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.holding_id.is_empty()
        && actor.holding_id.encode_utf16().count() <= 200
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

/// Mirror `acquisitionEditionSchema` plus its `superRefine`:
/// the retained parent pair is exact, ids are length-checked
/// verbatim (Zod `min(1)` does not trim them), the date is a
/// calendar date, the currency is exactly three UTF-16 units
/// (uppercased by the schema transform), every money field
/// matches the unsigned two-decimal money shape, the NCI
/// measurement is one of the two literals, the CGU reference is
/// the trimmed 1..200 schema and the reason the trimmed
/// 3..2000 schema.
pub fn validate_acquisition_input(
    input: &AcquisitionEditionInput,
) -> Result<PreparedAcquisitionEdition, BusinessError> {
    let fail = validation_failed;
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
    let ownership_version = i64::try_from(input.ownership_version)
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(fail)?;
    if utf16_len(&input.ownership_id) < 1 || !valid_date(&input.acquisition_date) {
        return Err(fail());
    }
    if utf16_len(&input.currency) != 3 {
        return Err(fail());
    }
    let currency = input.currency.to_uppercase();
    for money in [
        &input.consideration,
        &input.previous_interest,
        &input.nci_fair_value,
        &input.identifiable_net_assets,
        &input.deferred_tax,
    ] {
        if !valid_money(money) {
            return Err(fail());
        }
    }
    if !matches!(input.nci_measurement.as_str(), "fair_value" | "proportionate") {
        return Err(fail());
    }
    let cgu_reference = trimmed_in_range(&input.cgu_reference, 1, 200).ok_or_else(fail)?;
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    Ok(PreparedAcquisitionEdition {
        parent_id: input.parent_id.clone(),
        parent_version,
        ownership_id: input.ownership_id.clone(),
        ownership_version,
        acquisition_date: input.acquisition_date.clone(),
        currency,
        consideration: input.consideration.clone(),
        previous_interest: input.previous_interest.clone(),
        nci_measurement: input.nci_measurement.clone(),
        nci_fair_value: input.nci_fair_value.clone(),
        identifiable_net_assets: input.identifiable_net_assets.clone(),
        deferred_tax: input.deferred_tax.clone(),
        cgu_reference,
        reason,
    })
}

/// The Zod money shape `^\d+(\.\d{1,2})?$` (ASCII digits only).
fn valid_money(value: &str) -> bool {
    let mut parts = value.splitn(2, '.');
    let whole = parts.next().unwrap_or_default();
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(fraction) => {
            (1..=2).contains(&fraction.chars().count())
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
                && !fraction.contains('.')
        }
    }
}

/// Exact gross decimal-to-minor conversion at scale 2
/// (`decimalToUnits`), i128-ranged; overflow fails closed.
fn decimal_to_units(value: &str) -> Option<i128> {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (value, ""),
    };
    let mut padded = fraction.to_owned();
    while padded.len() < 2 {
        padded.push('0');
    }
    whole
        .parse::<i128>()
        .ok()?
        .checked_mul(100)?
        .checked_add(padded.parse::<i128>().ok()?)
}

fn units_to_decimal(units: i128) -> String {
    let sign = if units < 0 { "-" } else { "" };
    let absolute = units.abs();
    format!("{sign}{}.{:02}", absolute / 100, absolute % 100)
}

/// Half-away-from-zero division (`halfAway`): the TS
/// `(2*|n| + d) / (2d)` form with a positive denominator.
fn half_away(numerator: i128, denominator: i128) -> i128 {
    let sign = if numerator < 0 { -1 } else { 1 };
    sign * ((2 * numerator.abs() + denominator) / (2 * denominator))
}

/// Half-away-from-zero basis-point multiplication
/// (`multiplyBps`): `(|v*bps| + 5000) / 10000` with its sign.
fn multiply_bps(units: i128, bps: i128) -> i128 {
    let product = units * bps;
    let sign = if product < 0 { -1 } else { 1 };
    sign * ((product.abs() + 5_000) / 10_000)
}

fn minor_i64(units: i128) -> Result<i64, Error> {
    i64::try_from(units).map_err(|_| unavailable())
}

/// The retained TS `calculateFinance("consolidation", ..., 2)`
/// for the acquisition input shape: consideration, previous
/// interest and the evidence NCI fair value against fair-value
/// net assets, with every subsidiary/associate term zero (the
/// acquisition source hard-codes them), so the NCI closing,
/// profit share and equity-method figures are all zero.
fn consolidation_result(
    consideration: i128,
    previous: i128,
    net_assets: i128,
    nci_fair: i128,
) -> (AcquisitionCalculationResult, i128, i128) {
    let difference = consideration + previous + nci_fair - net_assets;
    let goodwill = difference.max(0);
    let bargain = if difference < 0 { -difference } else { 0 };
    let nci_closing = multiply_bps(0, 0) + multiply_bps(0, 0) - multiply_bps(0, 0);
    let associate_before_loss = multiply_bps(0, 0) + multiply_bps(0, 0) - multiply_bps(0, 0);
    let result = AcquisitionCalculationResult {
        goodwill: units_to_decimal(goodwill),
        bargain_purchase: units_to_decimal(bargain),
        nci_closing: units_to_decimal(nci_closing),
        nci_profit_share: units_to_decimal(multiply_bps(0, 0)),
        equity_method_closing: units_to_decimal(associate_before_loss.max(0)),
        unrecognized_associate_loss: units_to_decimal(if associate_before_loss < 0 {
            -associate_before_loss
        } else {
            0
        }),
    };
    (result, goodwill, bargain)
}

/// Mirror `groupEvidenceDecisionSchema`: a positive expected
/// version and the trimmed 3..2000 reason.
pub fn validate_decision_input(
    input: &AcquisitionEditionDecisionInput,
) -> Result<PreparedAcquisitionDecision, BusinessError> {
    let fail = || {
        BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the acquisition edition decision.",
        )
    };
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(fail)?;
    let expected_version = i64::try_from(input.expected_version)
        .ok()
        .filter(|version| *version >= 1)
        .ok_or_else(fail)?;
    Ok(PreparedAcquisitionDecision {
        expected_version,
        reason,
    })
}

/// Canonical input JSON in the TS schema key order (the parsed
/// Zod object `JSON.stringify` order): the parent pair appears
/// only when present; the three defaulted money fields are
/// always materialized; the currency is the uppercased value.
fn acquisition_input_json(prepared: &PreparedAcquisitionEdition) -> String {
    let mut out = String::from("{");
    if let (Some(parent_id), Some(parent_version)) = (&prepared.parent_id, prepared.parent_version)
    {
        out.push_str(&format!(
            "\"parentId\":{},\"parentVersion\":{},",
            json_string(parent_id),
            parent_version,
        ));
    }
    out.push_str(&format!(
        "\"ownershipId\":{},\"ownershipVersion\":{},\"acquisitionDate\":{},\"currency\":{},\"consideration\":{},\"previousInterest\":{},\"nciMeasurement\":{},\"nciFairValue\":{},\"identifiableNetAssets\":{},\"deferredTax\":{},\"cguReference\":{},\"reason\":{}",
        json_string(&prepared.ownership_id),
        prepared.ownership_version,
        json_string(&prepared.acquisition_date),
        json_string(&prepared.currency),
        json_string(&prepared.consideration),
        json_string(&prepared.previous_interest),
        json_string(&prepared.nci_measurement),
        json_string(&prepared.nci_fair_value),
        json_string(&prepared.identifiable_net_assets),
        json_string(&prepared.deferred_tax),
        json_string(&prepared.cgu_reference),
        json_string(&prepared.reason),
    ));
    out.push('}');
    out
}

fn decision_input_json(decision: &PreparedAcquisitionDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
    )
}

/// Snapshot lock for the tables the commands read and write:
/// the acquisitions, the ownership interests they reference,
/// the calculation runs they own and the company tools. Shared
/// mode matches the sibling owner commands; the serializable
/// unit retires the TS guard races. Calculation events are
/// insert-only children of the runs and need no lock.
pub async fn lock_finance_acquisition_edition_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_acquisitions,finance_ownership_interests,finance_calculation_runs,finance_company_tools IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

/// Retained TS money-scale gate: the Company/ISO scale must
/// resolve and must be two decimals (landed book-rule shape).
/// The unresolved-scale message collapses to the landed Rust
/// static text (the TS application forwards the dynamic
/// `currencyScale` error message, which `BusinessError` cannot
/// carry); the code and status match.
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
    actor: &FinanceAcquisitionEditionCommandActor,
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

fn ownership_evidence_json(row: &OwnershipRow) -> String {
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
        optional_string(&row.effective_to),
        json_string(&row.status),
        row.version,
        json_string(&row.created_by),
        optional_string(&row.approved_by),
        row.created_at,
        row.updated_at,
        optional_string(&row.company_id),
        optional_string(&row.parent_id),
        optional_string(&row.source_hash),
        optional_string(&row.source_json),
        optional_string(&row.reason),
    )
}

fn acquisition_evidence_json(row: &AcquisitionRow) -> String {
    format!(
        "{{\"id\":{},\"holding_id\":{},\"investee_entity_id\":{},\"acquisition_date\":{},\"currency\":{},\"consideration_minor\":{},\"previous_interest_minor\":{},\"nci_measurement\":{},\"nci_minor\":{},\"identifiable_net_assets_minor\":{},\"deferred_tax_minor\":{},\"goodwill_minor\":{},\"bargain_purchase_minor\":{},\"cgu_reference\":{},\"calculation_run_id\":{},\"status\":{},\"version\":{},\"created_by\":{},\"approved_by\":{},\"created_at\":{},\"updated_at\":{},\"company_id\":{},\"ownership_id\":{},\"source_hash\":{},\"source_json\":{},\"reason\":{},\"parent_id\":{},\"parent_version\":{}}}",
        json_string(&row.id),
        json_string(&row.holding_id),
        json_string(&row.investee_entity_id),
        json_string(&row.acquisition_date),
        json_string(&row.currency),
        row.consideration_minor,
        row.previous_interest_minor,
        json_string(&row.nci_measurement),
        row.nci_minor,
        row.identifiable_net_assets_minor,
        row.deferred_tax_minor,
        row.goodwill_minor,
        row.bargain_purchase_minor,
        optional_string(&row.cgu_reference),
        optional_string(&row.calculation_run_id),
        json_string(&row.status),
        row.version,
        json_string(&row.created_by),
        optional_string(&row.approved_by),
        row.created_at,
        row.updated_at,
        optional_string(&row.company_id),
        optional_string(&row.ownership_id),
        optional_string(&row.source_hash),
        optional_string(&row.source_json),
        optional_string(&row.reason),
        optional_string(&row.parent_id),
        row.parent_version.map_or_else(|| "null".to_owned(), |v| v.to_string()),
    )
}

fn calculation_json(calculation: &AcquisitionCalculation) -> String {
    format!(
        "{{\"consideration\":{},\"previousInterest\":{},\"fairValueNetAssets\":{},\"nciFairValue\":{},\"parentBps\":{},\"openingNci\":{},\"subsidiaryProfit\":{},\"subsidiaryOci\":{},\"subsidiaryDividends\":{},\"nciOwnershipChange\":{},\"associateOpening\":{},\"associateBps\":{},\"associateProfit\":{},\"associateOci\":{},\"associateDividends\":{},\"associateImpairment\":{}}}",
        json_string(&calculation.consideration),
        json_string(&calculation.previous_interest),
        json_string(&calculation.fair_value_net_assets),
        json_string(&calculation.nci_fair_value),
        calculation.parent_bps,
        json_string(&calculation.opening_nci),
        json_string(&calculation.subsidiary_profit),
        json_string(&calculation.subsidiary_oci),
        json_string(&calculation.subsidiary_dividends),
        json_string(&calculation.nci_ownership_change),
        json_string(&calculation.associate_opening),
        calculation.associate_bps,
        json_string(&calculation.associate_profit),
        json_string(&calculation.associate_oci),
        json_string(&calculation.associate_dividends),
        json_string(&calculation.associate_impairment),
    )
}

fn result_json(result: &AcquisitionCalculationResult) -> String {
    serde_json::to_string(result).unwrap_or_default()
}

/// Read one acquisition row through the plain registered plan
/// (`finance_rd_group_acquisition_row`). The TS adapter selects
/// the enforced twin plan when package enforcement is on; the
/// composition purchase inspection already ran before this read,
/// so the plain read keeps the draft row visible and the
/// purchase facts gate the command (lead probe decides the
/// enforced-visibility parity, r70k01 D4 class).
async fn get_acquisition(
    c: &mut PgConnection,
    actor: &FinanceAcquisitionEditionCommandActor,
    id: &str,
) -> Result<AcquisitionRow, Error> {
    let sql = plan_sql("finance_rd_group_acquisition_row", 3).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&actor.holding_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(evidence_not_found)?;
    Ok(AcquisitionRow {
        id: row.try_get("id")?,
        holding_id: row.try_get("holding_id")?,
        investee_entity_id: row.try_get("investee_entity_id")?,
        acquisition_date: row.try_get("acquisition_date")?,
        currency: row.try_get("currency")?,
        consideration_minor: row.try_get("consideration_minor")?,
        previous_interest_minor: row.try_get("previous_interest_minor")?,
        nci_measurement: row.try_get("nci_measurement")?,
        nci_minor: row.try_get("nci_minor")?,
        identifiable_net_assets_minor: row.try_get("identifiable_net_assets_minor")?,
        deferred_tax_minor: row.try_get("deferred_tax_minor")?,
        goodwill_minor: row.try_get("goodwill_minor")?,
        bargain_purchase_minor: row.try_get("bargain_purchase_minor")?,
        cgu_reference: row.try_get("cgu_reference")?,
        calculation_run_id: row.try_get("calculation_run_id")?,
        status: row.try_get("status")?,
        version: row.try_get("version")?,
        created_by: row.try_get("created_by")?,
        approved_by: row.try_get("approved_by")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        company_id: row.try_get("company_id")?,
        ownership_id: row.try_get("ownership_id")?,
        source_hash: row.try_get("source_hash")?,
        source_json: row.try_get("source_json")?,
        reason: row.try_get("reason")?,
        parent_id: row.try_get("parent_id")?,
        parent_version: row.try_get("parent_version")?,
    })
}

/// Read the owned prepared calculation run through
/// `finance_rd_group_calc_run_prepared` (prepared rows only).
async fn get_calc_run_prepared(
    c: &mut PgConnection,
    actor: &FinanceAcquisitionEditionCommandActor,
    id: &str,
) -> Result<Option<CalcRunRow>, Error> {
    let sql = plan_sql("finance_rd_group_calc_run_prepared", 3).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&actor.company_id)
        .bind(&actor.holding_id)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(CalcRunRow {
            input_json: row.try_get("input_json")?,
            result_json: row.try_get("result_json")?,
            explanation_json: row.try_get("explanation_json")?,
        })
    })
    .transpose()
}

/// TS `acquisitionSource`: the money-scale gate, the exact
/// approved/retired subsidiary ownership interest at the exact
/// version covering the acquisition date, the retained parent
/// (when correcting) still the current approved edition for the
/// same interest/date/currency, no covering acquisition, the
/// net-assets floor, then the consolidation calculation and
/// evidence hash. Order mirrors the TS application exactly;
/// `current_id` is the deciding draft's id on approve (the
/// coverage read excludes it) and empty on prepare. The
/// evidence/hash projection is the draft's typed mirror of the
/// TS `JSON.stringify({input, evidence})` over PG rows (lead
/// probe decides cross-cutover hash parity; SQL column order
/// for both tables is the migration order).
async fn acquisition_source(
    c: &mut PgConnection,
    actor: &FinanceAcquisitionEditionCommandActor,
    prepared: &PreparedAcquisitionEdition,
    current_id: &str,
) -> Result<AcquisitionSource, Error> {
    require_two_decimal_scale(c, &actor.company_id, &prepared.currency).await?;
    let ownership = get_ownership(c, actor, &prepared.ownership_id).await?;
    let approved_by_missing = ownership
        .approved_by
        .as_deref()
        .is_none_or(|value| value.is_empty());
    if ownership.version != prepared.ownership_version
        || !matches!(ownership.status.as_str(), "approved" | "retired")
        || approved_by_missing
        || ownership.accounting_method != "subsidiary"
        || ownership.effective_from.as_str() > prepared.acquisition_date.as_str()
        || ownership
            .effective_to
            .as_ref()
            .is_some_and(|end| end.as_str() < prepared.acquisition_date.as_str())
    {
        return Err(conflict(
            "ACQUISITION_OWNERSHIP_REQUIRED",
            "Select the effective approved subsidiary interest and its exact version.",
        ));
    }
    let parent = match &prepared.parent_id {
        Some(parent_id) => {
            let row = get_acquisition(c, actor, parent_id).await?;
            let source_missing = row
                .source_hash
                .as_deref()
                .is_none_or(|value| value.is_empty());
            if row.status != "approved"
                || Some(row.version) != prepared.parent_version
                || row.ownership_id.as_deref() != Some(prepared.ownership_id.as_str())
                || row.acquisition_date != prepared.acquisition_date
                || row.currency != prepared.currency
                || source_missing
            {
                return Err(conflict(
                    "ACQUISITION_PARENT_CHANGED",
                    "Correct the current approved acquisition with the same interest, acquisition date and currency. A new purchase needs its own dated ownership evidence.",
                ));
            }
            Some(row)
        }
        None => None,
    };
    let sql = plan_sql("finance_rd_acquisition_source_effect", 6).await?;
    let parent_id = parent.as_ref().map_or("", |row| row.id.as_str());
    let covered = read_exists(
        c,
        sql,
        vec![
            &actor.company_id,
            &prepared.ownership_id,
            &prepared.acquisition_date,
            &prepared.currency,
            parent_id,
            current_id,
        ],
    )
    .await?;
    if covered {
        return Err(conflict(
            "ACQUISITION_REVISION_REQUIRED",
            "An acquisition already covers this interest and date. Correct its current approved edition or finish the pending draft first.",
        ));
    }
    let consideration = decimal_to_units(&prepared.consideration).ok_or_else(unavailable)?;
    let previous = decimal_to_units(&prepared.previous_interest).ok_or_else(unavailable)?;
    let identifiable = decimal_to_units(&prepared.identifiable_net_assets).ok_or_else(unavailable)?;
    let deferred = decimal_to_units(&prepared.deferred_tax).ok_or_else(unavailable)?;
    let net = identifiable.checked_sub(deferred).ok_or_else(unavailable)?;
    if net < 0 {
        return Err(invalid(
            "ACQUISITION_NET_ASSETS_INVALID",
            "Deferred tax cannot exceed identifiable net assets in this acquisition policy.",
        ));
    }
    let nci_units = if prepared.nci_measurement == "fair_value" {
        decimal_to_units(&prepared.nci_fair_value).ok_or_else(unavailable)?
    } else {
        let complement = 10_000_i128.checked_sub(i128::from(ownership.ownership_bps));
        let complement = complement.ok_or_else(unavailable)?;
        let product = net.checked_mul(complement).ok_or_else(unavailable)?;
        half_away(product, 10_000)
    };
    let calculation = AcquisitionCalculation {
        consideration: prepared.consideration.clone(),
        previous_interest: prepared.previous_interest.clone(),
        fair_value_net_assets: units_to_decimal(net),
        nci_fair_value: units_to_decimal(nci_units),
        parent_bps: ownership.ownership_bps,
        opening_nci: "0".to_owned(),
        subsidiary_profit: "0".to_owned(),
        subsidiary_oci: "0".to_owned(),
        subsidiary_dividends: "0".to_owned(),
        nci_ownership_change: "0".to_owned(),
        associate_opening: "0".to_owned(),
        associate_bps: 0,
        associate_profit: "0".to_owned(),
        associate_oci: "0".to_owned(),
        associate_dividends: "0".to_owned(),
        associate_impairment: "0".to_owned(),
    };
    let calculation_json = calculation_json(&calculation);
    let (result, goodwill_units, bargain_units) =
        consolidation_result(consideration, previous, net, nci_units);
    let result_json = result_json(&result);
    let mut evidence_json = format!(
        "{{\"ownership\":{},\"calculation\":{calculation_json},\"result\":{result_json},\"nci\":{}}}",
        ownership_evidence_json(&ownership),
        json_string(&units_to_decimal(nci_units)),
    );
    if let Some(parent) = &parent {
        evidence_json.pop();
        evidence_json.push_str(&format!(",\"parent\":{}", acquisition_evidence_json(parent)));
        evidence_json.push('}');
    }
    let input_json = acquisition_input_json(prepared);
    let hash = sha256_hex(&format!(
        "{{\"input\":{input_json},\"evidence\":{evidence_json}}}"
    ));
    Ok(AcquisitionSource {
        ownership,
        parent,
        calculation_json,
        result,
        result_json,
        goodwill_units,
        bargain_units,
        nci_units,
        hash,
        evidence_json,
    })
}

pub async fn prepare_acquisition_edition(
    c: &mut PgConnection,
    actor: &FinanceAcquisitionEditionCommandActor,
    facts: &FinanceAcquisitionEditionCommandFacts,
    command: &CommandKey,
    input: &AcquisitionEditionInput,
    now: i64,
) -> Result<PreparedAcquisitionEditionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_acquisition_input(input).map_err(Error::from)?;
    let operation = "finance.acquisition.prepare";
    let id = format!("acquisition-{}", command.as_str());
    let calc_id = format!("acquisition-calc-{}", command.as_str());
    let input_json = acquisition_input_json(&prepared);
    if let Some(raw) = replay_stored(c, actor, command, operation, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let source = acquisition_source(c, actor, &prepared, "").await?;
    let source_json = format!(
        "{{\"input\":{input_json},\"evidence\":{}}}",
        source.evidence_json
    );
    let calc_hash = sha256_hex(&format!(
        "{{\"kind\":\"consolidation\",\"input\":{},\"policyId\":null,\"policyVersion\":1,\"currency\":{},\"scale\":2}}",
        source.calculation_json,
        json_string(&prepared.currency),
    ));
    let explanation_json = format!(
        "{{\"engine\":\"source-acquisition-v1\",\"acquisitionId\":{},\"sourceHash\":{}}}",
        json_string(&id),
        json_string(&source.hash),
    );
    // Exact admitted statement SQL (`group_calc_run_insert`, 11
    // binds), renumbered, with typed binds.
    sqlx::query(
        "INSERT INTO finance_calculation_runs(id,company_id,holding_id,kind,policy_version,currency,currency_scale,source_hash,input_json,result_json,explanation_json,status,prepared_by,created_at,updated_at) VALUES($1,$2,$3,'consolidation',1,$4,2,$5,$6,$7,$8,'prepared',$9,$10,$11)",
    )
    .bind(&calc_id)
    .bind(&actor.company_id)
    .bind(&actor.holding_id)
    .bind(&prepared.currency)
    .bind(&calc_hash)
    .bind(&source.calculation_json)
    .bind(&source.result_json)
    .bind(&explanation_json)
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    // Exact admitted statement SQL (`group_calc_event_prepare`).
    sqlx::query(
        "INSERT INTO finance_calculation_events VALUES($1,$2,1,'prepare',$3,$4,$5,$6)",
    )
    .bind(new_uuid(&mut *c).await?)
    .bind(&calc_id)
    .bind(&actor.user_id)
    .bind(&prepared.reason)
    .bind(sha256_hex(&source.result_json))
    .bind(now)
    .execute(&mut *c)
    .await?;
    // Exact admitted statement SQL (`acquisition_insert`, 25
    // binds), renumbered, with typed binds. Minor values are
    // i64-checked (BIGINT columns); overflow fails closed.
    sqlx::query(
        "INSERT INTO finance_acquisitions(id,holding_id,company_id,ownership_id,investee_entity_id,acquisition_date,currency,consideration_minor,previous_interest_minor,nci_measurement,nci_minor,identifiable_net_assets_minor,deferred_tax_minor,goodwill_minor,bargain_purchase_minor,cgu_reference,calculation_run_id,created_by,created_at,updated_at,source_hash,source_json,reason,parent_id,parent_version) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25)",
    )
    .bind(&id)
    .bind(&actor.holding_id)
    .bind(&actor.company_id)
    .bind(&prepared.ownership_id)
    .bind(&source.ownership.investee_entity_id)
    .bind(&prepared.acquisition_date)
    .bind(&prepared.currency)
    .bind(minor_i64(decimal_to_units(&prepared.consideration).ok_or_else(unavailable)?)?)
    .bind(minor_i64(decimal_to_units(&prepared.previous_interest).ok_or_else(unavailable)?)?)
    .bind(&prepared.nci_measurement)
    .bind(minor_i64(source.nci_units)?)
    .bind(minor_i64(decimal_to_units(&prepared.identifiable_net_assets).ok_or_else(unavailable)?)?)
    .bind(minor_i64(decimal_to_units(&prepared.deferred_tax).ok_or_else(unavailable)?)?)
    .bind(minor_i64(source.goodwill_units)?)
    .bind(minor_i64(source.bargain_units)?)
    .bind(&prepared.cgu_reference)
    .bind(&calc_id)
    .bind(&actor.user_id)
    .bind(now)
    .bind(now)
    .bind(&source.hash)
    .bind(&source_json)
    .bind(&prepared.reason)
    .bind(prepared.parent_id.as_deref())
    .bind(prepared.parent_version)
    .execute(&mut *c)
    .await?;
    let result = PreparedAcquisitionEditionResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        calculation_run_id: calc_id,
        result: source.result.clone(),
    };
    let request_hash = fingerprint(actor, operation, &id, &input_json);
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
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

fn stored_acquisition_input(source_json: &str) -> Result<PreparedAcquisitionEdition, Error> {
    let value: Value = serde_json::from_str(source_json).map_err(|_| unavailable())?;
    let input = value.get("input").ok_or_else(unavailable)?;
    let wire: AcquisitionEditionInput =
        serde_json::from_value(input.clone()).map_err(|_| unavailable())?;
    validate_acquisition_input(&wire).map_err(|_| unavailable())
}

fn stored_calculation(source_json: &str) -> Result<AcquisitionCalculation, Error> {
    let value: Value = serde_json::from_str(source_json).map_err(|_| unavailable())?;
    let calculation = value
        .get("evidence")
        .and_then(|evidence| evidence.get("calculation"))
        .ok_or_else(unavailable)?;
    serde_json::from_value(calculation.clone()).map_err(|_| unavailable())
}

fn stored_result(source_json: &str) -> Result<AcquisitionCalculationResult, Error> {
    let value: Value = serde_json::from_str(source_json).map_err(|_| unavailable())?;
    let result = value
        .get("evidence")
        .and_then(|evidence| evidence.get("result"))
        .ok_or_else(unavailable)?;
    serde_json::from_value(result.clone()).map_err(|_| unavailable())
}

pub struct DecideAcquisitionEdition<'a> {
    pub actor: &'a FinanceAcquisitionEditionCommandActor,
    pub facts: &'a FinanceAcquisitionEditionCommandFacts,
    pub command: &'a CommandKey,
    pub acquisition_id: &'a str,
    pub action: &'a str,
    pub input: &'a AcquisitionEditionDecisionInput,
    pub now: i64,
}

pub async fn decide_acquisition_edition(
    c: &mut PgConnection,
    params: DecideAcquisitionEdition<'_>,
) -> Result<DecidedAcquisitionEditionResult, Error> {
    let DecideAcquisitionEdition {
        actor,
        facts,
        command,
        acquisition_id,
        action,
        input,
        now,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "approve" => ("approved", "finance.acquisition.approve"),
        "reject" => ("rejected", "finance.acquisition.reject"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the acquisition edition decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, operation, acquisition_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let row = get_acquisition(c, actor, acquisition_id).await?;
    if row.status != "draft"
        || row.version != decision.expected_version
        || row.source_json.is_none()
    {
        return Err(conflict(
            "ACQUISITION_CHANGED",
            "Review the current acquisition draft.",
        ));
    }
    if same_person(actor, &row.created_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must review acquisition evidence.",
        ));
    }
    let source_json = row.source_json.as_deref().unwrap_or_default();
    let definition = stored_acquisition_input(source_json)?;
    let stored_calculation = stored_calculation(source_json)?;
    let stored_result = stored_result(source_json)?;
    let calc_id = row.calculation_run_id.clone().ok_or_else(unavailable)?;
    if action == "approve" {
        let recomputed = acquisition_source(c, actor, &definition, acquisition_id).await?;
        if Some(recomputed.hash.as_str()) != row.source_hash.as_deref() {
            return Err(conflict(
                "ACQUISITION_SOURCE_CHANGED",
                "Ownership or calculation evidence changed. Reject and prepare again.",
            ));
        }
        let parent_version = recomputed.parent.as_ref().map(|parent| parent.version);
        let calc = get_calc_run_prepared(c, actor, &calc_id).await?;
        let changed = match &calc {
            Some(calc) => {
                let explanation: Value =
                    serde_json::from_str(&calc.explanation_json).unwrap_or(Value::Null);
                calc.input_json != calculation_json(&stored_calculation)
                    || calc.result_json != result_json(&stored_result)
                    || explanation.get("acquisitionId").and_then(Value::as_str)
                        != Some(acquisition_id)
            }
            None => true,
        };
        if changed {
            return Err(conflict(
                "ACQUISITION_CALCULATION_CHANGED",
                "The owned acquisition calculation changed before its independent review.",
            ));
        }
        if let Some(parent) = recomputed.parent.as_ref() {
            // Retained parent guard + supersede as one predicated
            // update (`finance_guard_acquisition_approved_version`
            // condition: approved at the exact version in this
            // Company/Holding; exact admitted statement SQL
            // `acquisition_supersede`, renumbered, plus the guard
            // predicates). A miss surfaces the parent-changed code.
            let version = parent_version.ok_or_else(unavailable)?;
            let superseded = sqlx::query(
                "UPDATE finance_acquisitions SET status='superseded',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND holding_id=$4 AND status='approved' AND version=$5",
            )
            .bind(now)
            .bind(&parent.id)
            .bind(&actor.company_id)
            .bind(&actor.holding_id)
            .bind(version)
            .execute(&mut *c)
            .await?;
            if superseded.rows_affected() != 1 {
                return Err(conflict(
                    "ACQUISITION_PARENT_CHANGED",
                    "Correct the current approved acquisition with the same interest, acquisition date and currency. A new purchase needs its own dated ownership evidence.",
                ));
            }
        }
    }
    // Retained draft guard condition
    // (`finance_guard_acquisition_draft_version`: draft at the
    // expected version in this Company/Holding), rechecked from
    // the row read above on this unit and predicated on the
    // decision update itself (exact admitted statement SQL
    // `acquisition_decide`, renumbered, plus the guard
    // predicates; `approved_by` is bound on both outcomes,
    // exactly like the TS step).
    let updated = sqlx::query(
        "UPDATE finance_acquisitions SET status=$1,approved_by=$2,version=version+1,updated_at=$3 WHERE id=$4 AND holding_id=$5 AND company_id=$6 AND status='draft' AND version=$7",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(now)
    .bind(acquisition_id)
    .bind(&actor.holding_id)
    .bind(&actor.company_id)
    .bind(decision.expected_version)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(conflict(
            "ACQUISITION_CHANGED",
            "Review the current acquisition draft.",
        ));
    }
    // Exact admitted statement SQL (`group_calc_run_decide`),
    // renumbered. The TS step never checks the affected count;
    // the draft fails closed (lead probe decides).
    let decided_run = sqlx::query(
        "UPDATE finance_calculation_runs SET status=$1,reviewed_by=$2,approved_by=$3,version=version+1,updated_at=$4 WHERE id=$5 AND company_id=$6 AND status='prepared'",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(&actor.user_id)
    .bind(now)
    .bind(&calc_id)
    .bind(&actor.company_id)
    .execute(&mut *c)
    .await?;
    if decided_run.rows_affected() != 1 {
        return Err(unavailable());
    }
    // Exact admitted statement SQL (`group_calc_event_decide`).
    // The result hash re-serializes the stored evidence result
    // through the typed shape (TS re-stringifies the parsed
    // stored object; key order is the TS construction order).
    sqlx::query(
        "INSERT INTO finance_calculation_events VALUES($1,$2,2,$3,$4,$5,$6,$7)",
    )
    .bind(new_uuid(&mut *c).await?)
    .bind(&calc_id)
    .bind(action)
    .bind(&actor.user_id)
    .bind(&decision.reason)
    .bind(sha256_hex(&result_json(&stored_result)))
    .bind(now)
    .execute(&mut *c)
    .await?;
    let result = DecidedAcquisitionEditionResult {
        id: acquisition_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
    };
    let hash = fingerprint(actor, operation, acquisition_id, &input_json);
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            operation,
            record_id: acquisition_id,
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

    fn edition() -> AcquisitionEditionInput {
        serde_json::from_value(json!({
            "ownershipId": "ownership-1",
            "ownershipVersion": 2,
            "acquisitionDate": "2026-01-15",
            "currency": "THB",
            "consideration": "1200.00",
            "nciMeasurement": "proportionate",
            "identifiableNetAssets": "900.00",
            "cguReference": "CGU-1",
            "reason": "Register the acquisition terms"
        }))
        .expect("wire edition parses")
    }

    fn facts() -> FinanceAcquisitionEditionCommandFacts {
        FinanceAcquisitionEditionCommandFacts {
            has_write_permission: true,
            has_approve_permission: true,
            has_holding_scope: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    #[test]
    fn validate_mirrors_acquisition_schema() {
        let prepared = validate_acquisition_input(&edition()).expect("edition validates");
        assert_eq!(prepared.previous_interest, "0");
        assert_eq!(prepared.nci_fair_value, "0");
        assert_eq!(prepared.deferred_tax, "0");
        assert_eq!(prepared.parent_id, None);
        let mut lower = edition();
        lower.currency = "thb".to_owned();
        assert_eq!(
            validate_acquisition_input(&lower).expect("lower currency").currency,
            "THB"
        );
        let mut bad_money = edition();
        bad_money.consideration = "1.005".to_owned();
        assert_eq!(
            validate_acquisition_input(&bad_money).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut negative = edition();
        negative.consideration = "-1.00".to_owned();
        assert_eq!(
            validate_acquisition_input(&negative).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut half_parent = edition();
        half_parent.parent_id = Some("acquisition-parent".to_owned());
        assert_eq!(
            validate_acquisition_input(&half_parent).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut bad_currency = edition();
        bad_currency.currency = "THBX".to_owned();
        assert_eq!(
            validate_acquisition_input(&bad_currency).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut bad_method = edition();
        bad_method.nci_measurement = "book".to_owned();
        assert_eq!(
            validate_acquisition_input(&bad_method).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let mut trimmed = edition();
        trimmed.cgu_reference = "  CGU-2  ".to_owned();
        assert_eq!(
            validate_acquisition_input(&trimmed).expect("trimmed cgu").cgu_reference,
            "CGU-2"
        );
    }

    #[test]
    fn input_json_keeps_schema_key_order() {
        let mut wire = edition();
        wire.parent_id = Some("acquisition-parent".to_owned());
        wire.parent_version = Some(3);
        wire.currency = "thb".to_owned();
        let prepared = validate_acquisition_input(&wire).expect("edition validates");
        assert_eq!(
            acquisition_input_json(&prepared),
            "{\"parentId\":\"acquisition-parent\",\"parentVersion\":3,\"ownershipId\":\"ownership-1\",\"ownershipVersion\":2,\"acquisitionDate\":\"2026-01-15\",\"currency\":\"THB\",\"consideration\":\"1200.00\",\"previousInterest\":\"0\",\"nciMeasurement\":\"proportionate\",\"nciFairValue\":\"0\",\"identifiableNetAssets\":\"900.00\",\"deferredTax\":\"0\",\"cguReference\":\"CGU-1\",\"reason\":\"Register the acquisition terms\"}"
        );
    }

    #[test]
    fn consolidation_math_mirrors_ts() {
        assert_eq!(decimal_to_units("1200.00"), Some(120_000));
        assert_eq!(decimal_to_units("0"), Some(0));
        assert_eq!(units_to_decimal(120_000), "1200.00");
        assert_eq!(units_to_decimal(0), "0.00");
        assert_eq!(units_to_decimal(-5), "-0.05");
        // Goodwill: 1200.00 + 0 + 0 - 900.00 = 300.00.
        let (result, goodwill, bargain) = consolidation_result(120_000, 0, 90_000, 0);
        assert_eq!(goodwill, 30_000);
        assert_eq!(bargain, 0);
        assert_eq!(result.goodwill, "300.00");
        assert_eq!(result.bargain_purchase, "0.00");
        assert_eq!(result.nci_closing, "0.00");
        // Bargain purchase: 100.00 - 900.00 < 0.
        let (result, goodwill, bargain) = consolidation_result(10_000, 0, 90_000, 0);
        assert_eq!(goodwill, 0);
        assert_eq!(bargain, 80_000);
        assert_eq!(result.bargain_purchase, "800.00");
        // Proportionate NCI: net 10001 minor at 3333 bps parent
        // -> halfAway(10001 * 6667, 10000) = 6668.
        assert_eq!(half_away(10001 * 6667, 10_000), 6668);
        assert_eq!(multiply_bps(0, 6667), 0);
    }

    #[test]
    fn authorize_checks_purchase_then_permission_then_holding_scope() {
        let denied = FinanceAcquisitionEditionCommandFacts {
            has_write_permission: false,
            has_approve_permission: false,
            has_holding_scope: false,
            purchased: false,
            enforcement_disabled: false,
        };
        assert_eq!(error_code(&authorize_write(&denied).unwrap_err()), "PACKAGE_REQUIRED");
        let unscoped = FinanceAcquisitionEditionCommandFacts {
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
}
