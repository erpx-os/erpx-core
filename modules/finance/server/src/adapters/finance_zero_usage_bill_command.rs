//! Native Finance zero-usage-bill decide command.
//!
//! Owner successor of the retained TS chain
//! `decideNoChargeBilling` in `application/business-contracts.ts`
//! over `adapters/finance-business-contracts.ts` for
//! `POST .../finance/zero-usage-bills/{id}/approve|reject` (200).
//! The reads execute the registered plans
//! `finance_rd_contract_zero_bill_row`,
//! `finance_rd_contract_child_bill`,
//! `finance_rd_contract_parent_bill_row` and
//! `finance_rd_contract_point` verbatim on the caller's
//! serializable unit, plus the landed C5c configuration reads
//! (`configuration_evidence` in
//! `finance_billing_correction_command`, over the C5b plans).
//! Approve recomputes `contract_billing_calculation` (landed C5b
//! port in `finance_business_contract_command`) and the
//! `billingHashInput` source hash; there is no landed zero-bill
//! decide twin (the revision-prepare hash in C5c hashes different
//! row sources at prepare time), so the decide hash below is
//! authored from the TS `billingHashInput` shape: contract id,
//! retained `contract_version`, live contract `source_hash`,
//! parsed billing input, recomputed result, and — only when a
//! retained parent run exists — parent id/version/hash, the
//! parsed contract terms and `String(revision_reason)`.
//! Reject never loads the contract, parent, calculation or
//! configuration evidence, exactly like TS.
//!
//! Write shape: the decision executes as one typed predicated
//! update on this unit using the admitted `approve_no_charge`
//! statement shape (`adapters/finance_owner_write.rs`) plus the
//! retained guard predicates (`finance_guard_business_billing_run_draft`:
//! draft at the expected version with no child bill, folded into
//! the update so a raced child defeats the write), and the
//! workflow receipt envelope is committed through the admitted
//! `finance_command_receipt` kind with the retained TS
//! `nativeFinanceCommit` values (landed C2/C3/C5c shape).
//! Composition owns the session, the `finance.approve`
//! permission, the `finance.accounting` purchase decision
//! (settle-existing; the TS wrapper passes no capability, so the
//! purchase-boundary default applies) and the serializable unit;
//! this module rechecks the decided facts and the Company (no
//! branch/department) scope. No `business_contracts` tool gate
//! applies to decides (TS checks the tool only on prepares).
use super::finance_billing_correction_command::{
    configuration_evidence, dimensions_json, sha256_hex, stored_content,
};
use super::finance_business_contract_command::{
    contract_billing_calculation, validate_billing_input, validate_decision_input,
    BillingCalculationResult, BusinessBillingInput, BusinessContractDecisionInput,
    PreparedBusinessBilling, PreparedBusinessContract, PreparedBusinessDecision,
};
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::finance_owner_write::{execute_command, OwnerWriteRepository};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::{Connection, PgConnection, Row};

pub(crate) type Error = PgTransactionError<BusinessError>;

const RECEIPT_KIND: &str = "finance_command_receipt";
const APPROVE_OPERATION: &str = "finance.business-zero.approve";
const REJECT_OPERATION: &str = "finance.business-zero.reject";

