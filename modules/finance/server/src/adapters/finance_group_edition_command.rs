//! Native Finance group report-edition commands (edition prepare
//! and decide).
//!
//! Owner successors of the retained TS chain
//! `application/finance-group-editions.ts`
//! (`prepareGroupReportEdition` / `decideGroupReportEdition`) over
//! `adapters/finance-group-editions.ts` for
//! `POST .../finance/group-editions` (201) and
//! `POST .../finance/group-editions/{id}/approve|reject` (200).
//! The reads execute the registered plans
//! `finance_rd_group_edition_source_registration`,
//! `finance_rd_group_edition_source_periods`,
//! `finance_rd_group_edition_source_lines`,
//! `finance_rd_group_edition_source_pair`,
//! `finance_rd_group_edition_source_acquisition`,
//! `finance_rd_group_edition_source_ownership`,
//! `finance_rd_group_edition_source_calc`,
//! `finance_rd_group_edition_source_calc_currency`,
//! `finance_rd_group_edition_ownership`,
//! `finance_rd_group_edition_source_effect`,
//! `finance_rd_group_edition_point`,
//! `finance_rd_group_edition_content`,
//! `finance_rd_group_entity_holding_company`,
//! `finance_rd_intercompany_journal_posted`,
//! `finance_rd_intercompany_pair_lines` and
//! `finance_rd_company_tool_enabled`
//! (`native_finance_read_sql.rs`) verbatim on the caller's
//! serializable unit. Consolidation calculation math reuses the
//! landed domain port
//! (`crate::domain::calculation_methods::consolidation`); the
//! retained-source computation (registrations, periods, lines,
//! intercompany eliminations, acquisition eliminations and owned
//! adjustments) mirrors `source()` in the TS application port.
//!
//! Write shape: the TS commit steps ride the collaboration kinds
//! `finance_group_edition_prepare` /
//! `finance_group_edition_supersede` /
//! `finance_group_edition_decide`
//! (`notification_statement.rs` statement SQL), which are NOT in
//! the finance owner-write allow-list. Every write therefore
//! executes here with typed binds on the caller's unit using the
//! exact statement SQL, and the workflow receipt envelope is
//! committed through the admitted `finance_command_receipt` kind
//! with the retained TS `nativeFinanceCommit` values
//! `[operation, recordId, version, userId, now, command, receipt,
//! key]` (landed C2/C3/C4 shape). The prepare binds carry
//! `content_json`, the retained `source_json` evidence (which
//! embeds every source line and crosses the owner-write
//! validator's 8 KiB per-value bound, `MAX_VALUE_BYTES`, for any
//! real book), `result_json` and the CSV `export_content`, so
//! typed binds are the only sound channel. Record id is the TS
//! key-derived `group-edition-{key}`. Replay reads
//! `command_receipts` first: prepare recomputes the retained
//! fingerprint (SHA-256 of the canonical actor/operation/record/
//! input JSON) with the stored record id, and decide binds the
//! target id, so a key replayed across the TS/Rust cutover fails
//! closed 409 unless the fingerprint projections match (lead
//! probe decides). Composition owns the session, the
//! `finance.write`/`finance.approve` permissions, the Holding
//! scope and every purchase decision (actor Company's
//! `finance.advanced` settle-existing plus each source Company's
//! `finance.accounting` history; see [`FinanceGroupEditionCommandFacts`]);
//! this module rechecks the decided facts, the company tool gate
//! and the retained guard conditions through its row reads, and
//! never mints authority.
use super::company_money_read::company_currency_scales;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::money_snapshot::money_snapshot_scale;
use super::native_finance_read_sql::{
    read_statement, FINANCE_RD_COMPANY_TOOL_ENABLED, FINANCE_RD_GROUP_EDITION_CONTENT,
    FINANCE_RD_GROUP_EDITION_OWNERSHIP, FINANCE_RD_GROUP_EDITION_POINT,
    FINANCE_RD_GROUP_EDITION_SOURCE_ACQUISITION,
    FINANCE_RD_GROUP_EDITION_SOURCE_LINES, FINANCE_RD_GROUP_EDITION_SOURCE_PAIR,
    FINANCE_RD_GROUP_EDITION_SOURCE_PERIODS, FINANCE_RD_GROUP_ENTITY_HOLDING_COMPANY,
    FINANCE_RD_INTERCOMPANY_PAIR_LINES, RD_GROUP_EDITION_SOURCE_CALC,
    RD_GROUP_EDITION_SOURCE_CALC_CURRENCY, RD_GROUP_EDITION_SOURCE_OWNERSHIP,
    RD_GROUP_EDITION_SOURCE_REGISTRATION, RD_INTERCOMPANY_JOURNAL_POSTED,
};
use crate::application::finance_owner_write::{execute_command, OwnerWriteRepository};
use crate::domain::calculation_methods::{
    consolidation, ConsolidationInput, ConsolidationResult,
};
use crate::domain::money::{decimal_to_units, half_away, units_to_decimal};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use num_bigint::BigInt;
use num_traits::Signed;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const TOOL: &str = "group_reporting";
const PREPARE_OPERATION: &str = "finance.group-edition.prepare";
const MAX_SOURCE_LINES: usize = 100_000;

/// One group account definition (`groupAccount` in
/// `domain/finance-group-editions.ts`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GroupAccountInput {
    pub code: String,
    pub name: String,
    pub category: String,
}

/// One selected entity book of `groupReportEditionSchema`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupEntityInput {
    pub company_id: String,
    pub chart_id: String,
    pub period_ids: Vec<String>,
    /// `method` carries the schema default (`full`) in the
    /// prepared form; the raw form keeps it optional.
    pub method: Option<String>,
}

/// One account mapping of `groupReportEditionSchema.mappings`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GroupMappingInput {
    pub account_id: String,
    pub group: GroupAccountInput,
    pub fx_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub historical_rate: Option<String>,
}

/// One presentation-currency rate row.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GroupRateInput {
    pub currency: String,
    pub current: String,
    pub average: String,
}

/// One acquisition elimination definition.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GroupAcquisitionEliminationInput {
    pub acquisition_id: String,
    pub investment_account_id: String,
    pub goodwill: GroupAccountInput,
    pub nci: GroupAccountInput,
    pub bargain_purchase: GroupAccountInput,
}

/// One owned consolidation adjustment definition.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GroupAdjustmentInput {
    pub calculation_run_id: String,
    pub ownership_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquisition_id: Option<String>,
    pub output: String,
    pub debit: GroupAccountInput,
    pub credit: GroupAccountInput,
    /// Carries the schema default (`0.00`) in the prepared form.
    #[serde(default = "default_existing_balance")]
    pub existing_debit_balance: String,
}

fn default_existing_balance() -> String {
    "0.00".to_owned()
}

/// Exact browser request shape of `groupReportEditionSchema`
/// (`domain/finance-group-editions.ts`), before default
/// materialization. Unknown keys are ignored (Zod strips them);
/// the HTTP layer requires every non-defaulted key.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupEditionInput {
    pub start_date: String,
    pub end_date: String,
    pub currency: String,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub entities: Vec<GroupEntityInput>,
    pub mappings: Vec<GroupMappingInput>,
    pub rates: Vec<GroupRateInput>,
    pub intercompany_pair_ids: Vec<String>,
    pub acquisition_eliminations: Vec<GroupAcquisitionEliminationInput>,
    pub adjustments: Vec<GroupAdjustmentInput>,
    pub reason: String,
}

/// Exact browser request shape of `groupReportDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupEditionDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Validated entity facts: schema-defaulted method materialized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedEntity {
    pub company_id: String,
    pub chart_id: String,
    pub period_ids: Vec<String>,
    pub method: String,
}

impl PreparedEntity {
    fn to_input(&self) -> GroupEntityInput {
        GroupEntityInput {
            company_id: self.company_id.clone(),
            chart_id: self.chart_id.clone(),
            period_ids: self.period_ids.clone(),
            method: Some(self.method.clone()),
        }
    }
}

/// Validated edition facts: the Zod output shape (defaults
/// materialized, currencies upper-cased, names/reason trimmed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedEdition {
    pub start_date: String,
    pub end_date: String,
    pub currency: String,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub entities: Vec<PreparedEntity>,
    pub mappings: Vec<GroupMappingInput>,
    pub rates: Vec<GroupRateInput>,
    pub intercompany_pair_ids: Vec<String>,
    pub acquisition_eliminations: Vec<GroupAcquisitionEliminationInput>,
    pub adjustments: Vec<GroupAdjustmentInput>,
    pub reason: String,
}

/// Validated decision facts: trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedDecision {
    pub expected_version: i64,
    pub reason: String,
}

/// Prepare result retained by the TS edition commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PreparedGroupEditionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "sourceHash")]
    pub source_hash: String,
}

/// Decide result retained by the TS edition commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DecidedGroupEditionResult {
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
pub struct FinanceGroupEditionCommandActor {
    pub holding_id: String,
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

/// Facts composition already proved inside the Holding unit: the
/// `finance.write` / `finance.approve` grants, the Holding scope
/// (`assignment.scope_kind == Holding`, the TS
/// `actor.scope.kind !== "holding"` gate), the actor Company's
/// `finance.advanced` settle-existing purchase (the TS
/// `withFinancePurchasedCommand` wrapper capability), and the
/// source-Company history grants (each source Company's
/// `finance.accounting` at history purpose, the TS
/// `companyPurchases` scopes). `history_companies` is the deduped
/// granted source set in first-seen order; the owner rechecks
/// membership at every registration/pair read and at the
/// enforced point read, mirroring `requireGroupCompanyHistory`,
/// the pair-source history checks and the enforced
/// `finance_rd_group_edition_point_enforced` visibility. When
/// package enforcement is disabled every purchase fact is
/// ignored, exactly like the TS boundary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FinanceGroupEditionCommandFacts {
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
    pub holding_scoped: bool,
    pub advanced_purchased: bool,
    pub source_purchased: bool,
    pub history_companies: Vec<String>,
    pub enforcement_disabled: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_GROUP_EDITION_COMMAND_UNAVAILABLE",
        "The group edition command is unavailable.",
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

fn not_found(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::NotFound, code, message).into()
}

fn holding_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "HOLDING_FINANCE_REQUIRED",
        "Group reporting requires Holding Finance authority.",
    )
    .into()
}

fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn tool_disabled() -> Error {
    conflict(
        "FINANCE_TOOL_DISABLED",
        "Enable this Company tool in Finance setup before preparing new work.",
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

/// Snapshot lock for the tables the group-edition commands read
/// and write. Shared mode matches the sibling owner commands;
/// the serializable unit plus this lock retire the TS guard
/// races. The edition table itself is included so supersede and
/// decide serialize against concurrent prepares/decides.
pub async fn lock_finance_group_edition_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_group_report_editions,finance_group_entities,finance_charts,finance_periods,finance_journals,finance_journal_lines,finance_accounts,finance_intercompany_document_pairs,finance_acquisitions,finance_ownership_interests,finance_calculation_runs,finance_company_tools IN SHARE MODE",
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

fn non_empty(value: &str) -> bool {
    !value.is_empty()
}

/// `groupCode`: `^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$` (ASCII, so
/// UTF-16 units and chars coincide).
fn valid_group_code(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    value.chars().count() <= 80
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

/// The TS `rate` schema: `^\d+(\.\d{1,6})?$` and units > 0.
fn valid_rate(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    if let Some(fraction) = fraction
        && (fraction.is_empty()
            || fraction.chars().count() > 6
            || !fraction.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return false;
        }
    decimal_to_units(value, 6).is_ok_and(|units| units > BigInt::from(0))
}

/// `existingDebitBalance`: `^-?\d+(\.\d{1,2})?$`.
fn valid_existing_balance(value: &str) -> bool {
    let body = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = match body.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (body, None),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    match fraction {
        None => true,
        Some(fraction) => {
            !fraction.is_empty()
                && fraction.chars().count() <= 2
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

fn validation_failed() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Review the group reporting edition.",
    )
}

const CATEGORIES: [&str; 7] = [
    "asset",
    "liability",
    "equity",
    "revenue",
    "expense",
    "other_income",
    "other_expense",
];

fn validate_account(
    account: &GroupAccountInput,
) -> Result<GroupAccountInput, BusinessError> {
    if !valid_group_code(&account.code)
        || !CATEGORIES.contains(&account.category.as_str())
    {
        return Err(validation_failed());
    }
    let name = trimmed_in_range(&account.name, 1, 200).ok_or_else(validation_failed)?;
    Ok(GroupAccountInput {
        code: account.code.clone(),
        name,
        category: account.category.clone(),
    })
}

fn validate_currency(value: &str) -> Result<String, BusinessError> {
    if utf16_len(value) != 3 {
        return Err(validation_failed());
    }
    Ok(value.to_uppercase())
}

fn optional_id(value: &Option<String>) -> Result<Option<String>, BusinessError> {
    match value {
        Some(id) if id.is_empty() => Err(validation_failed()),
        other => Ok(other.clone()),
    }
}

/// Mirror `groupReportEditionSchema` (including its
/// `superRefine` duplicate/interval checks) and materialize the
/// Zod defaults and transforms. The parent/version pairing is an
/// evidence check in `prepare`, not schema.
pub fn validate_edition_input(
    input: &GroupEditionInput,
) -> Result<PreparedEdition, BusinessError> {
    if !valid_date(&input.start_date) || !valid_date(&input.end_date) {
        return Err(validation_failed());
    }
    let currency = validate_currency(&input.currency)?;
    let parent_id = optional_id(&input.parent_id)?;
    if let Some(version) = input.parent_version
        && version < 1 {
            return Err(validation_failed());
        }
    if !(2..=20).contains(&input.entities.len()) {
        return Err(validation_failed());
    }
    let mut entities = Vec::with_capacity(input.entities.len());
    for entity in &input.entities {
        if !non_empty(&entity.company_id)
            || !non_empty(&entity.chart_id)
            || !(1..=24).contains(&entity.period_ids.len())
            || !entity.period_ids.iter().all(|id| non_empty(id))
        {
            return Err(validation_failed());
        }
        let method = match entity.method.as_deref() {
            None | Some("full") => "full".to_owned(),
            Some("equity") => "equity".to_owned(),
            Some(_) => return Err(validation_failed()),
        };
        entities.push(PreparedEntity {
            company_id: entity.company_id.clone(),
            chart_id: entity.chart_id.clone(),
            period_ids: entity.period_ids.clone(),
            method,
        });
    }
    if !(1..=10_000).contains(&input.mappings.len()) {
        return Err(validation_failed());
    }
    let mut mappings = Vec::with_capacity(input.mappings.len());
    for mapping in &input.mappings {
        if !non_empty(&mapping.account_id)
            || !matches!(mapping.fx_type.as_str(), "current" | "average" | "historical")
        {
            return Err(validation_failed());
        }
        if let Some(rate) = &mapping.historical_rate
            && !valid_rate(rate) {
                return Err(validation_failed());
            }
        mappings.push(GroupMappingInput {
            account_id: mapping.account_id.clone(),
            group: validate_account(&mapping.group)?,
            fx_type: mapping.fx_type.clone(),
            historical_rate: mapping.historical_rate.clone(),
        });
    }
    if input.rates.len() > 50 {
        return Err(validation_failed());
    }
    let mut rates = Vec::with_capacity(input.rates.len());
    for rate in &input.rates {
        if !valid_rate(&rate.current) || !valid_rate(&rate.average) {
            return Err(validation_failed());
        }
        rates.push(GroupRateInput {
            currency: validate_currency(&rate.currency)?,
            current: rate.current.clone(),
            average: rate.average.clone(),
        });
    }
    if input.intercompany_pair_ids.len() > 500
        || !input.intercompany_pair_ids.iter().all(|id| non_empty(id))
    {
        return Err(validation_failed());
    }
    if input.acquisition_eliminations.len() > 20 {
        return Err(validation_failed());
    }
    let mut acquisition_eliminations =
        Vec::with_capacity(input.acquisition_eliminations.len());
    for elimination in &input.acquisition_eliminations {
        if !non_empty(&elimination.acquisition_id)
            || !non_empty(&elimination.investment_account_id)
        {
            return Err(validation_failed());
        }
        acquisition_eliminations.push(GroupAcquisitionEliminationInput {
            acquisition_id: elimination.acquisition_id.clone(),
            investment_account_id: elimination.investment_account_id.clone(),
            goodwill: validate_account(&elimination.goodwill)?,
            nci: validate_account(&elimination.nci)?,
            bargain_purchase: validate_account(&elimination.bargain_purchase)?,
        });
    }
    if input.adjustments.len() > 100 {
        return Err(validation_failed());
    }
    let mut adjustments = Vec::with_capacity(input.adjustments.len());
    for adjustment in &input.adjustments {
        if !non_empty(&adjustment.calculation_run_id)
            || !non_empty(&adjustment.ownership_id)
            || !matches!(
                adjustment.output.as_str(),
                "goodwill"
                    | "bargainPurchase"
                    | "nciClosing"
                    | "nciProfitShare"
                    | "equityMethodClosing"
            )
        {
            return Err(validation_failed());
        }
        if let Some(acquisition_id) = &adjustment.acquisition_id
            && acquisition_id.is_empty() {
                return Err(validation_failed());
            }
        if !valid_existing_balance(&adjustment.existing_debit_balance) {
            return Err(validation_failed());
        }
        adjustments.push(GroupAdjustmentInput {
            calculation_run_id: adjustment.calculation_run_id.clone(),
            ownership_id: adjustment.ownership_id.clone(),
            acquisition_id: adjustment.acquisition_id.clone(),
            output: adjustment.output.clone(),
            debit: validate_account(&adjustment.debit)?,
            credit: validate_account(&adjustment.credit)?,
            existing_debit_balance: adjustment.existing_debit_balance.clone(),
        });
    }
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(validation_failed)?;
    // `superRefine` checks, in the TS order.
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for id in &input.intercompany_pair_ids {
        if !seen.insert(id.as_str()) {
            return Err(validation_failed());
        }
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for elimination in &acquisition_eliminations {
        if !seen.insert(elimination.acquisition_id.as_str()) {
            return Err(validation_failed());
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for adjustment in &adjustments {
        if !seen.insert(format!("{}:{}", adjustment.ownership_id, adjustment.output)) {
            return Err(validation_failed());
        }
    }
    if input.start_date > input.end_date {
        return Err(validation_failed());
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for entity in &entities {
        if !seen.insert(entity.company_id.as_str()) {
            return Err(validation_failed());
        }
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for mapping in &mappings {
        if !seen.insert(mapping.account_id.as_str()) {
            return Err(validation_failed());
        }
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for rate in &rates {
        if !seen.insert(rate.currency.as_str()) {
            return Err(validation_failed());
        }
    }
    Ok(PreparedEdition {
        start_date: input.start_date.clone(),
        end_date: input.end_date.clone(),
        currency,
        parent_id,
        parent_version: input.parent_version,
        entities,
        mappings,
        rates,
        intercompany_pair_ids: input.intercompany_pair_ids.clone(),
        acquisition_eliminations,
        adjustments,
        reason,
    })
}

/// Mirror `groupReportDecisionSchema`: a positive expected
/// version and a trimmed reason of 3..=2000 UTF-16 units.
pub fn validate_decision_input(
    input: &GroupEditionDecisionInput,
) -> Result<PreparedDecision, BusinessError> {
    let reason = trimmed_in_range(&input.reason, 3, 2000).ok_or_else(|| {
        BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the group reporting decision.",
        )
    })?;
    if input.expected_version < 1 {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Review the group reporting decision.",
        ));
    }
    Ok(PreparedDecision {
        expected_version: input.expected_version,
        reason,
    })
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_ref()
        .map_or_else(|| "null".to_owned(), |text| json_string(text))
}

fn account_json(account: &GroupAccountInput) -> String {
    format!(
        "{{\"code\":{},\"name\":{},\"category\":{}}}",
        json_string(&account.code),
        json_string(&account.name),
        json_string(&account.category)
    )
}

/// Canonical stored/fingerprint JSON of the parsed edition input,
/// in Zod schema key order (absent optionals omitted, exactly like
/// `JSON.stringify` over the Zod output; defaults materialized).
fn edition_input_json(prepared: &PreparedEdition) -> String {
    let mut out = String::from("{");
    let push = |out: &mut String, first: &mut bool, key: &str, raw: String| {
        if !*first {
            out.push(',');
        }
        *first = false;
        out.push_str(&json_string(key));
        out.push(':');
        out.push_str(&raw);
    };
    let mut first = true;
    push(&mut out, &mut first, "startDate", json_string(&prepared.start_date));
    push(&mut out, &mut first, "endDate", json_string(&prepared.end_date));
    push(&mut out, &mut first, "currency", json_string(&prepared.currency));
    if let Some(value) = &prepared.parent_id {
        push(&mut out, &mut first, "parentId", json_string(value));
    }
    if let Some(value) = prepared.parent_version {
        push(&mut out, &mut first, "parentVersion", value.to_string());
    }
    let entities: Vec<String> = prepared
        .entities
        .iter()
        .map(|entity| {
            let entity = entity.to_input();
            format!(
                "{{\"companyId\":{},\"chartId\":{},\"periodIds\":{},\"method\":{}}}",
                json_string(&entity.company_id),
                json_string(&entity.chart_id),
                serde_json::to_string(&entity.period_ids).unwrap_or_else(|_| "[]".into()),
                json_string(entity.method.as_deref().unwrap_or("full")),
            )
        })
        .collect();
    push(&mut out, &mut first, "entities", format!("[{}]", entities.join(",")));
    let mappings: Vec<String> = prepared
        .mappings
        .iter()
        .map(|mapping| {
            let mut text = format!(
                "{{\"accountId\":{},\"group\":{},\"fxType\":{}",
                json_string(&mapping.account_id),
                account_json(&mapping.group),
                json_string(&mapping.fx_type),
            );
            if let Some(rate) = &mapping.historical_rate {
                text.push_str(&format!("\"historicalRate\":{}", json_string(rate)));
            }
            text.push('}');
            text
        })
        .collect();
    push(&mut out, &mut first, "mappings", format!("[{}]", mappings.join(",")));
    let rates: Vec<String> = prepared
        .rates
        .iter()
        .map(|rate| {
            format!(
                "{{\"currency\":{},\"current\":{},\"average\":{}}}",
                json_string(&rate.currency),
                json_string(&rate.current),
                json_string(&rate.average),
            )
        })
        .collect();
    push(&mut out, &mut first, "rates", format!("[{}]", rates.join(",")));
    push(
        &mut out,
        &mut first,
        "intercompanyPairIds",
        serde_json::to_string(&prepared.intercompany_pair_ids)
            .unwrap_or_else(|_| "[]".into()),
    );
    let eliminations: Vec<String> = prepared
        .acquisition_eliminations
        .iter()
        .map(|elimination| {
            format!(
                "{{\"acquisitionId\":{},\"investmentAccountId\":{},\"goodwill\":{},\"nci\":{},\"bargainPurchase\":{}}}",
                json_string(&elimination.acquisition_id),
                json_string(&elimination.investment_account_id),
                account_json(&elimination.goodwill),
                account_json(&elimination.nci),
                account_json(&elimination.bargain_purchase),
            )
        })
        .collect();
    push(
        &mut out,
        &mut first,
        "acquisitionEliminations",
        format!("[{}]", eliminations.join(",")),
    );
    let adjustments: Vec<String> = prepared
        .adjustments
        .iter()
        .map(|adjustment| {
            let mut text = format!(
                "{{\"calculationRunId\":{},\"ownershipId\":{}",
                json_string(&adjustment.calculation_run_id),
                json_string(&adjustment.ownership_id),
            );
            if let Some(acquisition_id) = &adjustment.acquisition_id {
                text.push_str(&format!(
                    ",\"acquisitionId\":{}",
                    json_string(acquisition_id)
                ));
            }
            text.push_str(&format!(
                ",\"output\":{},\"debit\":{},\"credit\":{},\"existingDebitBalance\":{}}}",
                json_string(&adjustment.output),
                account_json(&adjustment.debit),
                account_json(&adjustment.credit),
                json_string(&adjustment.existing_debit_balance),
            ));
            text
        })
        .collect();
    push(
        &mut out,
        &mut first,
        "adjustments",
        format!("[{}]", adjustments.join(",")),
    );
    push(&mut out, &mut first, "reason", json_string(&prepared.reason));
    out.push('}');
    out
}

fn decision_input_json(decision: &PreparedDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason)
    )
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
    actor: &FinanceGroupEditionCommandActor,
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
fn authority_value(actor: &FinanceGroupEditionCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceGroupEditionCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled
        && !(facts.advanced_purchased && facts.source_purchased)
    {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_write(facts: &FinanceGroupEditionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_write_permission {
        return Err(permission_required());
    }
    if !facts.holding_scoped {
        return Err(holding_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceGroupEditionCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    if !facts.holding_scoped {
        return Err(holding_required());
    }
    Ok(())
}

/// TS `requireGroupCompanyHistory` recheck: an enforced source
/// Company outside the composition-granted history set fails the
/// purchased-capability check with the retained package error.
fn require_history(
    facts: &FinanceGroupEditionCommandFacts,
    company: &str,
) -> Result<(), Error> {
    if !facts.enforcement_disabled
        && !facts.history_companies.iter().any(|id| id == company)
    {
        return Err(package_required());
    }
    Ok(())
}

/// TS `samePerson`: the preparer, or any linked person user id.
fn same_person(actor: &FinanceGroupEditionCommandActor, prepared_by: &str) -> bool {
    actor.user_id == prepared_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == prepared_by)
}

fn actor_coherent(actor: &FinanceGroupEditionCommandActor) -> bool {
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

/// Prepare replay (TS `replayCommand` port): a stored receipt is
/// verified with its own record id; a miss returns `None`.
async fn replay_stored(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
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
/// binds the target record id the caller is deciding.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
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

struct Receipt<'a, T> {
    operation: &'a str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    command: &'a CommandKey,
    now: i64,
    result: &'a T,
}

/// Commit the workflow receipt envelope on the caller's unit
/// through the admitted `finance_command_receipt` kind, with the
/// retained TS `nativeFinanceCommit` values. The business writes
/// already executed on this unit share its transaction, so
/// receipt and effects commit or roll back together.
async fn commit_receipt<T>(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    receipt: Receipt<'_, T>,
) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let Receipt {
        operation,
        record_id,
        version,
        request_hash,
        command,
        now,
        result,
    } = receipt;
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

/// Renumber plan `?` placeholders to Postgres `$n` (same rewrite
/// as the sibling owner reads; these plans carry no `?` in
/// literals).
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

async fn require_two_decimal_scale(
    c: &mut PgConnection,
    company: &str,
    currency: &str,
) -> Result<(), Error> {
    let scales = company_currency_scales(c, company).await?;
    let configured = scales.get(currency).copied();
    let scale = money_snapshot_scale(currency, configured).map_err(|_| {
        invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Use a configured ISO currency scale.",
        )
    })?;
    if scale != 2 {
        return Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        ));
    }
    Ok(())
}

async fn require_tool(c: &mut PgConnection, company: &str) -> Result<(), Error> {
    let sql = plan_sql(FINANCE_RD_COMPANY_TOOL_ENABLED, 2).await?;
    let exists = sqlx::query_scalar::<_, Option<i32>>(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(TOOL)
        .fetch_optional(&mut *c)
        .await?;
    if exists.is_none() {
        return Err(tool_disabled());
    }
    Ok(())
}

fn units_of(value: &str, scale: u8) -> Result<BigInt, Error> {
    decimal_to_units(value, scale).map_err(|_| unavailable())
}

fn decimal_of(units: &BigInt) -> Result<String, Error> {
    units_to_decimal(units, 2).map_err(|_| unavailable())
}

/// TS `convert(amount, fx)`: `halfAway(amount * fx, 1000000)`.
fn convert_minor(amount: &BigInt, fx_micros: &BigInt) -> Result<BigInt, Error> {
    half_away(&(amount * fx_micros), &BigInt::from(1_000_000)).map_err(|_| unavailable())
}

fn minor_bigint(value: &Value, key: &str) -> Result<BigInt, Error> {
    vint(value, key).map(BigInt::from)
}

/// Execute a plan as generic JSON rows (`to_jsonb` projection,
/// sibling workspace-read pattern): `SELECT *` evidence plans
/// keep every column the retained TS GET consumers read, in
/// projection form. Binds are all text (or null).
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
    let rows = statement.fetch_all(&mut *c).await?;
    rows.into_iter()
        .map(|text| serde_json::from_str(&text).map_err(|_| unavailable()))
        .collect()
}

async fn json_first(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Option<Value>, Error> {
    Ok(json_rows(c, kind, binds).await?.into_iter().next())
}

fn vstr(value: &Value, key: &str) -> Result<String, Error> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

fn vopt_str(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn vint(value: &Value, key: &str) -> Result<i64, Error> {
    match value.get(key) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|u| i64::try_from(u).ok()))
            .ok_or_else(unavailable),
        Some(Value::String(text)) => text.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

/// TS `String(value)` for the scalar shapes stored calculation
/// inputs carry (validated decimal strings and integer bps);
/// `None` for shapes the TS port would fail on downstream.
fn ts_scalar(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::Bool(flag)) => Some(flag.to_string()),
        _ => None,
    }
}

/// Strip insignificant whitespace outside string literals: the
/// stored engine `input_json` is already the JS
/// `JSON.stringify` output, so this reproduces the JS
/// re-stringify the retained hash recomputation performs.
fn strip_json_ws(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for ch in text.chars() {
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_string = true;
                out.push(ch);
            }
            ch if ch.is_whitespace() => {}
            ch => out.push(ch),
        }
    }
    out
}

/// TS domain `capturedFiscalClose`: the plan's computed flag or
/// a fiscal-close journal source type.
fn captured_fiscal_close(line: &LineRow) -> bool {
    line.is_fiscal_close == 1 || line.source_type == "fiscal_close"
}

fn profit_category(category: &str) -> bool {
    matches!(category, "revenue" | "expense" | "other_income" | "other_expense")
}

/// The calendar day after a `YYYY-MM-DD` date (the TS
/// `Date.parse + 86400000` period-contiguity step).
fn next_day(value: &str) -> Option<String> {
    let year: i64 = value.get(0..4)?.parse().ok()?;
    let month: u32 = value.get(5..7)?.parse().ok()?;
    let day: u32 = value.get(8..10)?.parse().ok()?;
    // Howard Hinnant's days-from-civil / civil-from-days.
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = if shifted_year >= 0 {
        shifted_year
    } else {
        shifted_year - 399
    } / 400;
    let yoe = shifted_year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468 + 1;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// Port of the UI `financeCsv` serializer (headers and cells
/// always quoted, CRLF terminators, formula-prefix escaping).
fn finance_csv(headers: &[&str], rows: &[Vec<String>]) -> String {
    fn cell(text: &str) -> String {
        let trimmed = text.trim_start();
        let plain_number = {
            let body = trimmed.strip_prefix('-').unwrap_or(trimmed);
            let body = body.strip_prefix('+').unwrap_or(body);
            let mut parts = body.splitn(2, '.');
            let whole = parts.next().unwrap_or("");
            let fraction = parts.next();
            !whole.is_empty()
                && whole.bytes().all(|b| b.is_ascii_digit())
                && fraction
                    .is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
                && parts.next().is_none()
        };
        let escape = text.starts_with(['=', '+', '@', '\t', '\r'])
            || trimmed.starts_with(['=', '+', '@'])
            || (trimmed.starts_with('-') && !plain_number);
        let text = if escape {
            format!("'{text}")
        } else {
            text.to_owned()
        };
        format!("\"{}\"", text.replace('"', "\"\""))
    }
    let mut lines: Vec<String> = Vec::with_capacity(rows.len() + 1);
    lines.push(headers.iter().map(|h| cell(h)).collect::<Vec<_>>().join(","));
    for row in rows {
        lines.push(row.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
    }
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    out
}

struct RegistrationRow {
    base_currency: String,
    chart_status: String,
    functional_currency: String,
}

/// One retained source line (plan projection, PG column names).
#[derive(Clone, Debug, Serialize)]
struct LineRow {
    id: String,
    account_id: String,
    debit_minor: i64,
    credit_minor: i64,
    base_debit_minor: i64,
    base_credit_minor: i64,
    dimension_json: String,
    journal_id: String,
    #[serde(rename = "version")]
    journal_version: i64,
    entry_date: String,
    #[serde(rename = "status")]
    journal_status: String,
    source_type: String,
    // The plan computes this CASE as a PG integer (INT4).
    is_fiscal_close: i32,
    source_id: Option<String>,
    currency: String,
    memo: String,
    code: String,
    name: String,
    category: String,
    account_version: i64,
}

struct EditionRow {
    id: String,
    parent_id: Option<String>,
    root_id: String,
    edition: i64,
    start_date: String,
    end_date: String,
    currency: String,
    version: i64,
    status: String,
    content_json: String,
    source_hash: String,
    prepared_by: String,
}

struct CalcRow {
    input_json: String,
    result_json: String,
    source_hash: String,
    policy_id: Option<String>,
    policy_version: i64,
    currency: String,
    currency_scale: i64,
}

async fn read_registration(
    c: &mut PgConnection,
    facts: &FinanceGroupEditionCommandFacts,
    holding: &str,
    company: &str,
    chart_id: &str,
) -> Result<Option<(RegistrationRow, Value)>, Error> {
    // TS `readSourceRegistration` runs the history check first.
    require_history(facts, company)?;
    let value = json_first(
        c,
        RD_GROUP_EDITION_SOURCE_REGISTRATION,
        &[Some(holding), Some(company), Some(chart_id)],
    )
    .await?;
    value
        .map(|value| {
            Ok((
                RegistrationRow {
                    base_currency: vstr(&value, "base_currency")?,
                    chart_status: vstr(&value, "chart_status")?,
                    functional_currency: vstr(&value, "functional_currency")?,
                },
                value,
            ))
        })
        .transpose()
}

async fn read_periods(
    c: &mut PgConnection,
    company: &str,
    period_ids_csv: &str,
) -> Result<Vec<Value>, Error> {
    json_rows(
        c,
        FINANCE_RD_GROUP_EDITION_SOURCE_PERIODS,
        &[Some(company), Some(period_ids_csv)],
    )
    .await
}

async fn read_source_lines(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    end_date: &str,
) -> Result<Vec<LineRow>, Error> {
    let sql = plan_sql(FINANCE_RD_GROUP_EDITION_SOURCE_LINES, 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart_id)
        .bind(end_date)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(LineRow {
                id: row.try_get("id")?,
                account_id: row.try_get("account_id")?,
                debit_minor: row.try_get("debit_minor")?,
                credit_minor: row.try_get("credit_minor")?,
                base_debit_minor: row.try_get("base_debit_minor")?,
                base_credit_minor: row.try_get("base_credit_minor")?,
                dimension_json: row.try_get("dimension_json")?,
                journal_id: row.try_get("journal_id")?,
                journal_version: row.try_get("version")?,
                entry_date: row.try_get("entry_date")?,
                journal_status: row.try_get("status")?,
                source_type: row.try_get("source_type")?,
                is_fiscal_close: row.try_get("is_fiscal_close")?,
                source_id: row.try_get("source_id")?,
                currency: row.try_get("currency")?,
                memo: row.try_get("memo")?,
                code: row.try_get("code")?,
                name: row.try_get("name")?,
                category: row.try_get("category")?,
                account_version: row.try_get("account_version")?,
            })
        })
        .collect()
}

async fn read_edition_point(
    c: &mut PgConnection,
    id: &str,
    holding: &str,
    company: &str,
) -> Result<Option<EditionRow>, Error> {
    let sql = plan_sql(FINANCE_RD_GROUP_EDITION_POINT, 3).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(holding)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(EditionRow {
            id: row.try_get("id")?,
            parent_id: row.try_get("parent_id")?,
            root_id: row.try_get("root_id")?,
            edition: row.try_get("edition")?,
            start_date: row.try_get("start_date")?,
            end_date: row.try_get("end_date")?,
            currency: row.try_get("currency")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            content_json: row.try_get("content_json")?,
            source_hash: row.try_get("source_hash")?,
            prepared_by: row.try_get("prepared_by")?,
        })
    })
    .transpose()
}

/// TS `get`: the retained edition point read, or 404
/// `GROUP_EDITION_NOT_FOUND`. In enforced mode the TS port
/// selects the history-filtered point plan, so an edition whose
/// retained entity Companies are not all history-granted is
/// invisible here; the draft rechecks the same predicate from
/// the parsed retained content against the granted set.
async fn get_edition(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    facts: &FinanceGroupEditionCommandFacts,
    id: &str,
) -> Result<EditionRow, Error> {
    let Some(row) = read_edition_point(c, id, &actor.holding_id, &actor.company_id).await?
    else {
        return Err(not_found(
            "GROUP_EDITION_NOT_FOUND",
            "Group reporting edition not found.",
        ));
    };
    if !facts.enforcement_disabled {
        // Enforced point-plan visibility: at least two retained
        // entity Companies, every one history-granted.
        let visible = serde_json::from_str::<Value>(&row.content_json)
            .ok()
            .and_then(|content| {
                let entities = content.get("entities")?.as_array()?;
                if entities.len() < 2 {
                    return None;
                }
                let mut companies = Vec::with_capacity(entities.len());
                for entity in entities {
                    companies.push(entity.get("companyId")?.as_str()?.to_owned());
                }
                Some(companies)
            })
            .is_some_and(|companies: Vec<String>| {
                companies
                    .iter()
                    .all(|company| facts.history_companies.iter().any(|id| id == company))
            });
        if !visible {
            return Err(conflict(
                "GROUP_EDITION_NOT_FOUND",
                "Group reporting edition not found.",
            ));
        }
    }
    Ok(row)
}

fn calc_row(value: &Value) -> Result<CalcRow, Error> {
    Ok(CalcRow {
        input_json: vstr(value, "input_json")?,
        result_json: vstr(value, "result_json")?,
        source_hash: vstr(value, "source_hash")?,
        policy_id: vopt_str(value, "policy_id"),
        policy_version: vint(value, "policy_version")?,
        currency: vstr(value, "currency")?,
        currency_scale: vint(value, "currency_scale")?,
    })
}

async fn read_calc(
    c: &mut PgConnection,
    calculation_run_id: Option<&str>,
    holding: &str,
    company: &str,
) -> Result<Option<Value>, Error> {
    json_first(
        c,
        RD_GROUP_EDITION_SOURCE_CALC,
        &[calculation_run_id, Some(holding), Some(company)],
    )
    .await
}

async fn read_calc_currency(
    c: &mut PgConnection,
    calculation_run_id: &str,
    holding: &str,
    company: &str,
    currency: &str,
) -> Result<Option<Value>, Error> {
    json_first(
        c,
        RD_GROUP_EDITION_SOURCE_CALC_CURRENCY,
        &[Some(calculation_run_id), Some(holding), Some(company), Some(currency)],
    )
    .await
}

/// Recompute the retained consolidation calculation over a
/// stored run row: TS `calculateFinance("consolidation", data, 2)`
/// through the landed domain port, the stored-result byte
/// comparison, and the engine source hash
/// `sha256({kind, input, policyId, policyVersion, currency,
/// scale})` the TS engine still mints. The hash render strips
/// whitespace from the stored `input_json` (itself the JS
/// stringify output), reproducing the JS re-stringify.
fn evaluate_consolidation(
    calc: &CalcRow,
) -> Result<(ConsolidationResult, String), Error> {
    let data: Value =
        serde_json::from_str(&calc.input_json).map_err(|_| unavailable())?;
    let input: ConsolidationInput =
        serde_json::from_value(data).map_err(|_| unavailable())?;
    let result = consolidation(&input, 2).map_err(|_| unavailable())?;
    let _result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
    let hash = sha256_hex(&format!(
        "{{\"kind\":\"consolidation\",\"input\":{},\"policyId\":{},\"policyVersion\":{},\"currency\":{},\"scale\":{}}}",
        strip_json_ws(&calc.input_json),
        optional_string(&calc.policy_id),
        calc.policy_version,
        json_string(&calc.currency),
        calc.currency_scale,
    ));
    Ok((result, hash))
}

/// One side of `intercompanyPairSchema`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct PairSide {
    company_id: String,
    journal_id: String,
    account_id: String,
}

/// Stored pair definition (`intercompanyPairSchema` output).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct PairDefinition {
    reference: String,
    source: PairSide,
    target: PairSide,
    currency: String,
    amount: String,
    reason: String,
}

/// Validate a stored pair definition with the retained schema
/// checks. The TS port throws its schema error here; the draft
/// fails closed unavailable for malformed retained evidence
/// (lead probe captures the TS surface).
fn validate_pair_definition(definition: &PairDefinition) -> Result<(), Error> {
    let reference = trimmed_in_range(&definition.reference, 2, 200);
    let reason = trimmed_in_range(&definition.reason, 3, 2000);
    let amount_ok = {
        let body = &definition.amount;
        let (whole, fraction) = match body.split_once('.') {
            Some((whole, fraction)) => (whole, Some(fraction)),
            None => (body.as_str(), None),
        };
        !whole.is_empty()
            && whole.bytes().all(|b| b.is_ascii_digit())
            && fraction
                .is_none_or(|f| !f.is_empty() && f.chars().count() <= 2 && f.bytes().all(|b| b.is_ascii_digit()))
            && decimal_to_units(body, 2).is_ok_and(|units| units > BigInt::from(0))
    };
    if reference.is_none()
        || reason.is_none()
        || !amount_ok
        || utf16_len(&definition.currency) != 3
        || definition.source.company_id.is_empty()
        || definition.source.journal_id.is_empty()
        || definition.source.account_id.is_empty()
        || definition.target.company_id.is_empty()
        || definition.target.journal_id.is_empty()
        || definition.target.account_id.is_empty()
        || definition.source.company_id == definition.target.company_id
    {
        return Err(unavailable());
    }
    Ok(())
}