/// Organization-id actor for the owner fingerprint and the
/// independent-approver rule. Carries no session proof.
#[derive(Clone, Debug)]
pub struct FinanceZeroUsageBillCommandActor {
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

/// Facts composition already proved: the `finance.approve` grant
/// and the purchase decision (`withFinancePurchasedCommand`,
/// settle-existing). When package enforcement is disabled the
/// purchase fact is ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinanceZeroUsageBillCommandFacts {
    pub has_approve_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

/// Decided zero-usage bill result (`{id, status, version}`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecidedZeroUsageBillResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

struct ZeroBillRow {
    contract_id: String,
    contract_version: i64,
    version: i64,
    no_charge_status: Option<String>,
    created_by: String,
    input_json: String,
    contract_content_json: Option<String>,
    parent_run_id: Option<String>,
    parent_version: Option<i64>,
    revision_reason: Option<String>,
    source_hash: String,
}

struct ParentBillRow {
    id: String,
    version: i64,
    source_hash: String,
}

struct ContractRow {
    id: String,
    version: i64,
    status: String,
    content_json: String,
    source_hash: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ZERO_USAGE_BILL_COMMAND_UNAVAILABLE",
        "The zero-usage bill command is unavailable.",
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
    let kind = if status == 403 {
        FailureKind::Forbidden
    } else if status == 404 {
        FailureKind::NotFound
    } else if status == 409 {
        FailureKind::Conflict
    } else {
        FailureKind::InvalidInput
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

/// Snapshot lock for every table this command reads or writes
/// (landed C5b decide lock list: billing runs and contracts for
/// the decision, plus the configuration-evidence reads).
pub async fn lock_finance_zero_usage_bill_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_business_contracts,finance_business_billing_runs,finance_invoices,finance_invoice_line_versions,money_transaction_snapshots,finance_accounts,finance_parties,finance_charts,finance_book_rules,finance_dimension_definitions,finance_dimension_values,finance_tax_codes,finance_company_tools,decision_evidence IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn optional_string(value: &Option<String>) -> String {
    value
        .as_ref()
        .map_or_else(|| "null".to_owned(), |text| json_string(text))
}

/// Mirror `businessDecisionSchema` via the landed C5b validator
/// (expectedVersion positive; reason trimmed 3..2000).
pub fn validate_zero_usage_decision_input(
    input: &BusinessContractDecisionInput,
) -> Result<PreparedBusinessDecision, Error> {
    validate_decision_input(input).map_err(Error::from)
}

fn decision_json(decision: &PreparedBusinessDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason)
    )
}

/// Canonical parsed-billing JSON (landed C5b `billing_input_json`
/// shape: Zod output key order, month only when supplied).
fn billing_full_json(billing: &PreparedBusinessBilling) -> String {
    let month = billing.month.as_ref().map_or_else(String::new, |value| {
        format!(",\"month\":{}", json_string(value))
    });
    format!(
        "{{\"expectedVersion\":{}{},\"invoiceDate\":{},\"dueDate\":{},\"usageUnits\":{},\"usageEvidence\":{}}}",
        billing.expected_version,
        month,
        json_string(&billing.invoice_date),
        json_string(&billing.due_date),
        billing.usage_units,
        json_string(&billing.usage_evidence),
    )
}

fn billing_calculation_json(result: &BillingCalculationResult) -> String {
    let mut allocations = String::from("[");
    for (index, allocation) in result.allocations.iter().enumerate() {
        if index > 0 {
            allocations.push(',');
        }
        allocations.push_str(&format!(
            "{{\"key\":{},\"amount\":{}}}",
            json_string(&allocation.key),
            json_string(&allocation.amount)
        ));
    }
    allocations.push(']');
    let mut items = String::from("[");
    for (index, item) in result.items.iter().enumerate() {
        if index > 0 {
            items.push(',');
        }
        items.push_str(&format!(
            "{{\"key\":{},\"obligationKey\":{},\"name\":{},\"date\":{},\"accountId\":{},\"amount\":{}}}",
            json_string(&item.key),
            json_string(&item.obligation_key),
            json_string(&item.name),
            json_string(&item.date),
            json_string(&item.account_id),
            json_string(&item.amount),
        ));
    }
    items.push(']');
    format!(
        "{{\"serviceFrom\":{},\"serviceTo\":{},\"billingKey\":{},\"subtotal\":{},\"tax\":{},\"total\":{},\"allocations\":{},\"items\":{}}}",
        json_string(&result.service_from),
        json_string(&result.service_to),
        json_string(&result.billing_key),
        json_string(&result.subtotal),
        json_string(&result.tax),
        json_string(&result.total),
        allocations,
        items,
    )
}

/// Contract terms JSON for the parent-branch hash (landed C5c
/// `prepared_content_json` shape over the validated prepared
/// contract; the builder is private there, so it is carried here
/// in the same duplicated-helper shape as C5b/C5c).
fn prepared_terms_json(contract: &PreparedBusinessContract) -> String {
    let pricing = if contract.pricing_kind == "tier" {
        let mut tiers = String::from("[");
        for (index, tier) in contract.tiers.iter().enumerate() {
            if index > 0 {
                tiers.push(',');
            }
            let up_to = tier
                .up_to
                .map_or_else(|| "null".to_owned(), |value| value.to_string());
            tiers.push_str(&format!(
                "{{\"upTo\":{},\"unitPrice\":{}}}",
                up_to,
                json_string(&tier.unit_price)
            ));
        }
        tiers.push(']');
        format!("{{\"kind\":\"tier\",\"tiers\":{tiers}}}")
    } else {
        format!(
            "{{\"kind\":\"flat\",\"amount\":{}}}",
            json_string(contract.flat_amount.as_deref().unwrap_or_default())
        )
    };
    let tax_code = contract
        .tax_code
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(",\"taxCode\":{}", json_string(value))
        });
    let tax_account = contract
        .tax_account_id
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(",\"taxAccountId\":{}", json_string(value))
        });
    let parent = contract
        .parent_id
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(",\"parentId\":{}", json_string(value))
        });
    let mut obligations = String::from("[");
    for (index, obligation) in contract.obligations.iter().enumerate() {
        if index > 0 {
            obligations.push(',');
        }
        let mut milestones = String::from("[");
        for (mindex, milestone) in obligation.milestones.iter().enumerate() {
            if mindex > 0 {
                milestones.push(',');
            }
            milestones.push_str(&format!(
                "{{\"date\":{},\"weight\":{}}}",
                json_string(&milestone.date),
                milestone.weight,
            ));
        }
        milestones.push(']');
        obligations.push_str(&format!(
            "{{\"key\":{},\"name\":{},\"standalonePrice\":{},\"revenueAccountId\":{},\"mode\":{},\"milestones\":{}}}",
            json_string(&obligation.key),
            json_string(&obligation.name),
            json_string(&obligation.standalone_price),
            json_string(&obligation.revenue_account_id),
            json_string(&obligation.mode),
            milestones,
        ));
    }
    obligations.push(']');
    format!(
        "{{\"chartId\":{},\"partyId\":{},\"number\":{},\"name\":{},\"currency\":{},\"startDate\":{},\"endDate\":{}{},\"reason\":{},\"cycle\":{},\"pricing\":{},\"receivableAccountId\":{},\"deferredAccountId\":{},\"taxBps\":{}{}{},\"dimensions\":{},\"obligations\":{}}}",
        json_string(&contract.chart_id),
        json_string(&contract.party_id),
        json_string(&contract.number),
        json_string(&contract.name),
        json_string(&contract.currency),
        json_string(&contract.start_date),
        json_string(&contract.end_date),
        parent,
        json_string(&contract.reason),
        json_string(&contract.cycle),
        pricing,
        json_string(&contract.receivable_account_id),
        json_string(&contract.deferred_account_id),
        contract.tax_bps,
        tax_code,
        tax_account,
        dimensions_json(&contract.dimensions),
        obligations,
    )
}