/// One side of retained pair proof evidence.
#[derive(Clone, Debug, Serialize)]
struct PairSideEvidence {
    entity: Value,
    journal: Value,
    lines: Vec<Value>,
    net: String,
}

struct PairProof {
    evidence: Vec<PairSideEvidence>,
    hash: String,
}

/// Port of the TS `intercompanyPairSource` (adapter history
/// checks first, then the application proof): both posted
/// documents exist, each signed account amount equals the pair
/// amount, the sides cancel, and both sides sit on the same
/// statement class. The proof hash covers the retained input
/// and evidence projections; byte parity with TS-minted pair
/// hashes is lead-probe territory (see the lane report).
async fn pair_source(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    facts: &FinanceGroupEditionCommandFacts,
    definition: &PairDefinition,
) -> Result<PairProof, Error> {
    let currency = definition.currency.to_uppercase();
    for side in [&definition.source, &definition.target] {
        require_history(facts, &side.company_id)?;
    }
    require_two_decimal_scale(c, &actor.company_id, &currency).await?;
    let expected_amount = units_of(&definition.amount, 2)?;
    let mut evidence: Vec<PairSideEvidence> = Vec::with_capacity(2);
    let mut nets: Vec<BigInt> = Vec::with_capacity(2);
    for side in [&definition.source, &definition.target] {
        let entity = json_first(
            c,
            FINANCE_RD_GROUP_ENTITY_HOLDING_COMPANY,
            &[Some(&actor.holding_id), Some(&side.company_id)],
        )
        .await?;
        let journal = json_first(
            c,
            RD_INTERCOMPANY_JOURNAL_POSTED,
            &[Some(&side.journal_id), Some(&side.company_id), Some(&currency)],
        )
        .await?;
        let lines = json_rows(
            c,
            FINANCE_RD_INTERCOMPANY_PAIR_LINES,
            &[Some(&side.journal_id), Some(&side.account_id), Some(&side.company_id)],
        )
        .await?;
        if entity.is_none() || journal.is_none() || lines.is_empty() {
            return Err(conflict(
                "INTERCOMPANY_POSTED_DOCUMENT_REQUIRED",
                "Select original posted document accounts from two active Group Companies in the same transaction currency.",
            ));
        }
        let mut net = BigInt::from(0);
        for line in &lines {
            net += minor_bigint(line, "debit_minor")? - minor_bigint(line, "credit_minor")?;
        }
        if net.clone().abs() != expected_amount {
            return Err(conflict(
                "INTERCOMPANY_DOCUMENT_AMOUNT_CHANGED",
                "Pair the complete signed account amount from each posted document.",
            ));
        }
        nets.push(net.clone());
        evidence.push(PairSideEvidence {
            entity: entity.unwrap(),
            journal: journal.unwrap(),
            lines,
            net: net.to_string(),
        });
    }
    if &nets[0] + &nets[1] != BigInt::from(0) {
        return Err(invalid(
            "INTERCOMPANY_DOCUMENT_DIRECTIONS",
            "The two posted document accounts must have equal opposite signed amounts.",
        ));
    }
    let categories: Vec<String> = evidence
        .iter()
        .map(|side| side.lines[0].get("category").and_then(Value::as_str).unwrap_or("").to_owned())
        .collect();
    let balance = categories
        .iter()
        .all(|category| matches!(category.as_str(), "asset" | "liability"));
    let profit = categories.iter().all(|category| profit_category(category));
    if !balance && !profit {
        return Err(invalid(
            "INTERCOMPANY_DOCUMENT_CATEGORIES",
            "Pair balance-sheet balances or income and expense documents within the same statement.",
        ));
    }
    let input_json = serde_json::to_string(definition).map_err(|_| unavailable())?;
    let evidence_json = serde_json::to_string(&evidence).map_err(|_| unavailable())?;
    let hash = sha256_hex(&format!(
        "{{\"input\":{input_json},\"evidence\":{evidence_json}}}"
    ));
    Ok(PairProof { evidence, hash })
}

/// One retained per-account balance of an entity evidence row.
#[derive(Clone, Debug, Serialize)]
struct AccountBalance {
    #[serde(rename = "accountId")]
    account_id: String,
    category: String,
    cumulative: String,
    interval: String,
}

/// Retained entity evidence (`source()` entity row): definition,
/// registration/period projections, retained lines, translated
/// profit and translated unbalance, per-account balances.
#[derive(Clone, Debug, Serialize)]
struct EntityEvidence {
    definition: GroupEntityInput,
    registration: Value,
    periods: Vec<Value>,
    lines: Vec<LineRow>,
    profit: String,
    #[serde(rename = "translatedUnbalance")]
    translated_unbalance: String,
    accounts: Vec<AccountBalance>,
}

/// One translated elimination line.
#[derive(Clone, Debug, Serialize)]
struct MoneyLine {
    account: GroupAccountInput,
    amount: String,
}

/// Retained intercompany elimination evidence.
#[derive(Clone, Debug, Serialize)]
struct EliminationEvidence {
    pair: Value,
    proof: Vec<PairSideEvidence>,
    lines: Vec<MoneyLine>,
}

/// One acquisition posting line.
#[derive(Clone, Debug, Serialize)]
struct PostingLine {
    account: GroupAccountInput,
    amount: String,
}

/// Retained acquisition elimination evidence.
#[derive(Clone, Debug, Serialize)]
struct AcquisitionEvidence {
    definition: GroupAcquisitionEliminationInput,
    acquisition: Value,
    ownership: Value,
    calculation: Value,
    postings: Vec<PostingLine>,
}

/// Retained owned-adjustment evidence. `acquisition` is always
/// null on the live paths: the TS goodwill/bargainPurchase
/// adjustment arm that binds one is unreachable (the loop throws
/// `GROUP_ACQUISITION_ELIMINATION_REQUIRED` for those outputs
/// first); the draft preserves that order and stores null.
#[derive(Clone, Debug, Serialize)]
struct AdjustmentEvidence {
    definition: GroupAdjustmentInput,
    calculation: Value,
    ownership: Value,
    acquisition: Value,
    amount: String,
}

/// Retained source evidence (`source_json`): the TS
/// `{entities, adjustments, eliminations, acquisitions}` shape.
#[derive(Clone, Debug, Serialize)]
struct SourceEvidence {
    entities: Vec<EntityEvidence>,
    adjustments: Vec<AdjustmentEvidence>,
    eliminations: Vec<EliminationEvidence>,
    acquisitions: Vec<AcquisitionEvidence>,
}

/// One sorted statement row of the retained result.
#[derive(Clone, Debug, Serialize)]
struct MoneyRow {
    code: String,
    name: String,
    category: String,
    amount: String,
}

/// Retained computation result (`result_json`): the TS
/// `{currency, startDate, endDate, balanceSheet, profitAndLoss,
/// profit, profitAttribution}` shape, rows sorted by group code.
#[derive(Clone, Debug, Serialize)]
struct SourceResult {
    currency: String,
    #[serde(rename = "startDate")]
    start_date: String,
    #[serde(rename = "endDate")]
    end_date: String,
    #[serde(rename = "balanceSheet")]
    balance_sheet: Vec<MoneyRow>,
    #[serde(rename = "profitAndLoss")]
    profit_and_loss: Vec<MoneyRow>,
    profit: String,
    #[serde(rename = "profitAttribution")]
    profit_attribution: ProfitAttribution,
}

#[derive(Clone, Debug, Serialize)]
struct ProfitAttribution {
    parent: String,
    nci: String,
}

struct SourceOutcome {
    evidence: SourceEvidence,
    result: SourceResult,
    hash: String,
}

/// Mutable `source()` accumulation state: group-account
/// definitions and the cumulative/interval minor maps, with the
/// TS `register` conflict rule (`GROUP_ACCOUNT_CONFLICT`).
struct SourceState {
    definitions: BTreeMap<String, GroupAccountInput>,
    cumulative: BTreeMap<String, BigInt>,
    interval: BTreeMap<String, BigInt>,
}

impl SourceState {
    fn new() -> Self {
        Self {
            definitions: BTreeMap::new(),
            cumulative: BTreeMap::new(),
            interval: BTreeMap::new(),
        }
    }

    fn add_to(
        map: &mut BTreeMap<String, BigInt>,
        definitions: &mut BTreeMap<String, GroupAccountInput>,
        account: &GroupAccountInput,
        amount: BigInt,
    ) -> Result<(), Error> {
        // Register inline so the borrow checker keeps the TS
        // `add` (= register + accumulate) order per call site.
        if let Some(old) = definitions.get(&account.code)
            && old != account {
                return Err(invalid(
                    "GROUP_ACCOUNT_CONFLICT",
                    "Every group code must retain the same name and category.",
                ));
            }
        definitions.insert(account.code.clone(), account.clone());
        let entry = map.entry(account.code.clone()).or_insert_with(|| BigInt::from(0));
        *entry += amount;
        Ok(())
    }

    fn add_cumulative(
        &mut self,
        account: &GroupAccountInput,
        amount: BigInt,
    ) -> Result<(), Error> {
        Self::add_to(&mut self.cumulative, &mut self.definitions, account, amount)
    }

    fn add_interval(
        &mut self,
        account: &GroupAccountInput,
        amount: BigInt,
    ) -> Result<(), Error> {
        Self::add_to(&mut self.interval, &mut self.definitions, account, amount)
    }

    fn money_rows(&self, map: &BTreeMap<String, BigInt>) -> Result<Vec<MoneyRow>, Error> {
        // TS sorts codes with `localeCompare`; the restricted
        // group-code charset makes byte order the draft rule
        // (lead probe captures any divergence).
        let mut rows: Vec<MoneyRow> = Vec::with_capacity(map.len());
        for (code, amount) in map {
            let definition = self
                .definitions
                .get(code)
                .ok_or_else(unavailable)?;
            rows.push(MoneyRow {
                code: code.clone(),
                name: definition.name.clone(),
                category: definition.category.clone(),
                amount: decimal_of(amount)?,
            });
        }
        rows.sort_by(|a, b| a.code.cmp(&b.code));
        Ok(rows)
    }
}

fn unclosed_profit_account() -> GroupAccountInput {
    GroupAccountInput {
        code: "_unclosed_profit".to_owned(),
        name: "Unclosed Company profit".to_owned(),
        category: "equity".to_owned(),
    }
}

fn cta_account() -> GroupAccountInput {
    GroupAccountInput {
        code: "_cta".to_owned(),
        name: "Currency translation adjustment".to_owned(),
        category: "equity".to_owned(),
    }
}

/// The entity translation rate for a mapping: the entity-row
/// presentation rate (current/average) or the mapping's
/// historical rate, in micros. `None` mirrors the TS
/// `GROUP_RATE_REQUIRED` miss in the entity loop; callers that
/// assert non-null in TS map the miss to the same retained code
/// (lead probe).
fn entity_rate_micros(
    presentation: &PreparedEdition,
    mapping: &GroupMappingInput,
    functional: &str,
    fx_row: Option<&GroupRateInput>,
) -> Result<BigInt, Error> {
    if functional == presentation.currency {
        return Ok(BigInt::from(1_000_000));
    }
    let selected = if mapping.fx_type == "historical" {
        mapping.historical_rate.as_deref()
    } else {
        fx_row.and_then(|rate| match mapping.fx_type.as_str() {
            "current" => Some(rate.current.as_str()),
            "average" => Some(rate.average.as_str()),
            _ => None,
        })
    };
    match selected {
        Some(rate) => {
            let micros = decimal_to_units(rate, 6).map_err(|_| unavailable())?;
            Ok(micros)
        }
        None => Err(invalid(
            "GROUP_RATE_REQUIRED",
            "Provide Current, Average and mapped Historical rates for each foreign source.",
        )),
    }
}

struct AccountAccum {
    cumulative: BigInt,
    interval: BigInt,
    category: String,
}