/// TS `billingHashInput` over typed projections: contract id,
/// retained contract version, live contract hash, parsed billing
/// input, recomputed result; parent branch (id/version/hash,
/// terms, `String(revision_reason)`) only when a retained parent
/// run is present. JS `String(null)` is `"null"`; the revision
/// shape check makes a null reason with a parent unreachable, so
/// the `unwrap_or` is defensive only.
#[allow(clippy::too_many_arguments)]
fn billing_hash(
    contract_id: &str,
    contract_version: i64,
    contract_hash: &str,
    billing: &PreparedBusinessBilling,
    calculation: &BillingCalculationResult,
    parent: Option<&ParentBillRow>,
    content: &PreparedBusinessContract,
    revision_reason: Option<&str>,
) -> String {
    let base = format!(
        "{{\"contractId\":{},\"contractVersion\":{},\"contractHash\":{},\"input\":{},\"result\":{}",
        json_string(contract_id),
        contract_version,
        json_string(contract_hash),
        billing_full_json(billing),
        billing_calculation_json(calculation),
    );
    let text = match parent {
        Some(parent) => format!(
            "{base},\"parentBillId\":{},\"parentVersion\":{},\"parentHash\":{},\"terms\":{},\"reason\":{}}}",
            json_string(&parent.id),
            parent.version,
            json_string(&parent.source_hash),
            prepared_terms_json(content),
            json_string(revision_reason.unwrap_or("null")),
        ),
        None => format!("{base}}}"),
    };
    sha256_hex(&text)
}