/// Port of `source()` in `application/finance-group-editions.ts`:
/// translate every selected book, eliminate confirmed
/// intercompany pairs and owned acquisitions, apply owned
/// consolidation adjustments, and prove the consolidated
/// balance sheet balances. Runs entirely on the caller's unit.
async fn compute_source(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    facts: &FinanceGroupEditionCommandFacts,
    input: &PreparedEdition,
) -> Result<SourceOutcome, Error> {
    require_two_decimal_scale(c, &actor.company_id, &input.currency).await?;
    let mut state = SourceState::new();
    let mut entities_evidence: Vec<EntityEvidence> = Vec::new();
    let account_mappings: BTreeMap<&str, &GroupMappingInput> = input
        .mappings
        .iter()
        .map(|mapping| (mapping.account_id.as_str(), mapping))
        .collect();
    let nci_profit_attribution = BigInt::from(0);
    for entity in &input.entities {
        let registration =
            read_registration(c, facts, &actor.holding_id, &entity.company_id, &entity.chart_id)
                .await?;
        let (registration, registration_value) = match registration {
            Some(pair) => pair,
            None => {
                return Err(invalid(
                    "GROUP_BOOK_REQUIRED",
                    "Select an active registered Company book with its registered functional currency.",
                ))
            }
        };
        if registration.chart_status != "active"
            || registration.functional_currency != registration.base_currency
        {
            return Err(invalid(
                "GROUP_BOOK_REQUIRED",
                "Select an active registered Company book with its registered functional currency.",
            ));
        }
        require_two_decimal_scale(c, &entity.company_id, &registration.base_currency).await?;
        let periods = read_periods(c, &entity.company_id, &entity.period_ids.join(",")).await?;
        let periods_aligned = periods.len() == entity.period_ids.len()
            && periods
                .iter()
                .all(|period| vstr(period, "state").is_ok_and(|s| s == "closed"))
            && periods.first().is_some_and(|period| {
                vstr(period, "start_date").is_ok_and(|s| s == input.start_date)
            })
            && periods.last().is_some_and(|period| {
                vstr(period, "end_date").is_ok_and(|s| s == input.end_date)
            })
            && periods.windows(2).all(|pair| {
                let previous_end = vstr(&pair[0], "end_date").ok();
                let next_start = vstr(&pair[1], "start_date").ok();
                match (previous_end, next_start) {
                    (Some(end), Some(start)) => {
                        next_day(&end).is_some_and(|next| next == start)
                    }
                    _ => false,
                }
            });
        if !periods_aligned {
            return Err(conflict(
                "GROUP_PERIODS_NOT_ALIGNED",
                "Every Company's closed periods must cover the exact reporting interval without gaps or overlaps.",
            ));
        }
        let lines = read_source_lines(
            c,
            &entity.company_id,
            &entity.chart_id,
            &input.end_date,
        )
        .await?;
        if lines.len() > MAX_SOURCE_LINES {
            return Err(invalid(
                "GROUP_SOURCE_SIZE",
                "This book exceeds the current retained-source limit. Split the source adapter before preparing this edition.",
            ));
        }
        let functional = registration.base_currency.clone();
        let fx_row = input
            .rates
            .iter()
            .find(|rate| rate.currency == functional);
        let mut by_account: BTreeMap<String, AccountAccum> = BTreeMap::new();
        let mut account_order: Vec<String> = Vec::new();
        let mut raw_balance = BigInt::from(0);
        for line in &lines {
            let mapping = match account_mappings.get(line.account_id.as_str()) {
                Some(mapping) if mapping.group.category == line.category => *mapping,
                _ => {
                    return Err(invalid(
                        "GROUP_MAPPING_REQUIRED",
                        "Map every retained posted account to the matching group category.",
                    ))
                }
            };
            let exchange = entity_rate_micros(input, mapping, &functional, fx_row)?;
            let raw = BigInt::from(line.base_debit_minor) - BigInt::from(line.base_credit_minor);
            raw_balance += &raw;
            let amount = convert_minor(&raw, &exchange)?;
            if !by_account.contains_key(&line.account_id) {
                account_order.push(line.account_id.clone());
            }
            let entry = by_account
                .entry(line.account_id.clone())
                .or_insert_with(|| AccountAccum {
                    cumulative: BigInt::from(0),
                    interval: BigInt::from(0),
                    category: line.category.clone(),
                });
            entry.cumulative += &amount;
            if line.entry_date >= input.start_date && !captured_fiscal_close(line) {
                entry.interval += amount;
            }
        }
        if raw_balance != BigInt::from(0) {
            return Err(conflict(
                "GROUP_SOURCE_UNBALANCED",
                "The selected Company book does not balance at the cutoff.",
            ));
        }
        let translated: BigInt = by_account
            .values()
            .map(|accum| accum.cumulative.clone())
            .sum();
        let profit_sum: BigInt = by_account
            .values()
            .filter(|accum| profit_category(&accum.category))
            .map(|accum| accum.interval.clone())
            .sum();
        let profit = -profit_sum;
        if entity.method == "full" {
            let mut open_profit = BigInt::from(0);
            for account_id in &account_order {
                let accum = &by_account[account_id];
                let mapping = account_mappings[account_id.as_str()];
                if profit_category(&accum.category) {
                    open_profit += &accum.cumulative;
                    state.add_interval(&mapping.group, accum.interval.clone())?;
                } else {
                    state.add_cumulative(&mapping.group, accum.cumulative.clone())?;
                }
            }
            state.add_cumulative(&unclosed_profit_account(), open_profit)?;
            state.add_cumulative(&cta_account(), -translated.clone())?;
        }
        let accounts: Vec<AccountBalance> = account_order
            .iter()
            .map(|account_id| {
                let accum = &by_account[account_id];
                Ok(AccountBalance {
                    account_id: account_id.clone(),
                    category: accum.category.clone(),
                    cumulative: decimal_of(&accum.cumulative)?,
                    interval: decimal_of(&accum.interval)?,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        entities_evidence.push(EntityEvidence {
            definition: entity.to_input(),
            registration: registration_value,
            periods,
            lines,
            profit: decimal_of(&profit)?,
            translated_unbalance: decimal_of(&translated)?,
            accounts,
        });
    }
    compute_source_tail(
        c,
        actor,
        facts,
        input,
        SourceTail {
            state,
            entities_evidence,
            account_mappings,
            nci_profit_attribution,
        },
    )
    .await
}

fn entity_evidence<'a>(
    entities: &'a [EntityEvidence],
    company_id: &str,
) -> Option<&'a EntityEvidence> {
    entities
        .iter()
        .find(|entity| entity.definition.company_id == company_id)
}

struct SourceTail<'a> {
    state: SourceState,
    entities_evidence: Vec<EntityEvidence>,
    account_mappings: BTreeMap<&'a str, &'a GroupMappingInput>,
    nci_profit_attribution: BigInt,
}

/// Continuation of `compute_source`: intercompany eliminations,
/// acquisition eliminations, owned adjustments, the balance
/// proof, the retained result and the source hash.
async fn compute_source_tail(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    facts: &FinanceGroupEditionCommandFacts,
    input: &PreparedEdition,
    tail: SourceTail<'_>,
) -> Result<SourceOutcome, Error> {
    let SourceTail {
        mut state,
        entities_evidence,
        account_mappings,
        nci_profit_attribution,
    } = tail;
    let adjustments_evidence: Vec<AdjustmentEvidence> = Vec::new();
    let mut eliminations_evidence: Vec<EliminationEvidence> = Vec::new();
    let acquisitions_evidence: Vec<AcquisitionEvidence> = Vec::new();
    // Intercompany eliminations (schema duplicates already fail
    // at validation; the retained application check is kept).
    {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for id in &input.intercompany_pair_ids {
            if !seen.insert(id.as_str()) {
                return Err(invalid(
                    "GROUP_INTERCOMPANY_DUPLICATE",
                    "Select each confirmed document pair once.",
                ));
            }
        }
    }
    for pair_id in &input.intercompany_pair_ids {
        let pair = json_first(
            c,
            FINANCE_RD_GROUP_EDITION_SOURCE_PAIR,
            &[Some(pair_id), Some(&actor.holding_id)],
        )
        .await?;
        let pair = match pair {
            Some(pair) => pair,
            None => {
                return Err(conflict(
                    "GROUP_INTERCOMPANY_NOT_CONFIRMED",
                    "Use independently confirmed intercompany document pairs.",
                ))
            }
        };
        let source_text = vstr(&pair, "source_json")?;
        let source_value: Value =
            serde_json::from_str(&source_text).map_err(|_| unavailable())?;
        let definition: PairDefinition = serde_json::from_value(
            source_value
                .get("input")
                .cloned()
                .ok_or_else(unavailable)?,
        )
        .map_err(|_| unavailable())?;
        validate_pair_definition(&definition)?;
        let proof = pair_source(c, actor, facts, &definition).await?;
        if proof.hash != vstr(&pair, "source_hash")? {
            return Err(conflict(
                "GROUP_INTERCOMPANY_SOURCE_CHANGED",
                "A paired document changed. Reverse the pairing and review new evidence.",
            ));
        }
        let mut lines: Vec<MoneyLine> = Vec::with_capacity(2);
        for (index, side) in [&definition.source, &definition.target]
            .into_iter()
            .enumerate()
        {
            let side_evidence = &proof.evidence[index];
            let journal = &side_evidence.journal;
            let chart_id = vstr(journal, "chart_id")?;
            let entry_date = vstr(journal, "entry_date")?;
            let mapping = account_mappings.get(side.account_id.as_str()).copied();
            let entity = entity_evidence(&entities_evidence, &side.company_id);
            let book_ok = entity.is_some_and(|entity| {
                entity.definition.method.as_deref() == Some("full")
                    && entity.definition.chart_id == chart_id
            }) && mapping.is_some()
                && entry_date <= input.end_date;
            if !book_ok {
                return Err(conflict(
                    "GROUP_INTERCOMPANY_BOOK_REQUIRED",
                    "Both paired documents must belong to selected full-consolidation books at the reporting cutoff.",
                ));
            }
            let mapping = mapping.unwrap();
            if profit_category(&mapping.group.category) && entry_date < input.start_date {
                return Err(conflict(
                    "GROUP_INTERCOMPANY_INTERVAL_REQUIRED",
                    "Income and expense document pairs must belong to this reporting interval.",
                ));
            }
            let entity = entity.unwrap();
            let functional = vstr(&entity.registration, "base_currency")?;
            let fx_row = input.rates.iter().find(|rate| rate.currency == functional);
            let exchange = entity_rate_micros(input, mapping, &functional, fx_row)?;
            let mut amount = BigInt::from(0);
            for line in &side_evidence.lines {
                let raw = minor_bigint(line, "base_debit_minor")?
                    - minor_bigint(line, "base_credit_minor")?;
                amount += convert_minor(&raw, &exchange)?;
            }
            lines.push(MoneyLine {
                account: mapping.group.clone(),
                amount: decimal_of(&(-amount))?,
            });
        }
        let total: BigInt = lines
            .iter()
            .map(|line| units_of(&line.amount, 2))
            .collect::<Result<Vec<_>, Error>>()?
            .into_iter()
            .sum();
        if total != BigInt::from(0) {
            return Err(conflict(
                "GROUP_INTERCOMPANY_TRANSLATION_DIFFERENCE",
                "Paired translated amounts differ. Reconcile the Company FX or mapped translation policy before eliminating.",
            ));
        }
        for line in &lines {
            let amount = units_of(&line.amount, 2)?;
            if profit_category(&line.account.category) {
                state.add_interval(&line.account, amount)?;
            } else {
                state.add_cumulative(&line.account, amount)?;
            }
        }
        eliminations_evidence.push(EliminationEvidence {
            pair,
            proof: proof.evidence,
            lines,
        });
    }
    compute_source_acquisitions(
        c,
        actor,
        input,
        state,
        entities_evidence,
        account_mappings,
        nci_profit_attribution,
        adjustments_evidence,
        eliminations_evidence,
        acquisitions_evidence,
    )
    .await
}

/// Continuation of `compute_source`: acquisition eliminations,
/// owned adjustments, the equity-method sweep, the balance
/// proof, the retained result and the source hash.
#[allow(clippy::too_many_arguments)]
async fn compute_source_acquisitions(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    input: &PreparedEdition,
    mut state: SourceState,
    entities_evidence: Vec<EntityEvidence>,
    account_mappings: BTreeMap<&str, &GroupMappingInput>,
    nci_profit_attribution: BigInt,
    adjustments_evidence: Vec<AdjustmentEvidence>,
    eliminations_evidence: Vec<EliminationEvidence>,
    mut acquisitions_evidence: Vec<AcquisitionEvidence>,
) -> Result<SourceOutcome, Error> {
    // Acquisition eliminations (schema duplicates already fail
    // at validation; the retained application check is kept).
    {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for elimination in &input.acquisition_eliminations {
            if !seen.insert(elimination.acquisition_id.as_str()) {
                return Err(invalid(
                    "GROUP_ACQUISITION_DUPLICATE",
                    "Select each acquisition elimination once.",
                ));
            }
        }
    }
    for elimination in &input.acquisition_eliminations {
        let acquisition = json_first(
            c,
            FINANCE_RD_GROUP_EDITION_SOURCE_ACQUISITION,
            &[
                Some(elimination.acquisition_id.as_str()),
                Some(&actor.holding_id),
                Some(&actor.company_id),
                Some(&input.currency),
                Some(&input.end_date),
            ],
        )
        .await?;
        let acquisition = match acquisition {
            Some(acquisition)
                if vopt_str(&acquisition, "ownership_id").is_some() =>
            {
                acquisition
            }
            _ => {
                return Err(conflict(
                    "GROUP_ACQUISITION_SOURCE_REQUIRED",
                    "Select approved owned acquisition evidence in the presentation currency.",
                ))
            }
        };
        let ownership_id = vopt_str(&acquisition, "ownership_id").unwrap();
        let ownership = json_first(
            c,
            RD_GROUP_EDITION_SOURCE_OWNERSHIP,
            &[Some(&ownership_id), Some(&actor.holding_id)],
        )
        .await?;
        let ownership = match ownership {
            Some(ownership) => ownership,
            None => {
                return Err(conflict(
                    "GROUP_ACQUISITION_ACCOUNTS_REQUIRED",
                    "Bind an investor investment asset, subsidiary equity, goodwill asset, NCI equity and bargain-purchase income.",
                ))
            }
        };
        let investee_company = vstr(&ownership, "investee_company")?;
        let investor_company = vstr(&ownership, "investor_company")?;
        let investee = entity_evidence(&entities_evidence, &investee_company);
        let investor = entity_evidence(&entities_evidence, &investor_company);
        let mapping = account_mappings
            .get(elimination.investment_account_id.as_str())
            .copied();
        let acquisition_date = vstr(&acquisition, "acquisition_date")?;
        let effective_from = vstr(&ownership, "effective_from")?;
        let effective_to = vopt_str(&ownership, "effective_to");
        let accounts_ok = ownership.get("id").is_some()
            && investee.is_some_and(|entity| entity.definition.method.as_deref() == Some("full"))
            && investor.is_some_and(|entity| entity.definition.method.as_deref() == Some("full"))
            && effective_from <= acquisition_date
            && effective_to
                .as_ref()
                .is_none_or(|to| to.as_str() >= acquisition_date.as_str())
            && mapping.is_some_and(|mapping| mapping.group.category == "asset")
            && investor.is_some_and(|entity| {
                entity
                    .accounts
                    .iter()
                    .any(|balance| balance.account_id == elimination.investment_account_id)
            })
            && elimination.goodwill.category == "asset"
            && elimination.nci.category == "equity"
            && elimination.bargain_purchase.category == "other_income";
        if !accounts_ok {
            return Err(conflict(
                "GROUP_ACQUISITION_ACCOUNTS_REQUIRED",
                "Bind an investor investment asset, subsidiary equity, goodwill asset, NCI equity and bargain-purchase income.",
            ));
        }
        let mapping = mapping.unwrap();
        let investee = investee.unwrap();
        let investor = investor.unwrap();
        let codes: BTreeSet<&str> = [
            mapping.group.code.as_str(),
            elimination.goodwill.code.as_str(),
            elimination.nci.code.as_str(),
            elimination.bargain_purchase.code.as_str(),
        ]
        .into_iter()
        .collect();
        if codes.len() != 4 {
            return Err(invalid(
                "GROUP_ACQUISITION_ACCOUNT_CONFLICT",
                "Keep investment, goodwill, NCI and bargain-purchase group accounts distinct.",
            ));
        }
        let consideration = minor_bigint(&acquisition, "consideration_minor")?
            + minor_bigint(&acquisition, "previous_interest_minor")?;
        let investor_carrying_text = investor
            .accounts
            .iter()
            .find(|balance| balance.account_id == elimination.investment_account_id)
            .map(|balance| balance.cumulative.clone())
            .ok_or_else(unavailable)?;
        let investor_carrying = units_of(&investor_carrying_text, 2)?;
        if investor_carrying != consideration {
            return Err(conflict(
                "GROUP_INVESTMENT_CARRYING_MISMATCH",
                "The selected investor investment carrying balance must match reviewed consideration and previous interest.",
            ));
        }
        let functional = vstr(&investee.registration, "base_currency")?;
        let fx_row = input.rates.iter().find(|rate| rate.currency == functional);
        let mut equity_at_acquisition: BTreeMap<String, BigInt> = BTreeMap::new();
        let mut equity_order: Vec<String> = Vec::new();
        for line in &investee.lines {
            if line.entry_date > acquisition_date {
                continue;
            }
            if line.category != "equity" && !profit_category(&line.category) {
                continue;
            }
            let line_mapping = account_mappings
                .get(line.account_id.as_str())
                .copied()
                .ok_or_else(unavailable)?;
            let exchange = entity_rate_micros(input, line_mapping, &functional, fx_row)?;
            let raw =
                BigInt::from(line.base_debit_minor) - BigInt::from(line.base_credit_minor);
            let amount = convert_minor(&raw, &exchange)?;
            let code = if line.category == "equity" {
                line_mapping.group.code.clone()
            } else {
                "_unclosed_profit".to_owned()
            };
            if !equity_at_acquisition.contains_key(&code) {
                equity_order.push(code.clone());
            }
            *equity_at_acquisition.entry(code).or_insert_with(|| BigInt::from(0)) += amount;
        }
        let net = minor_bigint(&acquisition, "identifiable_net_assets_minor")?
            - minor_bigint(&acquisition, "deferred_tax_minor")?;
        let source_net: BigInt = equity_at_acquisition
            .values().cloned()
            .sum();
        if -source_net != net {
            return Err(conflict(
                "GROUP_ACQUISITION_EQUITY_MISMATCH",
                "Reviewed identifiable net assets after deferred tax must reconcile to the translated subsidiary equity at acquisition. Review fair-value adjustments before preparing.",
            ));
        }
        let calc_value = read_calc(
            c,
            vopt_str(&acquisition, "calculation_run_id").as_deref(),
            &actor.holding_id,
            &actor.company_id,
        )
        .await?;
        let calc_value = match calc_value {
            Some(calc) => calc,
            None => {
                return Err(conflict(
                    "GROUP_ACQUISITION_CALCULATION_REQUIRED",
                    "The acquisition's owned calculation must remain approved.",
                ))
            }
        };
        let calc = calc_row(&calc_value)?;
        let (result, hash) = evaluate_consolidation(&calc)?;
        let data: Value =
            serde_json::from_str(&calc.input_json).map_err(|_| unavailable())?;
        let matched = hash == calc.source_hash
            && serde_json::to_string(&result).map_err(|_| unavailable())? == calc.result_json
            && ts_scalar(data.get("parentBps"))
                .and_then(|text| text.parse::<i64>().ok())
                == Some(vint(&ownership, "ownership_bps")?)
            && ts_scalar(data.get("consideration"))
                .and_then(|text| units_of(&text, 2).ok())
                == Some(minor_bigint(&acquisition, "consideration_minor")?)
            && ts_scalar(data.get("previousInterest"))
                .and_then(|text| units_of(&text, 2).ok())
                == Some(minor_bigint(&acquisition, "previous_interest_minor")?)
            && ts_scalar(data.get("fairValueNetAssets"))
                .and_then(|text| units_of(&text, 2).ok())
                == Some(net.clone())
            && ts_scalar(data.get("nciFairValue"))
                .and_then(|text| units_of(&text, 2).ok())
                == Some(minor_bigint(&acquisition, "nci_minor")?);
        if !matched {
            return Err(conflict(
                "GROUP_ACQUISITION_CALCULATION_CHANGED",
                "The acquisition calculation must match all retained reviewed inputs.",
            ));
        }
        let goodwill = units_of(&result.goodwill, 2)?;
        let bargain = units_of(&result.bargain_purchase, 2)?;
        if goodwill != minor_bigint(&acquisition, "goodwill_minor")?
            || bargain != minor_bigint(&acquisition, "bargain_purchase_minor")?
        {
            return Err(conflict(
                "GROUP_ACQUISITION_CALCULATION_CHANGED",
                "Goodwill or bargain-purchase outputs changed.",
            ));
        }
        let mut postings: Vec<PostingLine> = Vec::new();
        for code in &equity_order {
            let amount = equity_at_acquisition[code].clone();
            let account = state
                .definitions
                .get(code)
                .cloned()
                .ok_or_else(unavailable)?;
            state.add_cumulative(&account, -amount.clone())?;
            postings.push(PostingLine {
                account,
                amount: decimal_of(&(-amount))?,
            });
        }
        let nci_minor = minor_bigint(&acquisition, "nci_minor")?;
        state.add_cumulative(&mapping.group, -consideration.clone())?;
        postings.push(PostingLine {
            account: mapping.group.clone(),
            amount: decimal_of(&(-consideration))?,
        });
        state.add_cumulative(&elimination.goodwill, goodwill.clone())?;
        postings.push(PostingLine {
            account: elimination.goodwill.clone(),
            amount: decimal_of(&goodwill)?,
        });
        state.add_cumulative(&elimination.nci, -nci_minor.clone())?;
        postings.push(PostingLine {
            account: elimination.nci.clone(),
            amount: decimal_of(&(-nci_minor))?,
        });
        state.add_interval(&elimination.bargain_purchase, -bargain.clone())?;
        postings.push(PostingLine {
            account: elimination.bargain_purchase.clone(),
            amount: decimal_of(&(-bargain.clone()))?,
        });
        state.add_cumulative(&unclosed_profit_account(), -bargain)?;
        acquisitions_evidence.push(AcquisitionEvidence {
            definition: elimination.clone(),
            acquisition,
            ownership,
            calculation: calc_value,
            postings,
        });
    }
    compute_source_adjustments(
        c,
        actor,
        input,
        state,
        entities_evidence,
        account_mappings,
        nci_profit_attribution,
        adjustments_evidence,
        eliminations_evidence,
        acquisitions_evidence,
    )
    .await
}

/// Continuation of `compute_source`: owned adjustments, the
/// equity-method sweep, the balance proof, the retained result
/// and the source hash.
#[allow(clippy::too_many_arguments)]
async fn compute_source_adjustments(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    input: &PreparedEdition,
    mut state: SourceState,
    entities_evidence: Vec<EntityEvidence>,
    _account_mappings: BTreeMap<&str, &GroupMappingInput>,
    mut nci_profit_attribution: BigInt,
    mut adjustments_evidence: Vec<AdjustmentEvidence>,
    eliminations_evidence: Vec<EliminationEvidence>,
    acquisitions_evidence: Vec<AcquisitionEvidence>,
) -> Result<SourceOutcome, Error> {
    for adjustment in &input.adjustments {
        if matches!(adjustment.output.as_str(), "goodwill" | "bargainPurchase") {
            return Err(invalid(
                "GROUP_ACQUISITION_ELIMINATION_REQUIRED",
                "Use a complete acquisition elimination to remove investment and acquisition-date subsidiary equity together with goodwill and NCI.",
            ));
        }
        let calc_value = read_calc_currency(
            c,
            &adjustment.calculation_run_id,
            &actor.holding_id,
            &actor.company_id,
            &input.currency,
        )
        .await?;
        let ownership = json_first(
            c,
            FINANCE_RD_GROUP_EDITION_OWNERSHIP,
            &[
                Some(&adjustment.ownership_id),
                Some(&actor.holding_id),
                Some(&input.start_date),
                Some(&input.end_date),
            ],
        )
        .await?;
        let (calc_value, ownership) = match (calc_value, ownership) {
            (Some(calc), Some(ownership)) => (calc, ownership),
            _ => {
                return Err(conflict(
                    "GROUP_OWNERSHIP_CALCULATION_REQUIRED",
                    "Use an approved owned consolidation calculation and effective approved ownership evidence.",
                ))
            }
        };
        let calc = calc_row(&calc_value)?;
        let (result, _hash) = evaluate_consolidation(&calc)?;
        let data: Value =
            serde_json::from_str(&calc.input_json).map_err(|_| unavailable())?;
        let investee_company = vstr(&ownership, "investee_company")?;
        let investor_company = vstr(&ownership, "investor_company")?;
        let source_entity = entity_evidence(&entities_evidence, &investee_company);
        let investor_selected = entity_evidence(&entities_evidence, &investor_company).is_some();
        if source_entity.is_none()
            || !investor_selected
            || serde_json::to_string(&result).map_err(|_| unavailable())? != calc.result_json
        {
            return Err(conflict(
                "GROUP_CALCULATION_CHANGED",
                "The calculation must reproduce its retained result and reference selected entities.",
            ));
        }
        let source_entity = source_entity.unwrap();
        let calc_hash = sha256_hex(&format!(
            "{{\"kind\":\"consolidation\",\"input\":{},\"policyId\":{},\"policyVersion\":{},\"currency\":{},\"scale\":{}}}",
            strip_json_ws(&calc.input_json),
            optional_string(&calc.policy_id),
            calc.policy_version,
            json_string(&calc.currency),
            calc.currency_scale,
        ));
        if calc_hash != calc.source_hash {
            return Err(conflict(
                "GROUP_CALCULATION_CHANGED",
                "The approved calculation input no longer matches its retained checksum.",
            ));
        }
        let equity = adjustment.output == "equityMethodClosing";
        let ownership_bps = vint(&ownership, "ownership_bps")?;
        let bps_key = if equity { "associateBps" } else { "parentBps" };
        let profit_key = if equity {
            "associateProfit"
        } else {
            "subsidiaryProfit"
        };
        let bps_matches = ts_scalar(data.get(bps_key))
            .and_then(|text| text.parse::<i64>().ok())
            == Some(ownership_bps);
        // TS compares the stored profit input against the actual
        // translated entity profit for both branches (the
        // `!acquisitionOutput` guard is always true here because
        // the goodwill/bargainPurchase outputs threw above).
        let source_profit = units_of(&source_entity.profit, 2).ok();
        let profit_matches = ts_scalar(data.get(profit_key))
            .and_then(|text| units_of(&text, 2).ok())
            .is_some()
            && ts_scalar(data.get(profit_key))
                .and_then(|text| units_of(&text, 2).ok())
                == source_profit;
        let method_matches = source_entity.definition.method.as_deref()
            == Some(if equity { "equity" } else { "full" });
        let accounting_method =
            vopt_str(&ownership, "accounting_method").unwrap_or_default();
        if accounting_method != if equity { "equity" } else { "subsidiary" }
            || !bps_matches
            || !profit_matches
            || !method_matches
        {
            return Err(conflict(
                "GROUP_CALCULATION_SOURCE_MISMATCH",
                "Approved ownership percentage and actual translated Company profit must match the calculation inputs.",
            ));
        }
        let output_amount = match adjustment.output.as_str() {
            "nciClosing" => result.nci_closing.clone(),
            "nciProfitShare" => result.nci_profit_share.clone(),
            "equityMethodClosing" => result.equity_method_closing.clone(),
            _ => return Err(unavailable()),
        };
        if adjustment.output == "nciProfitShare" {
            let share = units_of(&output_amount, 2)?;
            nci_profit_attribution += &share;
            adjustments_evidence.push(AdjustmentEvidence {
                definition: adjustment.clone(),
                calculation: calc_value,
                ownership,
                acquisition: Value::Null,
                amount: output_amount,
            });
            continue;
        }
        let existing = units_of(&adjustment.existing_debit_balance, 2)?;
        let actual = if adjustment.output == "nciClosing" {
            -(state
                .cumulative
                .get(&adjustment.credit.code)
                .cloned()
                .unwrap_or_else(|| BigInt::from(0)))
        } else {
            state
                .cumulative
                .get(&adjustment.debit.code)
                .cloned()
                .unwrap_or_else(|| BigInt::from(0))
        };
        if existing != actual {
            return Err(conflict(
                "GROUP_ADJUSTMENT_CARRYING_CHANGED",
                "The retained equity-method debit or NCI credit carrying balance must match the selected consolidated source.",
            ));
        }
        if adjustment.output == "nciClosing"
            && (adjustment.debit.category != "equity"
                || adjustment.credit.category != "equity")
        {
            return Err(invalid(
                "GROUP_NCI_ACCOUNTS_REQUIRED",
                "NCI closing reallocates parent and noncontrolling equity without changing total group profit.",
            ));
        }
        let amount = units_of(&output_amount, 2)? - &existing;
        if adjustment.debit.code == adjustment.credit.code {
            return Err(invalid(
                "GROUP_ADJUSTMENT_ACCOUNT_PAIR",
                "Choose distinct group adjustment accounts.",
            ));
        }
        let debit_profit = profit_category(&adjustment.debit.category);
        let credit_profit = profit_category(&adjustment.credit.category);
        let destination_interval = debit_profit || credit_profit;
        if debit_profit {
            state.add_interval(&adjustment.debit, amount.clone())?;
        } else {
            state.add_cumulative(&adjustment.debit, amount.clone())?;
        }
        if credit_profit {
            state.add_interval(&adjustment.credit, -amount.clone())?;
        } else {
            state.add_cumulative(&adjustment.credit, -amount.clone())?;
        }
        if destination_interval {
            let pl = (if debit_profit { amount.clone() } else { BigInt::from(0) })
                - (if credit_profit { amount.clone() } else { BigInt::from(0) });
            state.add_cumulative(&unclosed_profit_account(), pl)?;
        }
        adjustments_evidence.push(AdjustmentEvidence {
            definition: adjustment.clone(),
            calculation: calc_value,
            ownership,
            acquisition: Value::Null,
            amount: decimal_of(&amount)?,
        });
    }
    for entity in entities_evidence
        .iter()
        .filter(|entity| entity.definition.method.as_deref() == Some("equity"))
    {
        let covered = adjustments_evidence.iter().any(|adjustment| {
            adjustment.definition.output == "equityMethodClosing"
                && vopt_str(&adjustment.ownership, "investee_company")
                    .is_some_and(|company| company == entity.definition.company_id)
        });
        if !covered {
            return Err(conflict(
                "GROUP_EQUITY_ADJUSTMENT_REQUIRED",
                "An excluded associate book requires its owned equity-method closing adjustment.",
            ));
        }
    }
    let cumulative_total: BigInt = state.cumulative.values().cloned().sum();
    if cumulative_total != BigInt::from(0) {
        return Err(conflict(
            "GROUP_BALANCE_SHEET_UNBALANCED",
            "Group balance-sheet sources and reviewed adjustments must balance.",
        ));
    }
    let profit: BigInt = -(state.interval.values().cloned().sum::<BigInt>());
    let result = SourceResult {
        currency: input.currency.clone(),
        start_date: input.start_date.clone(),
        end_date: input.end_date.clone(),
        balance_sheet: state.money_rows(&state.cumulative)?,
        profit_and_loss: state.money_rows(&state.interval)?,
        profit: decimal_of(&profit)?,
        profit_attribution: ProfitAttribution {
            parent: decimal_of(&(&profit - &nci_profit_attribution))?,
            nci: decimal_of(&nci_profit_attribution)?,
        },
    };
    let evidence = SourceEvidence {
        entities: entities_evidence,
        adjustments: adjustments_evidence,
        eliminations: eliminations_evidence,
        acquisitions: acquisitions_evidence,
    };
    let hash = sha256_hex(&format!(
        "{{\"input\":{},\"evidence\":{},\"result\":{}}}",
        edition_input_json(input),
        serde_json::to_string(&evidence).map_err(|_| unavailable())?,
        serde_json::to_string(&result).map_err(|_| unavailable())?,
    ));
    Ok(SourceOutcome {
        evidence,
        result,
        hash,
    })
}

async fn expect_one(result: sqlx::postgres::PgQueryResult) -> Result<(), Error> {
    if result.rows_affected() != 1 {
        return Err(unavailable());
    }
    Ok(())
}

struct EditionInsert<'a> {
    csv: &'a str,
    export_hash: &'a str,
    parent: Option<&'a EditionRow>,
    id: &'a str,
    now: i64,
}

/// `finance_group_edition_prepare` statement SQL with typed
/// binds (notification_statement.rs). The evidence/result/CSV
/// values cross the owner-write validator's per-value bound, so
/// they ride typed binds here and only the receipt envelope
/// rides the admitted receipt kind.
async fn insert_edition_row(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    prepared: &PreparedEdition,
    outcome: &SourceOutcome,
    insert: EditionInsert<'_>,
) -> Result<(), Error> {
    let EditionInsert {
        csv,
        export_hash,
        parent,
        id,
        now,
    } = insert;
    let parent_id = parent.map(|parent| parent.id.as_str());
    let root_id = parent.map_or(id, |parent| parent.root_id.as_str());
    let edition = parent.map_or(1, |parent| parent.edition + 1);
    let result = sqlx::query(
        "INSERT INTO finance_group_report_editions(id,holding_id,company_id,parent_id,root_id,edition,start_date,end_date,currency,content_json,source_json,result_json,source_hash,export_content,export_sha256,prepared_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19)",
    )
    .bind(id)
    .bind(&actor.holding_id)
    .bind(&actor.company_id)
    .bind(parent_id)
    .bind(root_id)
    .bind(edition)
    .bind(&prepared.start_date)
    .bind(&prepared.end_date)
    .bind(&prepared.currency)
    .bind(edition_input_json(prepared))
    .bind(serde_json::to_string(&outcome.evidence).map_err(|_| unavailable())?)
    .bind(serde_json::to_string(&outcome.result).map_err(|_| unavailable())?)
    .bind(&outcome.hash)
    .bind(csv)
    .bind(export_hash)
    .bind(&actor.user_id)
    .bind(&prepared.reason)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    expect_one(result).await
}

/// `finance_group_edition_supersede` statement SQL with typed
/// binds.
async fn supersede_edition(c: &mut PgConnection, parent_id: &str, now: i64) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_group_report_editions SET status='superseded',version=version+1,updated_at=$1 WHERE id=$2",
    )
    .bind(now)
    .bind(parent_id)
    .execute(&mut *c)
    .await?;
    expect_one(result).await
}