fn fingerprint(
    actor: &FinanceZeroUsageBillCommandActor,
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

fn authority_value(actor: &FinanceZeroUsageBillCommandActor) -> Value {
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

fn authorize_purchase(facts: &FinanceZeroUsageBillCommandFacts) -> Result<(), Error> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

fn authorize_decide(facts: &FinanceZeroUsageBillCommandFacts) -> Result<(), Error> {
    authorize_purchase(facts)?;
    if !facts.has_approve_permission {
        return Err(permission_required());
    }
    Ok(())
}

/// Company Finance authority only (no branch/department scope),
/// after the permission check (landed C5c shape).
fn require_company_scope(actor: &FinanceZeroUsageBillCommandActor) -> Result<(), Error> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(rule(
            403,
            "COMPANY_FINANCE_REQUIRED",
            "A zero-usage bill decision requires Company Finance authority.",
        ));
    }
    Ok(())
}

fn same_person(actor: &FinanceZeroUsageBillCommandActor, created_by: &str) -> bool {
    actor.user_id == created_by
        || actor
            .person_user_ids
            .iter()
            .any(|linked| linked == created_by)
}

fn actor_coherent(actor: &FinanceZeroUsageBillCommandActor) -> bool {
    !actor.user_id.is_empty()
        && !actor.assignment_id.is_empty()
        && !actor.company_id.is_empty()
        && actor.company_id.encode_utf16().count() <= 200
}

struct ReceiptRow {
    operation: String,
    request_hash: String,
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
                result_json: row
                    .try_get::<Option<String>, _>("result_json")?
                    .ok_or_else(unavailable)?,
            })
        })
        .transpose()
}

/// Decide replay (TS `reviewReplay` port): binds the target id.
async fn replay_decide(
    c: &mut PgConnection,
    actor: &FinanceZeroUsageBillCommandActor,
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
    actor: &FinanceZeroUsageBillCommandActor,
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

async fn read_exists(c: &mut PgConnection, sql: String, binds: Vec<&str>) -> Result<bool, Error> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(bind);
    }
    let row = query.fetch_optional(&mut *c).await?;
    Ok(row.is_some())
}

async fn get_zero_bill(
    c: &mut PgConnection,
    company: &str,
    bill_id: &str,
) -> Result<Option<ZeroBillRow>, Error> {
    let sql = plan_sql("finance_rd_contract_zero_bill_row", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(bill_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ZeroBillRow {
            contract_id: row.try_get("contract_id")?,
            contract_version: row.try_get("contract_version")?,
            version: row.try_get("version")?,
            no_charge_status: row.try_get("no_charge_status")?,
            created_by: row.try_get("created_by")?,
            input_json: row.try_get("input_json")?,
            contract_content_json: row.try_get("contract_content_json")?,
            parent_run_id: row.try_get("parent_run_id")?,
            parent_version: row.try_get("parent_version")?,
            revision_reason: row.try_get("revision_reason")?,
            source_hash: row.try_get("source_hash")?,
        })
    })
    .transpose()
}

async fn has_child_bill(c: &mut PgConnection, bill_id: &str) -> Result<bool, Error> {
    let sql = plan_sql("finance_rd_contract_child_bill", 1).await?;
    read_exists(c, sql, vec![bill_id]).await
}

async fn get_contract(
    c: &mut PgConnection,
    company: &str,
    contract_id: &str,
) -> Result<Option<ContractRow>, Error> {
    let sql = plan_sql("finance_rd_contract_point", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(contract_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ContractRow {
            id: row.try_get("id")?,
            version: row.try_get("version")?,
            status: row.try_get("status")?,
            content_json: row.try_get("content_json")?,
            source_hash: row.try_get("source_hash")?,
        })
    })
    .transpose()
}

async fn get_parent_bill(
    c: &mut PgConnection,
    company: &str,
    parent_id: &str,
) -> Result<Option<ParentBillRow>, Error> {
    let sql = plan_sql("finance_rd_contract_parent_bill_row", 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(parent_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ParentBillRow {
            id: row.try_get("id")?,
            version: row.try_get("version")?,
            source_hash: row.try_get("source_hash")?,
        })
    })
    .transpose()
}