/// `finance_group_edition_decide` statement SQL with typed
/// binds, additionally predicated on the retained draft guard
/// (`finance_guard_group_edition_version`: status `draft` at
/// the expected version, rechecked on this unit).
async fn decide_edition_row(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    status: &str,
    expected_version: i64,
    edition_id: &str,
    now: i64,
) -> Result<(), Error> {
    let result = sqlx::query(
        "UPDATE finance_group_report_editions SET status=$1,reviewed_by=$2,version=version+1,updated_at=$3 WHERE id=$4 AND status='draft' AND version=$5 AND holding_id=$6",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(now)
    .bind(edition_id)
    .bind(expected_version)
    .bind(&actor.holding_id)
    .execute(&mut *c)
    .await?;
    if result.rows_affected() != 1 {
        return Err(conflict(
            "GROUP_EDITION_CHANGED",
            "Refresh the draft before deciding.",
        ));
    }
    Ok(())
}

fn export_csv(input: &PreparedEdition, result: &SourceResult) -> String {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for row in &result.balance_sheet {
        rows.push(vec![
            "balance_sheet".to_owned(),
            row.code.clone(),
            row.name.clone(),
            row.category.clone(),
            row.amount.clone(),
            input.currency.clone(),
        ]);
    }
    for row in &result.profit_and_loss {
        rows.push(vec![
            "profit_and_loss".to_owned(),
            row.code.clone(),
            row.name.clone(),
            row.category.clone(),
            row.amount.clone(),
            input.currency.clone(),
        ]);
    }
    rows.push(vec![
        "profit_attribution".to_owned(),
        "parent".to_owned(),
        "Profit attributable to parent".to_owned(),
        "income".to_owned(),
        result.profit_attribution.parent.clone(),
        input.currency.clone(),
    ]);
    rows.push(vec![
        "profit_attribution".to_owned(),
        "nci".to_owned(),
        "Profit attributable to non-controlling interests".to_owned(),
        "income".to_owned(),
        result.profit_attribution.nci.clone(),
        input.currency.clone(),
    ]);
    finance_csv(
        &["statement", "groupCode", "name", "category", "amount", "currency"],
        &rows,
    )
}

/// Retained edition Companies for the composition purchase
/// scopes (TS `groupEditionPurchases`): the `finance_rd_group_edition_content`
/// read over the retained content; a missing edition yields no
/// scopes (the owner 404s), and malformed retained content
/// fails 409 `GROUP_PURCHASE_SOURCE_INVALID` with the retained
/// message, exactly like the landed attachment-scope port.
pub async fn group_edition_purchase_companies(
    c: &mut PgConnection,
    holding_id: &str,
    company_id: &str,
    edition_id: &str,
) -> Result<Vec<String>, Error> {
    let content = json_first(
        c,
        FINANCE_RD_GROUP_EDITION_CONTENT,
        &[Some(edition_id), Some(holding_id), Some(company_id)],
    )
    .await?;
    let Some(content) = content else {
        return Ok(Vec::new());
    };
    let invalid = || {
        conflict(
            "GROUP_PURCHASE_SOURCE_INVALID",
            "The retained edition's Company sources are invalid.",
        )
    };
    let content_text = vstr(&content, "content_json").map_err(|_| invalid())?;
    let parsed: Value = serde_json::from_str(&content_text).map_err(|_| invalid())?;
    let entities = parsed
        .get("entities")
        .and_then(Value::as_array)
        .filter(|entities| entities.len() >= 2)
        .ok_or_else(invalid)?;
    let mut companies: Vec<String> = Vec::with_capacity(entities.len());
    for entity in entities {
        let company = entity
            .get("companyId")
            .and_then(Value::as_str)
            .filter(|company| !company.is_empty())
            .ok_or_else(invalid)?;
        if !companies.iter().any(|known| known == company) {
            companies.push(company.to_owned());
        }
    }
    Ok(companies)
}

/// `prepareGroupReportEdition` successor: authorize, replay,
/// tool gate, parent recheck, retained-source computation, CSV
/// export staging and the receipt commit, in the TS order.
pub async fn prepare_group_edition(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    facts: &FinanceGroupEditionCommandFacts,
    command: &CommandKey,
    input: &GroupEditionInput,
    now: i64,
) -> Result<PreparedGroupEditionResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    let prepared = validate_edition_input(input).map_err(Error::from)?;
    let input_json = edition_input_json(&prepared);
    let id = format!("group-edition-{}", command.as_str());
    if let Some(raw) = replay_stored(c, actor, command, PREPARE_OPERATION, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    require_tool(c, &actor.company_id).await?;
    let parent = match &prepared.parent_id {
        Some(parent_id) => Some(get_edition(c, actor, facts, parent_id).await?),
        None => None,
    };
    if let Some(parent) = &parent {
        let parent_matches = parent.status == "approved"
            && prepared.parent_version == Some(parent.version)
            && parent.start_date == prepared.start_date
            && parent.end_date == prepared.end_date
            && parent.currency == prepared.currency;
        if !parent_matches {
            return Err(conflict(
                "GROUP_EDITION_PARENT_CHANGED",
                "Amend the current approved edition for the same report interval and presentation currency.",
            ));
        }
        // The retained parent carries the actor Company's id by
        // construction of the point read (company-scoped), which
        // is the TS `parent.company_id !== actor.companyId` arm.
    }
    let outcome = compute_source(c, actor, facts, &prepared).await?;
    let csv = export_csv(&prepared, &outcome.result);
    let export_hash = sha256_hex(&csv);
    insert_edition_row(
        c,
        actor,
        &prepared,
        &outcome,
        EditionInsert {
            csv: &csv,
            export_hash: &export_hash,
            parent: parent.as_ref(),
            id: &id,
            now,
        },
    )
    .await?;
    let result = PreparedGroupEditionResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        source_hash: outcome.hash.clone(),
    };
    let hash = fingerprint(actor, PREPARE_OPERATION, &id, &input_json);
    commit_receipt(
        c,
        actor,
        Receipt {
            operation: PREPARE_OPERATION,
            record_id: &id,
            version: 1,
            request_hash: &hash,
            command,
            now,
            result: &result,
        },
    )
    .await
}

pub struct Decision<'a> {
    pub command: &'a CommandKey,
    pub edition_id: &'a str,
    pub action: &'a str,
    pub input: &'a GroupEditionDecisionInput,
    pub now: i64,
}

/// `decideGroupReportEdition` successor: authorize, replay,
/// draft/version and self-review checks, retained-content
/// recomputation on approve, parent supersede, the guarded
/// decision row and the receipt commit, in the TS order.
pub async fn decide_group_edition(
    c: &mut PgConnection,
    actor: &FinanceGroupEditionCommandActor,
    facts: &FinanceGroupEditionCommandFacts,
    args: Decision<'_>,
) -> Result<DecidedGroupEditionResult, Error> {
    let Decision {
        command,
        edition_id,
        action,
        input,
        now,
    } = args;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "approve" => ("approved", "finance.group-edition.approve"),
        "reject" => ("rejected", "finance.group-edition.reject"),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the group reporting decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    let decision = validate_decision_input(input).map_err(Error::from)?;
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, operation, edition_id, &input_json).await?
    {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let row = get_edition(c, actor, facts, edition_id).await?;
    if row.status != "draft" || row.version != decision.expected_version {
        return Err(conflict(
            "GROUP_EDITION_CHANGED",
            "Refresh the draft before deciding.",
        ));
    }
    if same_person(actor, &row.prepared_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Holding Finance approver must review the group edition.",
        ));
    }
    // The retained content is schema-parsed before the approve
    // recomputation in TS; malformed retained content fails
    // closed here (lead probe captures the TS schema surface).
    let stored: GroupEditionInput =
        serde_json::from_str(&row.content_json).map_err(|_| unavailable())?;
    let definition = validate_edition_input(&stored).map_err(Error::from)?;
    if action == "approve" {
        let outcome = compute_source(c, actor, facts, &definition).await?;
        if outcome.hash != row.source_hash {
            return Err(conflict(
                "GROUP_EDITION_SOURCE_CHANGED",
                "Period, ledger, mapping, rate or adjustment evidence changed. Reject and prepare again.",
            ));
        }
        if let Some(parent_id) = &row.parent_id {
            let parent = get_edition(c, actor, facts, parent_id).await?;
            if parent.status != "approved"
                || definition.parent_version != Some(parent.version)
            {
                return Err(conflict(
                    "GROUP_EDITION_PARENT_CHANGED",
                    "The earlier edition changed before amendment approval.",
                ));
            }
            supersede_edition(c, &parent.id.clone(), now).await?;
        }
    }
    decide_edition_row(
        c,
        actor,
        status,
        decision.expected_version,
        edition_id,
        now,
    )
    .await?;
    let result = DecidedGroupEditionResult {
        id: edition_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
    };
    let hash = fingerprint(actor, operation, edition_id, &input_json);
    commit_receipt(
        c,
        actor,
        Receipt {
            operation,
            record_id: edition_id,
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

    fn valid_input() -> GroupEditionInput {
        serde_json::from_value(json!({
            "startDate": "2026-01-01",
            "endDate": "2026-12-31",
            "currency": "thb",
            "entities": [
                {"companyId": "company-1", "chartId": "chart-1", "periodIds": ["p1"]},
                {"companyId": "company-2", "chartId": "chart-2", "periodIds": ["p2"], "method": "equity"}
            ],
            "mappings": [
                {"accountId": "a1", "group": {"code": "cash", "name": "Cash", "category": "asset"}, "fxType": "current"}
            ],
            "reason": " Annual group reporting edition "
        }))
        .unwrap()
    }

    #[test]
    fn edition_validation_materializes_zod_output() {
        let prepared = validate_edition_input(&valid_input()).unwrap();
        assert_eq!(prepared.currency, "THB");
        assert_eq!(prepared.entities[0].method, "full");
        assert_eq!(prepared.entities[1].method, "equity");
        assert_eq!(prepared.reason, "Annual group reporting edition");
        assert!(prepared.rates.is_empty());
        assert!(prepared.intercompany_pair_ids.is_empty());
        let text = edition_input_json(&prepared);
        assert!(text.contains("\"currency\":\"THB\""), "{text}");
        assert!(text.contains("\"method\":\"full\""), "{text}");
        assert!(text.contains("\"rates\":[]"), "{text}");
        assert!(text.contains("\"existingDebitBalance\"") == false, "{text}");
    }

    #[test]
    fn edition_validation_rejects_schema_violations() {
        let mut duplicate = valid_input();
        duplicate.entities[1].company_id = "company-1".to_owned();
        assert!(validate_edition_input(&duplicate).is_err());
        let mut inverted = valid_input();
        inverted.start_date = "2027-01-01".to_owned();
        assert!(validate_edition_input(&inverted).is_err());
        let mut bad_code = valid_input();
        bad_code.mappings[0].group.code = "-cash".to_owned();
        assert!(validate_edition_input(&bad_code).is_err());
        let mut bad_rate = valid_input();
        bad_rate.rates = vec![GroupRateInput {
            currency: "USD".to_owned(),
            current: "0".to_owned(),
            average: "1".to_owned(),
        }];
        assert!(validate_edition_input(&bad_rate).is_err());
        let mut one_entity = valid_input();
        one_entity.entities.truncate(1);
        assert!(validate_edition_input(&one_entity).is_err());
    }

    #[test]
    fn decision_validation_bounds() {
        let ok = GroupEditionDecisionInput {
            expected_version: 1,
            reason: " Independent review ".to_owned(),
        };
        let prepared = validate_decision_input(&ok).unwrap();
        assert_eq!(prepared.reason, "Independent review");
        let stale = GroupEditionDecisionInput {
            expected_version: 0,
            reason: "Independent review".to_owned(),
        };
        assert!(validate_decision_input(&stale).is_err());
    }

    #[test]
    fn authorize_checks_purchase_before_permission_and_scope() {
        let denied = FinanceGroupEditionCommandFacts::default();
        let error = authorize_write(&denied).unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "PACKAGE_REQUIRED");
            }
            other => panic!("unexpected error: {other:?}"),
        }
        let unscoped = FinanceGroupEditionCommandFacts {
            has_write_permission: true,
            holding_scoped: false,
            enforcement_disabled: true,
            ..Default::default()
        };
        match authorize_write(&unscoped).unwrap_err() {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "HOLDING_FINANCE_REQUIRED");
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn csv_serializer_quotes_and_escapes_formulas() {
        let csv = finance_csv(
            &["statement", "amount"],
            &[
                vec!["balance_sheet".into(), "=1+1".into()],
                vec!["plain".into(), "-42".into()],
                vec!["quoted".into(), "a\"b".into()],
            ],
        );
        assert_eq!(
            csv,
            "\"statement\",\"amount\"\r\n\"balance_sheet\",\"'=1+1\"\r\n\"plain\",\"-42\"\r\n\"quoted\",\"a\"\"b\"\r\n"
        );
    }

    #[test]
    fn next_day_and_ws_strip_match_js_shapes() {
        assert_eq!(next_day("2026-01-31").as_deref(), Some("2026-02-01"));
        assert_eq!(next_day("2024-02-28").as_deref(), Some("2024-02-29"));
        assert_eq!(next_day("2026-12-31").as_deref(), Some("2027-01-01"));
        assert_eq!(
            strip_json_ws("{ \"a\" : \"x y\" , \"b\" : 1 }"),
            "{\"a\":\"x y\",\"b\":1}"
        );
    }

    #[test]
    fn scalar_and_code_validators_match_schema_shapes() {
        assert!(valid_group_code("cash_1.2-3"));
        assert!(!valid_group_code("_cta"));
        assert!(valid_rate("0.000001"));
        assert!(!valid_rate("0.0000001"));
        assert!(!valid_rate("0"));
        assert!(valid_existing_balance("-12.5"));
        assert!(!valid_existing_balance("12.345"));
        assert!(profit_category("other_income"));
        assert!(!profit_category("equity"));
    }
}