/// Parse retained billing input (`businessBillingSchema` over
/// `input_json`). Malformed retained content fails closed 503
/// (the TS Zod-throw surface is probed; see the lane REPORT).
fn stored_billing(input_json: &str) -> Result<PreparedBusinessBilling, Error> {
    let wire: BusinessBillingInput = serde_json::from_str(input_json).map_err(|_| unavailable())?;
    validate_billing_input(&wire).map_err(|_| unavailable())
}

/// TS `decideNoChargeBilling`, in TS order on this unit: replay,
/// retained zero row (version/draft/child), self-review, then
/// approve-only source recompute (contract load, retained-content
/// parse, retained-billing parse, calculation, configuration
/// evidence, parent version, `billingHashInput` hash, contract
/// status/version and zero subtotal/tax), then the predicated
/// decision update (admitted `approve_no_charge` shape plus the
/// `finance_guard_business_billing_run_draft` predicates) and
/// the receipt. Reject skips the recompute entirely.
pub struct DecideZeroUsageBill<'a> {
    pub actor: &'a FinanceZeroUsageBillCommandActor,
    pub facts: &'a FinanceZeroUsageBillCommandFacts,
    pub command: &'a CommandKey,
    pub bill_id: &'a str,
    pub action: &'a str,
    pub input: &'a BusinessContractDecisionInput,
    pub now: i64,
}

pub async fn decide_zero_usage_bill(
    c: &mut PgConnection,
    params: DecideZeroUsageBill<'_>,
) -> Result<DecidedZeroUsageBillResult, Error> {
    let DecideZeroUsageBill {
        actor,
        facts,
        command,
        bill_id,
        action,
        input,
        now,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let (status, operation) = match action {
        "approve" => ("approved", APPROVE_OPERATION),
        "reject" => ("rejected", REJECT_OPERATION),
        _ => {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Review the zero-usage bill decision.",
            ))
        }
    };
    authorize_decide(facts)?;
    require_company_scope(actor)?;
    let decision = validate_zero_usage_decision_input(input)?;
    let input_json = decision_json(&decision);
    if let Some(raw) = replay_decide(c, actor, command, operation, bill_id, &input_json).await? {
        let value: Value = serde_json::from_str(&raw).map_err(|_| unavailable())?;
        return Ok(DecidedZeroUsageBillResult {
            id: value
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            status: value
                .get("status")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?
                .to_owned(),
            version: value
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?,
        });
    }
    let changed = || {
        conflict(
            "ZERO_USAGE_BILL_CHANGED",
            "Refresh the current zero-usage edition before deciding.",
        )
    };
    let row = match get_zero_bill(c, &actor.company_id, bill_id).await? {
        Some(row)
            if row.version == decision.expected_version
                && row.no_charge_status.as_deref() == Some("draft") =>
        {
            row
        }
        _ => return Err(changed()),
    };
    if has_child_bill(c, bill_id).await? {
        return Err(changed());
    }
    if same_person(actor, &row.created_by) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "Another Finance approver must review the zero-usage evidence.",
        ));
    }
    if action == "approve" {
        let contract = get_contract(c, &actor.company_id, &row.contract_id)
            .await?
            .ok_or_else(|| rule(404, "CONTRACT_NOT_FOUND", "Business contract not found."))?;
        // `contract_content_json ?? contract.content_json`: the
        // retained revision snapshot wins when present (even
        // malformed, which then fails closed 503 in stored_content).
        let content_text = row
            .contract_content_json
            .as_deref()
            .unwrap_or(&contract.content_json);
        let content = stored_content(content_text, None, None)?;
        let billing = stored_billing(&row.input_json)?;
        let calculation = contract_billing_calculation(&content, &billing)?;
        let _evidence = configuration_evidence(c, &actor.company_id, &content).await?;
        let parent = match &row.parent_run_id {
            Some(parent_id) => get_parent_bill(c, &actor.company_id, parent_id).await?,
            None => None,
        };
        if row.parent_run_id.is_some()
            && parent
                .as_ref()
                .is_none_or(|parent| Some(parent.version) != row.parent_version)
        {
            return Err(conflict(
                "BILLING_REVISION_SOURCE_CHANGED",
                "The retained previous billing edition changed. Prepare a fresh correction.",
            ));
        }
        let hash = billing_hash(
            &contract.id,
            row.contract_version,
            &contract.source_hash,
            &billing,
            &calculation,
            parent.as_ref(),
            &content,
            row.revision_reason.as_deref(),
        );
        let status_ok = if row.parent_run_id.is_some() {
            matches!(
                contract.status.as_str(),
                "active" | "cancelled" | "superseded"
            )
        } else {
            contract.status == "active"
        };
        if !status_ok
            || contract.version != row.contract_version
            || hash != row.source_hash
            || calculation.subtotal != "0.00"
            || calculation.tax != "0.00"
        {
            return Err(conflict(
                "ZERO_USAGE_EVIDENCE_CHANGED",
                "Reproduce this retained zero-usage edition and its approved contract evidence before review.",
            ));
        }
    }
    // Retained draft guard condition, rechecked from the row read
    // above and folded into the update itself (draft at the
    // expected version, invoiced rows excluded, no child bill):
    // a raced child or superseding decide defeats the write.
    let updated = sqlx::query(
        "UPDATE finance_business_billing_runs SET no_charge_status=$1,reviewed_by=$2,review_reason=$3,version=version+1 WHERE id=$4 AND company_id=$5 AND version=$6 AND invoice_id IS NULL AND no_charge_status='draft' AND NOT EXISTS(SELECT 1 FROM finance_business_billing_runs child WHERE child.parent_run_id=$4)",
    )
    .bind(status)
    .bind(&actor.user_id)
    .bind(&decision.reason)
    .bind(bill_id)
    .bind(&actor.company_id)
    .bind(decision.expected_version)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(changed());
    }
    let result = DecidedZeroUsageBillResult {
        id: bill_id.to_owned(),
        status: status.to_owned(),
        version: decision.expected_version + 1,
    };
    let hash = fingerprint(actor, operation, bill_id, &input_json);
    commit_receipt(
        c,
        actor,
        ReceiptCommit {
            operation,
            record_id: bill_id,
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

    fn decision_wire(expected_version: u64, reason: &str) -> BusinessContractDecisionInput {
        serde_json::from_value(json!({
            "expectedVersion": expected_version,
            "reason": reason,
        }))
        .expect("wire decision parses")
    }

    fn actor() -> FinanceZeroUsageBillCommandActor {
        FinanceZeroUsageBillCommandActor {
            user_id: "reviewer".to_owned(),
            assignment_id: "assignment".to_owned(),
            role: "finance_approver".to_owned(),
            authority: None,
            iam: None,
            company_id: "company".to_owned(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
        }
    }

    #[test]
    fn decision_validation_mirrors_business_decision_schema() {
        let ok =
            validate_zero_usage_decision_input(&decision_wire(1, "Reviewed zero usage evidence"))
                .expect("valid decision");
        assert_eq!(ok.expected_version, 1);
        assert_eq!(ok.reason, "Reviewed zero usage evidence");
        let trimmed = validate_zero_usage_decision_input(&decision_wire(
            2,
            "  Reviewed zero usage evidence  ",
        ))
        .expect("trimmed decision");
        assert_eq!(trimmed.reason, "Reviewed zero usage evidence");
        assert_eq!(
            decision_json(&trimmed),
            "{\"expectedVersion\":2,\"reason\":\"Reviewed zero usage evidence\"}"
        );
        let short = validate_zero_usage_decision_input(&decision_wire(1, " ab "))
            .expect_err("short reason rejected");
        assert_eq!(error_code(&short), "VALIDATION_FAILED");
        let zero =
            validate_zero_usage_decision_input(&decision_wire(0, "Reviewed zero usage evidence"))
                .expect_err("zero version rejected");
        assert_eq!(error_code(&zero), "VALIDATION_FAILED");
    }

    #[test]
    fn billing_json_omits_absent_month_and_keeps_key_order() {
        let billing = PreparedBusinessBilling {
            expected_version: 2,
            month: None,
            invoice_date: "2026-09-16".to_owned(),
            due_date: "2026-09-30".to_owned(),
            usage_units: 0,
            usage_evidence: "Meter read zero".to_owned(),
        };
        assert_eq!(
            billing_full_json(&billing),
            "{\"expectedVersion\":2,\"invoiceDate\":\"2026-09-16\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"Meter read zero\"}"
        );
        let monthly = PreparedBusinessBilling {
            month: Some("2026-09".to_owned()),
            ..billing
        };
        assert_eq!(
            billing_full_json(&monthly),
            "{\"expectedVersion\":2,\"month\":\"2026-09\",\"invoiceDate\":\"2026-09-16\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"Meter read zero\"}"
        );
    }

    #[test]
    fn billing_hash_parent_branch_shape_is_pinned() {
        let billing = PreparedBusinessBilling {
            expected_version: 2,
            month: None,
            invoice_date: "2026-09-16".to_owned(),
            due_date: "2026-09-30".to_owned(),
            usage_units: 0,
            usage_evidence: "Meter read zero".to_owned(),
        };
        let calculation = BillingCalculationResult {
            service_from: "2026-09-16".to_owned(),
            service_to: "2026-09-30".to_owned(),
            billing_key: "2026-09".to_owned(),
            subtotal: "0.00".to_owned(),
            tax: "0.00".to_owned(),
            total: "0.00".to_owned(),
            allocations: vec![],
            items: vec![],
        };
        let content = PreparedBusinessContract {
            chart_id: "chart".to_owned(),
            party_id: "customer".to_owned(),
            number: "SERVICE-1".to_owned(),
            name: "Signed monthly service".to_owned(),
            currency: "THB".to_owned(),
            start_date: "2026-09-16".to_owned(),
            end_date: "2026-10-31".to_owned(),
            parent_id: None,
            expected_version: None,
            reason: "Signed independent service evidence".to_owned(),
            cycle: "monthly".to_owned(),
            pricing_kind: "flat".to_owned(),
            flat_amount: Some("100.00".to_owned()),
            tiers: vec![],
            receivable_account_id: "ar".to_owned(),
            deferred_account_id: "def".to_owned(),
            tax_bps: 0,
            tax_code: None,
            tax_account_id: None,
            dimensions: std::collections::BTreeMap::new(),
            obligations: vec![],
        };
        let bare = billing_hash(
            "contract-1",
            2,
            "contract-hash",
            &billing,
            &calculation,
            None,
            &content,
            None,
        );
        let bare_text = "{\"contractId\":\"contract-1\",\"contractVersion\":2,\"contractHash\":\"contract-hash\",\"input\":{\"expectedVersion\":2,\"invoiceDate\":\"2026-09-16\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"Meter read zero\"},\"result\":{\"serviceFrom\":\"2026-09-16\",\"serviceTo\":\"2026-09-30\",\"billingKey\":\"2026-09\",\"subtotal\":\"0.00\",\"tax\":\"0.00\",\"total\":\"0.00\",\"allocations\":[],\"items\":[]}}";
        assert_eq!(bare, sha256_hex(bare_text));
        let parent = ParentBillRow {
            id: "bill-parent".to_owned(),
            version: 3,
            source_hash: "parent-hash".to_owned(),
        };
        let with_parent = billing_hash(
            "contract-1",
            2,
            "contract-hash",
            &billing,
            &calculation,
            Some(&parent),
            &content,
            Some("Correct the zero usage window"),
        );
        assert_ne!(with_parent, bare);
        let null_reason = billing_hash(
            "contract-1",
            2,
            "contract-hash",
            &billing,
            &calculation,
            Some(&parent),
            &content,
            None,
        );
        assert_ne!(null_reason, with_parent);
    }

    #[test]
    fn same_person_covers_linked_alias() {
        let mut linked = actor();
        linked.person_user_ids = vec!["preparer-alias".to_owned()];
        assert!(same_person(&linked, "preparer-alias"));
        assert!(same_person(&linked, "reviewer"));
        assert!(!same_person(&linked, "someone-else"));
        assert!(actor_coherent(&linked));
        let mut scoped = actor();
        scoped.branch_id = Some("branch".to_owned());
        assert!(require_company_scope(&scoped).is_err());
    }
}
