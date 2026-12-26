//! Application ports and use cases for the seven payroll-run writes.
//! Each use case mirrors its retained TypeScript application function in
//! gate order, read order and effect order; the store executes reads,
//! guards, locks and statements inside the caller's serializable unit,
//! and cross-owner effects (money, journal, files, attachments,
//! notifications, module/feature guards, purchase, benefits) sit behind
//! composition ports. Replay identity is the payroll-run CommandIdentity
//! shape (see the lane report for the retained-hash deviation).

use super::domain::{
    AccrualItemRow, AdjustmentCreateInput, AdjustmentEditInput, AdjustmentValues, CorrectionDecisionInput,
    CorrectionRequestInput, EditRow, ExportItemRow, ExportRunRow, MappingRow, PackRow, PayGroupFact,
    PeriodRow, PostInput, PostRunRow, RunWritesActor, SourceGuardRun, SubmitReviewInput, SubmitRunRow,
    TimeSourceRow, ValidAccountRow, business, conflict, csv_cell, invalid, minor_to_decimal,
    not_found, require_company_scope, require_permission, unavailable, valid_command_key,
};
use crate::adapters::native_r3_payroll_deferred::{
    DeferredPorts, Purpose, recognized_thai_pack, sha256_hex,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Boxed future returned by the owner store and composition ports.
pub type RunWriteFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// `snapshotMoney` request (finance company-money contract, scale 2 THB
/// calls on these routes).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyRequest {
    pub source_type: String,
    pub source_id: String,
    pub amount_kind: String,
    pub transaction_date: String,
    pub currency: String,
    pub currency_scale: i64,
    pub amount_units: String,
}

/// Finance money-snapshot port. Composition binds the finance
/// `money_snapshot` assembly on the caller's connection; a missing port
/// fails closed with `PAYROLL_MONEY_PORT_UNAVAILABLE`.
pub trait PayrollMoneyPort: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RunWritesActor,
        request: &'a MoneyRequest,
    ) -> RunWriteFuture<'a, ()>;
}

/// One prepared journal line (finance `JournalLineInput` shape).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalLineOut {
    pub account_id: String,
    pub description: String,
    pub debit: String,
    pub credit: String,
    pub dimensions: BTreeMap<String, String>,
}

/// Finance journal planning request (preview only on these routes).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalPrepareRequest {
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub currency: String,
    pub memo: String,
    pub source_type: String,
    pub source_id: String,
    pub lines: Vec<JournalLineOut>,
}

/// Finance journal planning port. Composition adapts the request onto
/// the finance `prepare_journal` assembly (the retained preview
/// discards the prepared steps; the caller unit always rolls back).
pub trait PayrollJournalPreparePort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RunWritesActor,
        request: &'a JournalPrepareRequest,
    ) -> RunWriteFuture<'a, String>;
}

pub fn journal_port_unavailable() -> BusinessError {
    business(
        FailureKind::Unavailable,
        "PAYROLL_FINANCE_JOURNAL_PORT_UNAVAILABLE",
        "The Finance payroll journal port is unavailable.",
    )
}

/// Object-storage put port (export-review file write, before commit in
/// the retained flow). A missing port fails closed with
/// `PAYROLL_REVIEW_EXPORT_UNAVAILABLE`.
pub trait PayrollFilePutPort: Send + Sync {
    fn put<'a>(
        &'a self,
        key: &'a str,
        body: &'a [u8],
        content_type: &'a str,
        metadata: &'a BTreeMap<String, String>,
    ) -> RunWriteFuture<'a, ()>;
}

/// One binding context (`prepareAttachmentBinding` contract context).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingContext {
    pub purpose_key: String,
    pub component_ref: String,
}

/// Retained `prepareAttachmentBinding` inputs for the correction request
/// (`targetType "payroll_run"`, bindingType `"payroll_correction_request"`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingRequest {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub attachment_set_ids: Vec<String>,
    pub contexts: Vec<BindingContext>,
    pub target_id: String,
    pub expected_target_version: i64,
    pub command_id: String,
    pub binding_id: String,
    pub now: i64,
}

/// One Files bind step: `$n`-numbered SQL plus ordered binds, executed
/// verbatim by the port adapter at the retained tail position.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingStep {
    pub sql: String,
    pub binds: Vec<Value>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PreparedBinding {
    pub steps: Vec<BindingStep>,
}

/// Files-owned attachment binding port (composition binds the real Files
/// assembly; guards run inside `prepare` on the caller's connection).
pub trait PayrollAttachmentBindingPort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a BindingRequest,
    ) -> RunWriteFuture<'a, PreparedBinding>;

    fn apply_steps<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a BindingRequest,
        prepared: &'a PreparedBinding,
    ) -> RunWriteFuture<'a, ()>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationRequest {
    pub company_id: String,
    pub recipient_user_id: String,
    pub record_type: String,
    pub record_id: String,
    pub record_version: i64,
    pub message: String,
    pub statement_id: String,
    pub now: i64,
}

/// Collaboration notification port (composition binds the native
/// notification planner on the caller's connection).
pub trait PayrollNotificationPort: Send + Sync {
    fn notify<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a NotificationRequest,
    ) -> RunWriteFuture<'a, ()>;
}

/// Production module/feature port (`assertProductionModuleEnabled` +
/// `productionFeatureGuard`). Absent port: both checks skipped (the
/// deferred-slice wave-2 deviation; composition binds the pms port).
pub trait PayrollModulePort: Send + Sync {
    fn assert_enabled<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        module: &str,
    ) -> RunWriteFuture<'a, ()>;

    fn feature_guard<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &str,
        company_id: &str,
        module: &str,
    ) -> RunWriteFuture<'a, ()>;
}

/// Receipt/audit/outbox finish request (payroll-run ledger shape).
#[derive(Clone, Debug)]
pub struct FinishRequest {
    pub key: String,
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub version: i64,
    pub now: i64,
    pub user_id: String,
    pub assignment_id: String,
    pub authority_json: String,
    pub company_id: String,
}

/// Owner store bound to one caller unit (serializable transaction).
/// Reads return typed DTOs or wide JSON values; `guard` executes the
/// registry condition and fails with the supplied business error;
/// `lock`/`statement` execute registry SQL verbatim.
pub trait RunWriteStore: Send {
    /// Caller-unit connection for composition ports; `None` only in
    /// test fakes (every port call then fails closed).
    fn connection(&mut self) -> Option<&mut PgConnection>;

    fn replay<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        request_hash: &'a str,
    ) -> RunWriteFuture<'a, Option<Value>>;

    fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> RunWriteFuture<'a, ()>;

    fn guard<'a>(
        &'a mut self,
        kind: &'a str,
        binds: Vec<Value>,
        fail: BusinessError,
    ) -> RunWriteFuture<'a, ()>;

    fn lock<'a>(&'a mut self, kind: &'a str, binds: Vec<Value>) -> RunWriteFuture<'a, ()>;

    fn statement<'a>(&'a mut self, kind: &'a str, binds: Vec<Value>) -> RunWriteFuture<'a, ()>;

    fn adj_original_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<Value>>;

    fn adj_original_item<'a>(
        &'a mut self,
        item_id: &'a str,
        run_id: &'a str,
    ) -> RunWriteFuture<'a, Option<Value>>;

    fn adj_original_slips<'a>(
        &'a mut self,
        run_id: &'a str,
        item_id: &'a str,
    ) -> RunWriteFuture<'a, Vec<Value>>;

    fn adj_time_sources<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        ids: &'a [String],
    ) -> RunWriteFuture<'a, Vec<TimeSourceRow>>;

    fn adj_edit_row<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<EditRow>>;

    fn country_pack<'a>(&'a mut self, pack_id: &'a str) -> RunWriteFuture<'a, Option<PackRow>>;

    fn pay_group<'a>(
        &'a mut self,
        pay_group_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<PayGroupFact>>;

    fn correction_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<super::domain::CorrectionRunRow>>;

    fn correction_detail<'a>(
        &'a mut self,
        correction_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<super::domain::CorrectionDetailRow>>;

    fn submit_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<SubmitRunRow>>;

    fn source_guards_run<'a>(
        &'a mut self,
        run_id: &'a str,
    ) -> RunWriteFuture<'a, Option<SourceGuardRun>>;

    fn source_rows<'a>(&'a mut self, run_id: &'a str) -> RunWriteFuture<'a, Vec<Value>>;

    fn export_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<ExportRunRow>>;

    fn export_existing<'a>(
        &'a mut self,
        run_id: &'a str,
        revision: i64,
    ) -> RunWriteFuture<'a, Option<String>>;

    fn export_items<'a>(
        &'a mut self,
        run_id: &'a str,
    ) -> RunWriteFuture<'a, Vec<ExportItemRow>>;

    fn post_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<PostRunRow>>;

    fn approved_mapping<'a>(
        &'a mut self,
        company_id: &'a str,
        pay_group_id: &'a str,
        mapping_id: Option<&'a str>,
    ) -> RunWriteFuture<'a, Option<MappingRow>>;

    fn periods<'a>(
        &'a mut self,
        company_id: &'a str,
        date: &'a str,
        date2: &'a str,
    ) -> RunWriteFuture<'a, Vec<PeriodRow>>;

    fn next_periods<'a>(
        &'a mut self,
        company_id: &'a str,
        from_date: &'a str,
    ) -> RunWriteFuture<'a, Vec<PeriodRow>>;

    fn accrual_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<super::domain::AccrualRunRow>>;

    fn accrual_items<'a>(
        &'a mut self,
        run_id: &'a str,
    ) -> RunWriteFuture<'a, Vec<AccrualItemRow>>;

    fn accrual_valid<'a>(
        &'a mut self,
        company_id: &'a str,
        chart_id: &'a str,
        ids_json: &'a str,
    ) -> RunWriteFuture<'a, Vec<ValidAccountRow>>;
}

/// Benefits-owner source guards (`guard29`/`guard30` in the retained
/// readiness repository). Composition binds the benefits assembly on
/// the caller's connection; a missing port fails closed in
/// `source_guards`.
pub trait PayrollBenefitGuardPort: Send + Sync {
    fn benefit_count_guard<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        engagement_id: &'a str,
        currency: &'a str,
        period_end: &'a str,
        period_start: &'a str,
        count: i64,
    ) -> RunWriteFuture<'a, ()>;

    fn benefit_row_guard<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        benefit_id: &'a str,
        engagement_id: &'a str,
        employee_deduction_minor: i64,
        employer_cost_minor: i64,
    ) -> RunWriteFuture<'a, ()>;
}

/// Everything cross-owner the seven writes need. `deferred` carries the
/// owner Thai/adjustment ports plus composition purchase/benefits/
/// enforcement ports (deferred-slice semantics); `read` is the deferred
/// read store used for readiness/source-fresh recomputation.
pub struct RunWritePorts {
    pub deferred: DeferredPorts,
    pub read: Option<Arc<dyn crate::adapters::native_r3_payroll_deferred::PayrollDeferredRead>>,
    pub money: Option<Arc<dyn PayrollMoneyPort>>,
    pub journal: Option<Arc<dyn PayrollJournalPreparePort>>,
    pub files: Option<Arc<dyn PayrollFilePutPort>>,
    pub attachments: Option<Arc<dyn PayrollAttachmentBindingPort>>,
    pub notifications: Option<Arc<dyn PayrollNotificationPort>>,
    pub modules: Option<Arc<dyn PayrollModulePort>>,
    pub benefit_guards: Option<Arc<dyn PayrollBenefitGuardPort>>,
    pub now_ms: Option<i64>,
}

impl RunWritePorts {
    pub fn now(&self) -> i64 {
        self.now_ms.unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or_default()
        })
    }

    async fn require_purchase(
        &self,
        actor: &RunWritesActor,
        purpose: Purpose,
    ) -> Result<(), BusinessError> {
        match &self.deferred.purchase {
            Some(port) => {
                port.require(&actor.company_id, "people.payroll", purpose).await
            }
            None => Ok(()),
        }
    }

    async fn module_enabled<S: RunWriteStore>(
        &self,
        store: &mut S,
        actor: &RunWritesActor,
    ) -> Result<(), BusinessError> {
        if let Some(port) = &self.modules {
            let connection = store.connection().ok_or_else(connection_unavailable)?;
            port.assert_enabled(connection, &actor.company_id, "people_payroll")
                .await?;
        }
        Ok(())
    }

    async fn feature_guard<S: RunWriteStore>(
        &self,
        store: &mut S,
        actor: &RunWritesActor,
        key: &str,
    ) -> Result<(), BusinessError> {
        if let Some(port) = &self.modules {
            let connection = store.connection().ok_or_else(connection_unavailable)?;
            port.feature_guard(connection, key, &actor.company_id, "people_payroll")
                .await?;
        }
        Ok(())
    }
}

fn connection_unavailable() -> BusinessError {
    business(
        FailureKind::Unavailable,
        "PAYROLL_CONNECTION_UNAVAILABLE",
        "The caller transaction connection is unavailable.",
    )
}

fn money_unavailable() -> BusinessError {
    business(
        FailureKind::Unavailable,
        "PAYROLL_MONEY_PORT_UNAVAILABLE",
        "The Finance money-snapshot port is unavailable.",
    )
}

fn notification_unavailable() -> BusinessError {
    business(
        FailureKind::Unavailable,
        "NOTIFICATION_PORT_UNAVAILABLE",
        "The payroll notification port is unavailable.",
    )
}

/// Retained `commands.commit` key guard (runs before replay).
fn require_command_key(key: &str) -> Result<(), BusinessError> {
    if valid_command_key(key) {
        Ok(())
    } else {
        Err(business(
            FailureKind::InvalidInput,
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        ))
    }
}

fn request_hash(
    actor: &RunWritesActor,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> String {
    let identity = json!({
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
        "role": actor.role,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "operation": operation,
        "recordId": record_id,
        "input": input,
    });
    sha256_hex(&identity.to_string())
}

/// Replay first (history purchase on a hit), else settle-existing
/// purchase, mirroring the retained purchased-command wrapper outcome.
async fn replay_or_purchase<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    key: &str,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> Result<Option<Value>, BusinessError> {
    require_command_key(key)?;
    let hash = request_hash(actor, operation, record_id, input);
    if let Some(previous) = store.replay(key, operation, record_id, &hash).await? {
        ports.require_purchase(actor, Purpose::History).await?;
        return Ok(Some(previous));
    }
    ports
        .require_purchase(actor, Purpose::SettleExisting)
        .await?;
    Ok(None)
}

struct FinishRequestInput<'a> {
    actor: &'a RunWritesActor,
    key: &'a str,
    operation: &'a str,
    record_id: &'a str,
    input: &'a Value,
    result: Value,
    version: i64,
    now: i64,
}

fn finish_request(input: FinishRequestInput) -> FinishRequest {
    let FinishRequestInput {
        actor,
        key,
        operation,
        record_id,
        input,
        result,
        version,
        now,
    } = input;
    FinishRequest {
        key: key.to_owned(),
        operation: operation.to_owned(),
        record_id: record_id.to_owned(),
        request_hash: request_hash(actor, operation, record_id, input),
        result,
        version,
        now,
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        authority_json: actor.authority_json(),
        company_id: actor.company_id.clone(),
    }
}

fn text_field(row: &Value, field: &str) -> Option<String> {
    match row.get(field) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => number.as_i64().map(|v| v.to_string()),
        _ => None,
    }
}

fn i64_field(row: &Value, field: &str) -> Option<i64> {
    match row.get(field) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|f| f as i64)),
        Some(Value::String(text)) => text.parse().ok(),
        _ => None,
    }
}

fn parse_object(raw: &str) -> Result<Value, BusinessError> {
    serde_json::from_str(raw).map_err(|_| unavailable())
}

/// Retained `originalSource`: posted run + posted item + exactly one slip.
async fn original_source<S: RunWriteStore>(
    store: &mut S,
    company_id: &str,
    run_id: &str,
    item_id: &str,
) -> Result<Value, BusinessError> {
    let run = store.adj_original_run(run_id, company_id).await?;
    let item = store.adj_original_item(item_id, run_id).await?;
    let (Some(run), Some(item)) = (run, item) else {
        return Err(conflict(
            "PAYROLL_ADJUSTMENT_SOURCE_NOT_FOUND",
            "Select a posted statutory employee item in this Company.",
        ));
    };
    let slips = store.adj_original_slips(run_id, item_id).await?;
    if slips.len() != 1 {
        return Err(conflict(
            "PAYROLL_ADJUSTMENT_SLIP_REQUIRED",
            "The original posted employee payslip must be retained before correction.",
        ));
    }
    Ok(json!({"run": run, "item": item, "slips": slips}))
}

/// Retained `timeSources` evidence gate over the original snapshot.
async fn time_sources<S: RunWriteStore>(
    store: &mut S,
    origin: &Value,
    values: &AdjustmentValues,
) -> Result<Vec<TimeSourceRow>, BusinessError> {
    let mut ids = values.time_entry_ids.clone();
    ids.sort();
    ids.dedup();
    if ids.len() != values.time_entry_ids.len() {
        return Err(invalid("Select each late time source once."));
    }
    let item = origin.get("item").cloned().unwrap_or(Value::Null);
    let run = origin.get("run").cloned().unwrap_or(Value::Null);
    let engagement_id = text_field(&item, "engagement_id").ok_or_else(unavailable)?;
    let company_id = text_field(&run, "company_id").ok_or_else(unavailable)?;
    let period_start = text_field(&run, "period_start").ok_or_else(unavailable)?;
    let period_end = text_field(&run, "period_end").ok_or_else(unavailable)?;
    let entries = store
        .adj_time_sources(&engagement_id, &company_id, &ids)
        .await?;
    let original_entries: Vec<String> = item
        .pointer("/input_snapshot_json")
        .and_then(Value::as_str)
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|doc| doc.pointer("/hours/entries").cloned())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let invalid_time = || {
        invalid(
            "Use independently approved late overtime, within the original work period, with zero regular hours and absent from its posted inputs.",
        )
    };
    if entries.len() != ids.len()
        || entries.iter().any(|entry| {
            entry.work_date < period_start
                || entry.work_date > period_end
                || entry.regular_hours != 0.0
                || entry.overtime_hours <= 0.0
                || original_entries.contains(&entry.id)
        })
    {
        return Err(invalid_time());
    }
    let assignments: Vec<Value> = item
        .pointer("/input_snapshot_json")
        .and_then(Value::as_str)
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|doc| doc.pointer("/costAssignments").cloned())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    for entry in &entries {
        let covered: Vec<&Value> = assignments
            .iter()
            .filter(|cost| {
                let from = cost.get("effective_from").and_then(Value::as_str).unwrap_or("");
                let to = cost.get("effective_to").and_then(Value::as_str);
                from <= entry.work_date.as_str()
                    && (to.is_none() || to.unwrap_or("") >= entry.work_date.as_str())
            })
            .collect();
        let cost_ok = covered.len() == 1
            && covered[0].get("evidence_status").and_then(Value::as_str) == Some("verified")
            && entry.cost_assignment_id.as_deref()
                == covered[0].get("id").and_then(Value::as_str)
            && entry.cost_branch_id.as_deref()
                == covered[0].get("branch_id").and_then(Value::as_str)
            && entry.cost_department_id.as_deref()
                == covered[0].get("department_id").and_then(Value::as_str);
        if !cost_ok {
            return Err(invalid(
                "Late time must retain the verified original work placement.",
            ));
        }
    }
    if values.taxable_arrears_minor + values.non_taxable_arrears_minor == 0 && entries.is_empty()
    {
        return Err(invalid(
            "Record an evidenced arrear or an approved late overtime source.",
        ));
    }
    Ok(entries)
}

/// Retained `revisionStatements`: two money snapshots, the revision row,
/// then one claim row per requested time id (retained order).
struct RevisionStatements<'a> {
    run_id: &'a str,
    revision: i64,
    pay_date: &'a str,
    values: &'a AdjustmentValues,
    key: &'a str,
}

async fn revision_statements<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    revision_statements: &RevisionStatements<'_>,
) -> Result<(), BusinessError> {
    let &RevisionStatements {
        run_id,
        revision,
        pay_date,
        values,
        key,
    } = revision_statements;
    let now = ports.now();
    let revision_id = format!("payroll-adjustment-revision-{key}");
    let money = ports.money.as_ref().ok_or_else(money_unavailable)?;
    money
        .snapshot(
            store.connection().ok_or_else(connection_unavailable)?,
            actor,
            &MoneyRequest {
                source_type: "payroll_adjustment_revision".into(),
                source_id: revision_id.clone(),
                amount_kind: "taxable_arrears".into(),
                transaction_date: pay_date.to_owned(),
                currency: "THB".into(),
                currency_scale: 2,
                amount_units: values.taxable_arrears_minor.to_string(),
            },
        )
        .await?;
    money
        .snapshot(
            store.connection().ok_or_else(connection_unavailable)?,
            actor,
            &MoneyRequest {
                source_type: "payroll_adjustment_revision".into(),
                source_id: revision_id.clone(),
                amount_kind: "non_taxable_arrears".into(),
                transaction_date: pay_date.to_owned(),
                currency: "THB".into(),
                currency_scale: 2,
                amount_units: values.non_taxable_arrears_minor.to_string(),
            },
        )
        .await?;
    let mut sorted_ids = values.time_entry_ids.clone();
    sorted_ids.sort();
    store
        .statement(
            "pp_payroll_adjustments_stmt_1",
            vec![
                json!(revision_id),
                json!(run_id),
                json!(revision),
                json!(values.taxable_arrears_minor),
                json!(values.non_taxable_arrears_minor),
                json!(values.social_security_wage_minor),
                json!(serde_json::to_string(&sorted_ids).unwrap_or_else(|_| "[]".into())),
                json!(values.reason),
                json!(values.evidence_ref),
                json!(actor.user_id),
                json!(key),
                json!(now),
            ],
        )
        .await?;
    for time_id in &values.time_entry_ids {
        store
            .statement(
                "pp_payroll_adjustments_stmt_2",
                vec![json!(run_id), json!(revision), json!(time_id)],
            )
            .await?;
    }
    Ok(())
}

/// Retained `thaiPackForRun` recognition half (pack + pay-group facts).
async fn recognized_pack<S: RunWriteStore>(
    store: &mut S,
    pack_id: &str,
    pay_group_id: &str,
    company_id: &str,
    pay_date: &str,
) -> Result<String, BusinessError> {
    let row = store.country_pack(pack_id).await?;
    let Some(row) = row else {
        return Err(conflict(
            "PAYROLL_COUNTRY_PACK_INACTIVE",
            "The selected payroll rule pack is not active.",
        ));
    };
    if row.status != "active" {
        return Err(conflict(
            "PAYROLL_COUNTRY_PACK_INACTIVE",
            "The selected payroll rule pack is not active.",
        ));
    }
    let rules = parse_object(&row.rules_json)?;
    let digest = recognized_thai_pack(&rules, &row.country_code, &row.version)?;
    let effective_from = rules
        .pointer("/rules/effectiveFrom")
        .or_else(|| rules.pointer("/effectiveFrom"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let effective_to = rules
        .pointer("/rules/effectiveTo")
        .or_else(|| rules.pointer("/effectiveTo"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if row.adapter_id != crate::adapters::native_r3_payroll_deferred::THAI_ADAPTER_ID
        || row.source_digest != digest
        || pay_date < effective_from
        || pay_date > effective_to
    {
        return Err(conflict(
            "PAYROLL_COUNTRY_PACK_NOT_EFFECTIVE",
            "The adapter and immutable rule evidence must be effective on the pay date.",
        ));
    }
    let group = store.pay_group(pay_group_id, company_id).await?;
    let Some(group) = group else {
        return Err(conflict(
            "PAYROLL_FREQUENCY_ADAPTER_UNSUPPORTED",
            "This Thai adapter aggregates salaried, daily and hourly wages in a monthly Section 33 pay group.",
        ));
    };
    if group.country_code != "TH" || group.currency != "THB" || group.frequency != "monthly" {
        return Err(conflict(
            "PAYROLL_FREQUENCY_ADAPTER_UNSUPPORTED",
            "This Thai adapter aggregates salaried, daily and hourly wages in a monthly Section 33 pay group.",
        ));
    }
    Ok(digest)
}

/// `POST payroll/runs/{id}/adjustments` (`createPayrollAdjustment`).
pub async fn create_adjustment<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    original_run_id: &str,
    input: &AdjustmentCreateInput,
    key: &str,
) -> Result<Value, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    require_company_scope(
        actor,
        "Use a Company Payroll assignment for a posted-payroll adjustment.",
    )?;
    let id = format!("payrun-adjustment-{key}");
    let replay_input = json!({
        "originalRunId": original_run_id,
        "expectedVersion": input.expected_version,
        "originalItemId": input.original_item_id,
        "countryPackId": input.country_pack_id,
        "payDate": input.pay_date,
        "sourceRef": input.source_ref,
        "values": {
            "taxableArrearsMinor": input.values.taxable_arrears_minor,
            "nonTaxableArrearsMinor": input.values.non_taxable_arrears_minor,
            "socialSecurityWageMinor": input.values.social_security_wage_minor,
            "timeEntryIds": input.values.time_entry_ids,
            "reason": input.values.reason,
            "evidenceRef": input.values.evidence_ref,
        },
    });
    if let Some(previous) = replay_or_purchase(
        store,
        ports,
        actor,
        key,
        "people.payroll.adjustment.create",
        &id,
        &replay_input,
    )
    .await?
    {
        return Ok(previous);
    }
    ports.module_enabled(store, actor).await?;
    let origin = original_source(
        store,
        &actor.company_id,
        original_run_id,
        &input.original_item_id,
    )
    .await?;
    let run = origin.get("run").cloned().unwrap_or(Value::Null);
    let item = origin.get("item").cloned().unwrap_or(Value::Null);
    if i64_field(&run, "version") != Some(input.expected_version) {
        return Err(conflict(
            "PAYROLL_ADJUSTMENT_SOURCE_CHANGED",
            "Reload the original posted payroll before preparing its correction.",
        ));
    }
    let origin_pay_date = text_field(&run, "pay_date").ok_or_else(unavailable)?;
    if input.pay_date.as_str() <= origin_pay_date.as_str()
        || input.pay_date.get(..4) != origin_pay_date.get(..4)
    {
        return Err(invalid(
            "Use a later payment in the same verified tax year; cross-year income requires a new reviewed source adapter.",
        ));
    }
    let pay_group_id = text_field(&run, "pay_group_id").ok_or_else(unavailable)?;
    let digest = recognized_pack(
        store,
        &input.country_pack_id,
        &pay_group_id,
        &actor.company_id,
        &input.pay_date,
    )
    .await?;
    let result_statutory = item
        .pointer("/result_json")
        .and_then(Value::as_str)
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
    let basis_ok = result_statutory
        .as_ref()
        .and_then(|doc| doc.pointer("/statutory"))
        .map(|statutory| {
            statutory.get("sourceDigest").and_then(Value::as_str) == Some(digest.as_str())
                && i64_field(
                    &statutory.get("input").cloned().unwrap_or(Value::Null),
                    "regularTaxableMinor",
                )
                    .unwrap_or(0)
                    > 0
        })
        .unwrap_or(false);
    if !basis_ok {
        return Err(conflict(
            "PAYROLL_ADJUSTMENT_BASIS_REQUIRED",
            "The current reviewed pack must match the original statutory salary basis.",
        ));
    }
    let entries = time_sources(store, &origin, &input.values).await?;
    let now = ports.now();
    let source = origin.to_string();
    let engagement_id = text_field(&item, "engagement_id").ok_or_else(unavailable)?;
    let result = json!({
        "id": id, "status": "calculating", "version": 1, "originalRunId": original_run_id,
    });
    ports.feature_guard(store, actor, key).await?;
    store
        .lock(
            "pp_lock_advisory",
            vec![json!(format!(
                "payroll-adjustment:{}:{}",
                actor.company_id, engagement_id
            ))],
        )
        .await?;
    store
        .guard(
            "pp_guard_adjustment_original_run",
            vec![
                json!(original_run_id),
                json!(actor.company_id),
                json!(input.expected_version),
            ],
            conflict(
                "PAYROLL_ADJUSTMENT_SOURCE_CHANGED",
                "Reload the original posted payroll before preparing its correction.",
            ),
        )
        .await?;
    for entry in &entries {
        store
            .guard(
                "pp_guard_adjustment_time_approved",
                vec![
                    json!(entry.id),
                    json!(actor.company_id),
                    json!(engagement_id),
                    json!(entry.version),
                ],
                invalid(
                    "Use independently approved late overtime, within the original work period, with zero regular hours and absent from its posted inputs.",
                ),
            )
            .await?;
    }
    let period_start = text_field(&run, "period_start").ok_or_else(unavailable)?;
    let period_end = text_field(&run, "period_end").ok_or_else(unavailable)?;
    store
        .statement(
            "pp_payroll_adjustments_stmt_3",
            vec![
                json!(id),
                json!(actor.company_id),
                json!(pay_group_id),
                json!(input.country_pack_id),
                json!(engagement_id),
                json!(period_start),
                json!(period_end),
                json!(input.pay_date),
                json!(original_run_id),
                json!(actor.user_id),
                json!(now),
                json!(now),
            ],
        )
        .await?;
    store
        .statement(
            "pp_payroll_adjustments_stmt_4",
            vec![
                json!(id),
                json!(actor.company_id),
                json!(original_run_id),
                json!(input.original_item_id),
                json!(engagement_id),
                json!(input.source_ref),
                json!(source),
                json!(sha256_hex(&source)),
                json!(actor.user_id),
                json!(now),
            ],
        )
        .await?;
    revision_statements(
        store,
        ports,
        actor,
        &RevisionStatements {
            run_id: &id,
            revision: 1,
            pay_date: &input.pay_date,
            values: &input.values,
            key,
        },
    )
    .await?;
    store
        .finish(&finish_request(FinishRequestInput {
            actor,
            key,
            operation: "people.payroll.adjustment.create",
            record_id: &id,
            input: &replay_input,
            result: result.clone(),
            version: 1,
            now,
        }))
        .await?;
    Ok(result)
}

/// `POST payroll/runs/{id}/adjustment-edit` (`editPayrollAdjustment`).
pub async fn edit_adjustment<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    run_id: &str,
    input: &AdjustmentEditInput,
    key: &str,
) -> Result<Value, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    require_company_scope(
        actor,
        "Use a Company Payroll assignment for a posted-payroll adjustment.",
    )?;
    let replay_input = json!({
        "expectedVersion": input.expected_version,
        "values": {
            "taxableArrearsMinor": input.values.taxable_arrears_minor,
            "nonTaxableArrearsMinor": input.values.non_taxable_arrears_minor,
            "socialSecurityWageMinor": input.values.social_security_wage_minor,
            "timeEntryIds": input.values.time_entry_ids,
            "reason": input.values.reason,
            "evidenceRef": input.values.evidence_ref,
        },
    });
    if let Some(previous) = replay_or_purchase(
        store,
        ports,
        actor,
        key,
        "people.payroll.adjustment.edit",
        run_id,
        &replay_input,
    )
    .await?
    {
        return Ok(previous);
    }
    let row = store
        .adj_edit_row(run_id, &actor.company_id)
        .await?
        .ok_or_else(|| not_found("PAYROLL_ADJUSTMENT_NOT_FOUND", "Payroll adjustment not found."))?;
    ports.module_enabled(store, actor).await?;
    if row.version != input.expected_version
        || !matches!(row.status.as_str(), "draft" | "calculating" | "failed" | "preview")
        || row.submitted_by.is_some()
    {
        return Err(conflict(
            "PAYROLL_ADJUSTMENT_LOCKED",
            "Only the current unsubmitted correction can be edited.",
        ));
    }
    if !actor.same_person(Some(row.preparer.as_str())) {
        return Err(business(
            FailureKind::Forbidden,
            "PAYROLL_ADJUSTMENT_OWNER_REQUIRED",
            "The correction preparer must edit its source.",
        ));
    }
    let origin = parse_object(&row.source_snapshot_json)?;
    time_sources(store, &origin, &input.values).await?;
    let revision = row.source_revision + 1;
    let now = ports.now();
    let result = json!({
        "id": run_id, "status": "calculating",
        "version": input.expected_version + 1, "sourceRevision": revision,
    });
    ports.feature_guard(store, actor, key).await?;
    store
        .lock("pp_lock_adjustment_by_run", vec![json!(run_id)])
        .await?;
    store
        .guard(
            "pp_guard_adjustment_edit_version",
            vec![
                json!(run_id),
                json!(actor.company_id),
                json!(input.expected_version),
            ],
            conflict(
                "PAYROLL_ADJUSTMENT_LOCKED",
                "Only the current unsubmitted correction can be edited.",
            ),
        )
        .await?;
    store
        .statement("pp_payroll_adjustments_stmt_5", vec![json!(run_id)])
        .await?;
    store
        .statement("pp_payroll_adjustments_stmt_6", vec![json!(run_id)])
        .await?;
    revision_statements(
        store,
        ports,
        actor,
        &RevisionStatements {
            run_id,
            revision,
            pay_date: &row.pay_date,
            values: &input.values,
            key,
        },
    )
    .await?;
    store
        .statement(
            "pp_payroll_adjustments_stmt_7",
            vec![json!(now), json!(run_id)],
        )
        .await?;
    store
        .finish(&finish_request(FinishRequestInput {
            actor,
            key,
            operation: "people.payroll.adjustment.edit",
            record_id: run_id,
            input: &replay_input,
            result: result.clone(),
            version: input.expected_version + 1,
            now,
        }))
        .await?;
    Ok(result)
}

struct CorrectionNotice<'a> {
    company_id: &'a str,
    recipient: &'a str,
    record_id: &'a str,
    record_version: i64,
    message: &'a str,
    statement_id: &'a str,
    now: i64,
}

async fn notify_correction<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    notice: &CorrectionNotice<'_>,
) -> Result<(), BusinessError> {
    let &CorrectionNotice {
        company_id,
        recipient,
        record_id,
        record_version,
        message,
        statement_id,
        now,
    } = notice;
    let port = ports
        .notifications
        .as_ref()
        .ok_or_else(notification_unavailable)?;
    let request = NotificationRequest {
        company_id: company_id.to_owned(),
        recipient_user_id: recipient.to_owned(),
        record_type: "payroll_correction".to_owned(),
        record_id: record_id.to_owned(),
        record_version,
        message: message.to_owned(),
        statement_id: statement_id.to_owned(),
        now,
    };
    port.notify(
        store.connection().ok_or_else(connection_unavailable)?,
        &request,
    )
    .await
}

fn attachment_unavailable() -> BusinessError {
    business(
        FailureKind::Unavailable,
        "ATTACHMENT_BINDING_PORT_UNAVAILABLE",
        "The attachment binding port is unavailable.",
    )
}

/// `POST payroll/runs/{id}/corrections` (`requestPayrollCorrection`).
pub async fn request_correction<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    run_id: &str,
    input: &CorrectionRequestInput,
    key: &str,
) -> Result<Value, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    require_company_scope(
        actor,
        "Company-wide payroll requires a holding-level assignment.",
    )?;
    let id = format!("payroll-correction-{key}");
    let replay_input = json!({
        "expectedVersion": input.expected_version,
        "reason": input.reason,
        "attachmentSetIds": input.attachment_set_ids,
    });
    if let Some(previous) = replay_or_purchase(
        store,
        ports,
        actor,
        key,
        "people.payroll.correction.request",
        &id,
        &replay_input,
    )
    .await?
    {
        return Ok(previous);
    }
    let run = store
        .correction_run(run_id, &actor.company_id)
        .await?
        .ok_or_else(|| not_found("PAYROLL_RUN_NOT_FOUND", "Payroll run not found."))?;
    if run.status != "approved"
        || run.version != input.expected_version
        || run.input_digest.is_none()
    {
        return Err(conflict(
            "PAYROLL_CORRECTION_SOURCE_CHANGED",
            "Only the current approved payroll revision can be returned for correction.",
        ));
    }
    let now = ports.now();
    let binding_request = if input.attachment_set_ids.is_empty() {
        None
    } else {
        let port = ports
            .attachments
            .as_ref()
            .ok_or_else(attachment_unavailable)?;
        let request = BindingRequest {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            attachment_set_ids: input.attachment_set_ids.clone(),
            contexts: vec![BindingContext {
                purpose_key: "correction_support".into(),
                component_ref: "correction-request".into(),
            }],
            target_id: run_id.to_owned(),
            expected_target_version: input.expected_version,
            command_id: key.to_owned(),
            binding_id: id.clone(),
            now,
        };
        let prepared = port
            .prepare(store.connection().ok_or_else(connection_unavailable)?, &request)
            .await?;
        Some((request, prepared))
    };
    let input_digest = run.input_digest.clone().unwrap_or_default();
    let totals: Value =
        serde_json::from_str(&run.totals_json).unwrap_or(Value::Null);
    let result = json!({"id": id, "runId": run_id, "status": "pending", "version": 1});
    store
        .guard(
            "pp_guard_approved_run_evidence",
            vec![
                json!(run_id),
                json!(actor.company_id),
                json!(input.expected_version),
                json!(run.revision),
                json!(input_digest),
            ],
            conflict(
                "PAYROLL_CORRECTION_SOURCE_CHANGED",
                "Only the current approved payroll revision can be returned for correction.",
            ),
        )
        .await?;
    store
        .statement(
            "people_payroll_stmt_31",
            vec![
                json!(id),
                json!(run_id),
                json!(actor.company_id),
                json!(run.version),
                json!(run.revision),
                json!(input_digest),
                json!(run.totals_json),
                json!(input.reason),
                json!(actor.user_id),
                json!(now),
                json!(now),
            ],
        )
        .await?;
    store
        .statement(
            "people_payroll_stmt_32",
            vec![
                json!(format!("payroll-correction-event-{key}")),
                json!(id),
                json!(run_id),
                json!(actor.company_id),
                json!(actor.user_id),
                json!(run.version),
                json!(json!({
                    "reason": input.reason,
                    "runRevision": run.revision,
                    "inputDigest": input_digest,
                    "totals": totals,
                })
                .to_string()),
                json!(now),
            ],
        )
        .await?;
    notify_correction(
        store,
        ports,
        &CorrectionNotice {
            company_id: &actor.company_id,
            recipient: &actor.user_id,
            record_id: &id,
            record_version: 1,
            message: "",
            statement_id: &format!("payroll-correction-{id}"),
            now,
        },
    )
    .await?;
    if let Some((request, prepared)) = &binding_request {
        let port = ports
            .attachments
            .as_ref()
            .ok_or_else(attachment_unavailable)?;
        port.apply_steps(store.connection().ok_or_else(connection_unavailable)?, request, prepared)
            .await?;
    }
    store
        .finish(&finish_request(FinishRequestInput {
            actor,
            key,
            operation: "people.payroll.correction.request",
            record_id: &id,
            input: &replay_input,
            result: result.clone(),
            version: 1,
            now,
        }))
        .await?;
    Ok(result)
}

/// `POST payroll/corrections/{id}/decide` (`decidePayrollCorrection`).
pub async fn decide_correction<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    correction_id: &str,
    input: &CorrectionDecisionInput,
    key: &str,
) -> Result<Value, BusinessError> {
    let permission = if input.action == "cancel" {
        "payroll.prepare"
    } else {
        "payroll.approve"
    };
    require_permission(actor, permission)?;
    require_company_scope(
        actor,
        "Company-wide payroll requires a holding-level assignment.",
    )?;
    let operation = format!("people.payroll.correction.{}", input.action);
    let replay_input = json!({
        "expectedVersion": input.expected_version,
        "action": input.action,
        "reason": input.reason,
    });
    if let Some(previous) = replay_or_purchase(
        store,
        ports,
        actor,
        key,
        &operation,
        correction_id,
        &replay_input,
    )
    .await?
    {
        return Ok(previous);
    }
    let row = store
        .correction_detail(correction_id, &actor.company_id)
        .await?
        .ok_or_else(|| {
            not_found(
                "PAYROLL_CORRECTION_NOT_FOUND",
                "Payroll correction request not found.",
            )
        })?;
    if row.status != "pending" || row.version != input.expected_version {
        return Err(conflict(
            "PAYROLL_CORRECTION_CHANGED",
            "This correction request changed. Reload before deciding.",
        ));
    }
    if input.action == "cancel" && !actor.same_person(row.requested_by.as_deref()) {
        return Err(business(
            FailureKind::Forbidden,
            "PAYROLL_CORRECTION_OWNER_REQUIRED",
            "Only the requester can cancel this correction request.",
        ));
    }
    if input.action != "cancel" && actor.same_person(row.requested_by.as_deref()) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different person must decide the payroll correction.",
        ));
    }
    if row.run_status.as_deref() != Some("approved")
        || row.current_run_version != row.run_version
        || row.current_run_revision != row.run_revision
        || row.current_input_digest != row.input_digest
    {
        return Err(conflict(
            "PAYROLL_CORRECTION_SOURCE_CHANGED",
            "The approved payroll evidence changed. Start a new correction review.",
        ));
    }
    let status = match input.action.as_str() {
        "cancel" => "cancelled",
        "approve" => "approved",
        _ => "rejected",
    };
    let version = input.expected_version + 1;
    let now = ports.now();
    let run_id = row.run_id.clone().unwrap_or_default();
    let result = json!({
        "id": correction_id,
        "runId": run_id,
        "status": status,
        "version": version,
        "runStatus": if input.action == "approve" { "calculating" } else { "approved" },
    });
    store
        .guard(
            "pp_guard_correction_version",
            vec![
                json!(correction_id),
                json!(actor.company_id),
                json!(input.expected_version),
            ],
            conflict(
                "PAYROLL_CORRECTION_CHANGED",
                "This correction request changed. Reload before deciding.",
            ),
        )
        .await?;
    store
        .guard(
            "pp_guard_approved_run_evidence",
            vec![
                json!(row.run_id),
                json!(actor.company_id),
                json!(row.run_version),
                json!(row.run_revision),
                json!(row.input_digest),
            ],
            conflict(
                "PAYROLL_CORRECTION_SOURCE_CHANGED",
                "The approved payroll evidence changed. Start a new correction review.",
            ),
        )
        .await?;
    store
        .statement(
            "people_payroll_stmt_33",
            vec![
                json!(status),
                json!(actor.user_id),
                json!(input.reason),
                json!(now),
                json!(now),
                json!(correction_id),
            ],
        )
        .await?;
    store
        .statement(
            "people_payroll_stmt_34",
            vec![
                json!(format!("payroll-correction-event-{key}")),
                json!(correction_id),
                json!(row.run_id),
                json!(actor.company_id),
                json!(status),
                json!(actor.user_id),
                json!(row.run_version),
                json!(json!({
                    "reason": input.reason,
                    "runRevision": row.run_revision,
                    "inputDigest": row.input_digest,
                })
                .to_string()),
                json!(now),
            ],
        )
        .await?;
    if let Some(recipient) = row.requested_by.as_deref() {
        let message = match input.action.as_str() {
            "approve" => "Payroll correction approved; recalculate the run with current inputs",
            "reject" => "Payroll correction rejected; review the decision reason",
            _ => "Payroll correction request cancelled",
        };
        notify_correction(
            store,
            ports,
            &CorrectionNotice {
                company_id: &actor.company_id,
                recipient,
                record_id: correction_id,
                record_version: version,
                message,
                statement_id: &format!("payroll-correction-result-{key}"),
                now,
            },
        )
        .await?;
    }
    if input.action == "approve" {
        store
            .statement(
                "people_payroll_stmt_35",
                vec![
                    json!(format!("Correction approved: {}", input.reason)),
                    json!(now),
                    json!(row.run_id),
                ],
            )
            .await?;
    }
    store
        .finish(&finish_request(FinishRequestInput {
            actor,
            key,
            operation: &operation,
            record_id: correction_id,
            input: &replay_input,
            result: result.clone(),
            version,
            now,
        }))
        .await?;
    Ok(result)
}

fn source_changed() -> BusinessError {
    conflict(
        "PAYROLL_SOURCE_CHANGED",
        "Payroll inputs changed. Recalculate and submit this preview again.",
    )
}

fn benefit_guard_unavailable() -> BusinessError {
    business(
        FailureKind::Unavailable,
        "BENEFIT_GUARD_PORT_UNAVAILABLE",
        "The benefits payroll guard port is unavailable.",
    )
}

/// Retained `thaiEvidenceGuards` over a snapshot-carried evidence value
/// (`{pack, profile, priorItems}` in retained shape).
async fn thai_evidence_guards<S: RunWriteStore>(
    store: &mut S,
    run_id: &str,
    run: &SourceGuardRun,
    engagement_id: &str,
    evidence: &Value,
) -> Result<(), BusinessError> {
    let pack = evidence.get("pack").cloned().unwrap_or(Value::Null);
    let profile = evidence.get("profile").cloned().unwrap_or(Value::Null);
    let year = run
        .pay_date
        .get(..4)
        .unwrap_or_default()
        .to_owned();
    store
        .lock(
            "pp_lock_advisory",
            vec![json!(format!(
                "thai-payroll-ytd:{}:{}:{}",
                run.company_id, engagement_id, year
            ))],
        )
        .await?;
    store
        .guard(
            "pp_guard_thai_pack_effective",
            vec![
                pack.get("id").cloned().unwrap_or(Value::Null),
                pack.get("recordVersion").cloned().unwrap_or(Value::Null),
                pack.get("sourceDigest").cloned().unwrap_or(Value::Null),
                pack.get("rulesJson").cloned().unwrap_or(Value::Null),
            ],
            source_changed(),
        )
        .await?;
    store
        .guard(
            "pp_guard_thai_profile_approved",
            vec![
                profile.get("id").cloned().unwrap_or(Value::Null),
                json!(run.company_id),
                json!(engagement_id),
                profile.get("version").cloned().unwrap_or(Value::Null),
            ],
            source_changed(),
        )
        .await?;
    let priors: Vec<Value> = evidence
        .pointer("/priorItems")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    store
        .guard(
            "pp_guard_thai_retained_ytd_count",
            vec![
                json!(run.company_id),
                json!(engagement_id),
                profile
                    .get("opening_through_date")
                    .cloned()
                    .unwrap_or(Value::Null),
                json!(run.pay_date),
                json!(run_id),
                json!(format!("{year}-01-01")),
                json!(priors.len() as i64),
            ],
            source_changed(),
        )
        .await?;
    for prior in &priors {
        store
            .guard(
                "pp_guard_thai_retained_ytd_item",
                vec![
                    prior.get("id").cloned().unwrap_or(Value::Null),
                    prior.get("run_id").cloned().unwrap_or(Value::Null),
                    prior.get("run_version").cloned().unwrap_or(Value::Null),
                    prior.get("input_digest").cloned().unwrap_or(Value::Null),
                    prior.get("result_json").cloned().unwrap_or(Value::Null),
                ],
                source_changed(),
            )
            .await?;
    }
    Ok(())
}

/// Retained `payrollAdjustmentGuards` over assembled adjustment inputs.
async fn adjustment_guards<S: RunWriteStore>(
    store: &mut S,
    run_id: &str,
    run: &SourceGuardRun,
    inputs: &Value,
) -> Result<(), BusinessError> {
    let adjustment = inputs.get("adjustment").cloned().unwrap_or(Value::Null);
    let engagement = inputs.get("engagement").cloned().unwrap_or(Value::Null);
    let payee = inputs.get("payee").cloned().unwrap_or(Value::Null);
    let engagement_id = text_field(&engagement, "id").ok_or_else(unavailable)?;
    if let Some(evidence) = inputs.get("thaiStatutory") {
        thai_evidence_guards(store, run_id, run, &engagement_id, evidence).await?;
    }
    store
        .lock("pp_lock_adjustment_by_run", vec![json!(run_id)])
        .await?;
    store
        .guard(
            "pp_guard_adjustment_revision",
            vec![
                json!(run_id),
                json!(run.company_id),
                adjustment.get("sourceRevision").cloned().unwrap_or(Value::Null),
                adjustment.get("sourceDigest").cloned().unwrap_or(Value::Null),
            ],
            source_changed(),
        )
        .await?;
    store
        .guard(
            "pp_guard_adjustment_person",
            vec![
                payee.get("id").cloned().unwrap_or(Value::Null),
                json!(run.company_id),
                payee.get("version").cloned().unwrap_or(Value::Null),
            ],
            source_changed(),
        )
        .await?;
    store
        .guard(
            "pp_guard_adjustment_engagement",
            vec![
                engagement.get("id").cloned().unwrap_or(Value::Null),
                json!(run.company_id),
                engagement.get("version").cloned().unwrap_or(Value::Null),
            ],
            source_changed(),
        )
        .await?;
    let priors: Vec<Value> = adjustment
        .pointer("/priorAdjustments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    store
        .guard(
            "pp_guard_adjustment_prior_count",
            vec![
                adjustment
                    .get("originalItemId")
                    .cloned()
                    .unwrap_or(Value::Null),
                json!(run_id),
                json!(priors.len() as i64),
            ],
            source_changed(),
        )
        .await?;
    let entries: Vec<Value> = inputs
        .pointer("/hours/entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for entry in &entries {
        store
            .lock(
                "pp_lock_time_entry_share",
                vec![entry.get("id").cloned().unwrap_or(Value::Null)],
            )
            .await?;
        store
            .guard(
                "pp_guard_adjustment_time_claim",
                vec![
                    entry.get("id").cloned().unwrap_or(Value::Null),
                    entry.get("version").cloned().unwrap_or(Value::Null),
                    json!(run_id),
                    adjustment.get("sourceRevision").cloned().unwrap_or(Value::Null),
                ],
                source_changed(),
            )
            .await?;
    }
    Ok(())
}

/// Retained `payrollSourceGuards`: employee-count guard, then per-item
/// policy/engagement/payee/compensation/time/cost/handoff/benefit/
/// advance guards in retained order, all inside the caller's unit.
async fn source_guards<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    run_id: &str,
) -> Result<(), BusinessError> {
    let run = store
        .source_guards_run(run_id)
        .await?
        .ok_or_else(|| not_found("PAYROLL_RUN_NOT_FOUND", "Payroll run not found."))?;
    if run.adjustment_of_run_id.is_some() {
        let read = ports
            .read
            .as_ref()
            .ok_or_else(|| business(
                FailureKind::Unavailable,
                "DEFERRED_READ_PORT_UNAVAILABLE",
                "The deferred payroll read port is unavailable.",
            ))?;
        let deferred_actor_company = run.company_id.clone();
        let readiness_run = read
            .readiness_run(&deferred_actor_company, run_id)
            .await?
            .ok_or_else(|| not_found("PAYROLL_RUN_NOT_FOUND", "Payroll run not found."))?;
        let inputs = ports
            .deferred
            .adjustment
            .adjustment_inputs(&readiness_run)
            .await?;
        return adjustment_guards(store, run_id, &run, &inputs).await;
    }
    let rows = store.source_rows(run_id).await?;
    store
        .guard(
            "pp_guard_readiness_employee_count",
            vec![
                json!(run.company_id),
                json!(run.pay_group_id),
                json!(run.currency),
                json!(run.period_end),
                json!(run.period_start),
                json!(run.scope_engagement_id),
                json!(run.scope_engagement_id),
                json!(rows.len() as i64),
            ],
            source_changed(),
        )
        .await?;
    for row in &rows {
        let engagement_id = text_field(row, "engagement_id").ok_or_else(unavailable)?;
        let snapshot_raw = text_field(row, "input_snapshot_json").ok_or_else(unavailable)?;
        let snapshot = parse_object(&snapshot_raw)?;
        if let Some(evidence) = snapshot.get("thaiStatutory").filter(|v| !v.is_null()) {
            let evidence = evidence.clone();
            thai_evidence_guards(store, run_id, &run, &engagement_id, &evidence).await?;
        }
        let policy = snapshot.get("policy").cloned().unwrap_or(Value::Null);
        store
            .guard(
                "pp_guard_readiness_pay_group_version",
                vec![
                    json!(run.pay_group_id),
                    json!(run.company_id),
                    policy
                        .get("overtimeMultiplierBps")
                        .cloned()
                        .unwrap_or(Value::Null),
                    policy
                        .get("prorationMethod")
                        .cloned()
                        .unwrap_or(Value::Null),
                ],
                source_changed(),
            )
            .await?;
        let engagement = snapshot.get("engagement").cloned().unwrap_or(Value::Null);
        store
            .guard(
                "pp_guard_readiness_engagement_version",
                vec![
                    json!(engagement_id),
                    json!(run.company_id),
                    json!(run.pay_group_id),
                    json!(run.currency),
                    engagement.get("version").cloned().unwrap_or(Value::Null),
                ],
                source_changed(),
            )
            .await?;
        let payee = snapshot.get("payee").cloned().unwrap_or(Value::Null);
        if payee.get("id").and_then(Value::as_str).is_none() {
            return Err(conflict(
                "PAYROLL_PAYEE_REVIEW_REQUIRED",
                "Recalculate and review employee payment identities.",
            ));
        }
        store
            .guard(
                "pp_guard_readiness_people_row",
                vec![
                    json!(engagement_id),
                    payee.get("id").cloned().unwrap_or(Value::Null),
                    json!(run.company_id),
                    payee.get("version").cloned().unwrap_or(Value::Null),
                    payee.get("legal_name").cloned().unwrap_or(Value::Null),
                    payee.get("preferred_name").cloned().unwrap_or(Value::Null),
                ],
                source_changed(),
            )
            .await?;
        if let Some(compensation) = snapshot.get("compensation").filter(|v| !v.is_null()) {
            store
                .guard(
                    "pp_guard_readiness_wage_row",
                    vec![
                        compensation.get("id").cloned().unwrap_or(Value::Null),
                        json!(engagement_id),
                        compensation.get("version").cloned().unwrap_or(Value::Null),
                        json!(run.period_end),
                        json!(run.period_start),
                    ],
                    source_changed(),
                )
                .await?;
        }
        let entries: Vec<Value> = snapshot
            .pointer("/hours/entries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        store
            .guard(
                "pp_guard_readiness_time_count",
                vec![
                    json!(engagement_id),
                    json!(run.period_start),
                    json!(run.period_end),
                    json!(entries.len() as i64),
                ],
                source_changed(),
            )
            .await?;
        for entry in &entries {
            store
                .guard(
                    "pp_guard_readiness_time_entry_row",
                    vec![
                        entry.get("id").cloned().unwrap_or(Value::Null),
                        json!(engagement_id),
                        entry.get("version").cloned().unwrap_or(Value::Null),
                        entry.get("work_date").cloned().unwrap_or(Value::Null),
                        entry.get("regular_hours").cloned().unwrap_or(Value::Null),
                        entry.get("overtime_hours").cloned().unwrap_or(Value::Null),
                        entry.get("cost_assignment_id").cloned().unwrap_or(Value::Null),
                        entry.get("cost_branch_id").cloned().unwrap_or(Value::Null),
                        entry.get("cost_department_id").cloned().unwrap_or(Value::Null),
                    ],
                    source_changed(),
                )
                .await?;
        }
        let assignments = snapshot
            .get("costAssignments")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| {
                conflict(
                    "PAYROLL_COST_ALLOCATION_INCOMPLETE",
                    "Recalculate payroll with dated cost assignments.",
                )
            })?;
        store
            .guard(
                "pp_guard_readiness_cost_count",
                vec![
                    json!(engagement_id),
                    json!(run.company_id),
                    json!(run.period_end),
                    json!(run.period_start),
                    json!(assignments.len() as i64),
                ],
                source_changed(),
            )
            .await?;
        for assignment in &assignments {
            store
                .guard(
                    "pp_guard_readiness_cost_row",
                    vec![
                        assignment.get("id").cloned().unwrap_or(Value::Null),
                        json!(engagement_id),
                        json!(run.company_id),
                        assignment.get("version").cloned().unwrap_or(Value::Null),
                        assignment.get("effective_from").cloned().unwrap_or(Value::Null),
                        assignment.get("effective_to").cloned().unwrap_or(Value::Null),
                        assignment.get("branch_id").cloned().unwrap_or(Value::Null),
                        assignment.get("department_id").cloned().unwrap_or(Value::Null),
                    ],
                    source_changed(),
                )
                .await?;
        }
        let handoffs: Vec<Value> = snapshot
            .pointer("/hours/handoffs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        store
            .guard(
                "pp_guard_readiness_handoff_count",
                vec![
                    json!(engagement_id),
                    json!(run.period_start),
                    json!(run.period_end),
                    json!(handoffs.len() as i64),
                ],
                source_changed(),
            )
            .await?;
        for handoff in &handoffs {
            store
                .guard(
                    "pp_guard_readiness_handoff_row",
                    vec![
                        handoff.get("id").cloned().unwrap_or(Value::Null),
                        json!(engagement_id),
                        handoff.get("request_version").cloned().unwrap_or(Value::Null),
                        handoff.get("minutes").cloned().unwrap_or(Value::Null),
                        handoff.get("work_date").cloned().unwrap_or(Value::Null),
                    ],
                    source_changed(),
                )
                .await?;
        }
        let benefits: Vec<Value> = snapshot
            .pointer("/benefitInputs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let benefit_port = ports
            .benefit_guards
            .as_ref()
            .ok_or_else(benefit_guard_unavailable)?;
        benefit_port
            .benefit_count_guard(
                store.connection().ok_or_else(connection_unavailable)?,
                &engagement_id,
                &run.currency,
                &run.period_end,
                &run.period_start,
                benefits.len() as i64,
            )
            .await?;
        for benefit in &benefits {
            benefit_port
                .benefit_row_guard(
                    store.connection().ok_or_else(connection_unavailable)?,
                    benefit.get("id").and_then(Value::as_str).unwrap_or_default(),
                    &engagement_id,
                    i64_field(benefit, "employee_deduction_minor").unwrap_or(0),
                    i64_field(benefit, "employer_cost_minor").unwrap_or(0),
                )
                .await?;
        }
        let advances: Vec<Value> = snapshot
            .pointer("/advanceRepayments")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        store
            .guard(
                "pp_guard_readiness_advance_count",
                vec![
                    json!(run.company_id),
                    json!(engagement_id),
                    json!(run.period_end),
                    json!(run.period_start),
                    json!(run_id),
                    json!(advances.len() as i64),
                ],
                source_changed(),
            )
            .await?;
        for advance in &advances {
            store
                .guard(
                    "pp_guard_readiness_advance_repayment",
                    vec![
                        advance.get("id").cloned().unwrap_or(Value::Null),
                        advance.get("version").cloned().unwrap_or(Value::Null),
                    ],
                    source_changed(),
                )
                .await?;
        }
    }
    Ok(())
}

async fn readiness_dto(
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    run_id: &str,
) -> Result<crate::adapters::native_r3_payroll_deferred::ReadinessDto, BusinessError> {
    let read = ports.read.as_ref().ok_or_else(|| {
        business(
            FailureKind::Unavailable,
            "DEFERRED_READ_PORT_UNAVAILABLE",
            "The deferred payroll read port is unavailable.",
        )
    })?;
    crate::adapters::native_r3_payroll_deferred::payroll_readiness(
        read.as_ref(),
        &ports.deferred,
        &actor.to_deferred(),
        run_id,
    )
    .await
}

/// `POST payroll/runs/{id}/submit-review` (`submitPayrollReview`).
pub async fn submit_review<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    run_id: &str,
    input: &SubmitReviewInput,
    key: &str,
) -> Result<Value, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    require_company_scope(
        actor,
        "Company-wide payroll requires a holding-level assignment.",
    )?;
    let replay_input = json!({
        "expectedVersion": input.expected_version,
        "inputDigest": input.input_digest,
    });
    if let Some(previous) = replay_or_purchase(
        store,
        ports,
        actor,
        key,
        "people.payroll.submit-review",
        run_id,
        &replay_input,
    )
    .await?
    {
        return Ok(previous);
    }
    let run = store
        .submit_run(run_id, &actor.company_id)
        .await?
        .ok_or_else(|| not_found("PAYROLL_RUN_NOT_FOUND", "Payroll run not found."))?;
    if run.status != "preview"
        || run.version != input.expected_version
        || run.input_digest.as_deref() != Some(input.input_digest.as_str())
    {
        return Err(conflict(
            "PAYROLL_REVIEW_CHANGED",
            "Refresh the payroll preview before submitting review.",
        ));
    }
    let readiness = readiness_dto(ports, actor, run_id).await?;
    if !readiness.ready_to_submit {
        let message = readiness
            .blockers
            .first()
            .map(|b| b.message.clone())
            .unwrap_or_else(|| "Resolve payroll readiness issues first.".into());
        return Err(conflict(
            "PAYROLL_NOT_READY",
            Box::leak(message.into_boxed_str()),
        ));
    }
    let now = ports.now();
    let result = json!({
        "id": run_id, "status": "in_review", "version": run.version + 1,
        "submittedBy": actor.user_id, "inputDigest": input.input_digest,
    });
    store
        .guard(
            "pp_guard_readiness_run_preview",
            vec![
                json!(run_id),
                json!(actor.company_id),
                json!(input.expected_version),
                json!(input.input_digest),
            ],
            conflict(
                "PAYROLL_REVIEW_CHANGED",
                "Refresh the payroll preview before submitting review.",
            ),
        )
        .await?;
    source_guards(store, ports, run_id).await?;
    store
        .statement(
            "pp_payroll_readiness_stmt_1",
            vec![
                json!(actor.user_id),
                json!(input.input_digest),
                json!(now),
                json!(now),
                json!(run_id),
                json!(actor.company_id),
                json!(input.expected_version),
            ],
        )
        .await?;
    store
        .finish(&finish_request(FinishRequestInput {
            actor,
            key,
            operation: "people.payroll.submit-review",
            record_id: run_id,
            input: &replay_input,
            result: result.clone(),
            version: run.version + 1,
            now,
        }))
        .await?;
    Ok(result)
}

/// `POST payroll/runs/{id}/export-review` (`exportPayrollReview`).
pub async fn export_review<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    run_id: &str,
    key: &str,
) -> Result<Value, BusinessError> {
    require_permission(actor, "payroll.read")?;
    require_company_scope(
        actor,
        "Company-wide payroll requires a holding-level assignment.",
    )?;
    let replay_input = json!({});
    if let Some(previous) = replay_or_purchase(
        store,
        ports,
        actor,
        key,
        "people.payroll.review-export",
        run_id,
        &replay_input,
    )
    .await?
    {
        return Ok(previous);
    }
    let run = store
        .export_run(run_id, &actor.company_id)
        .await?
        .filter(|row| {
            matches!(row.status.as_str(), "preview" | "in_review" | "approved")
                && row.input_digest.is_some()
        })
        .ok_or_else(|| {
            conflict(
                "PAYROLL_REVIEW_NOT_READY",
                "Calculate a payroll preview before exporting review evidence.",
            )
        })?;
    let readiness = readiness_dto(ports, actor, run_id).await?;
    if !readiness.source_fresh {
        return Err(conflict(
            "PAYROLL_SOURCE_CHANGED",
            "Payroll inputs changed. Recalculate and submit this preview again.",
        ));
    }
    if let Some(checksum) = store.export_existing(run_id, run.revision).await? {
        return Ok(json!({"id": run_id, "revision": run.revision, "checksum": checksum}));
    }
    let items = store.export_items(run_id).await?;
    let mut lines = vec![
        "employee,worker_type,gross,deductions,employer_cost,net,currency,input_snapshot"
            .to_owned(),
    ];
    for item in &items {
        lines.push(
            [
                item.legal_name.clone(),
                item.worker_type.clone(),
                minor_to_decimal(item.gross_minor),
                minor_to_decimal(item.deductions_minor),
                minor_to_decimal(item.employer_cost_minor),
                minor_to_decimal(item.net_minor),
                item.currency.clone(),
                item.input_snapshot_json.clone(),
            ]
            .iter()
            .map(|cell| csv_cell(cell))
            .collect::<Vec<_>>()
            .join(","),
        );
    }
    let csv = lines.join("\n");
    let checksum = sha256_hex(&csv);
    let holding_id = actor.holding_id.as_deref().ok_or_else(|| {
        business(
            FailureKind::Forbidden,
            "HOLDING_REQUIRED",
            "Choose a Company within a Holding.",
        )
    })?;
    let file_key = format!(
        "{holding_id}/people/payroll/{run_id}/review-{}.csv",
        run.revision
    );
    let export_id = format!("payroll-review-{key}");
    let now = ports.now();
    let files = ports.files.as_ref().ok_or_else(|| {
        business(
            FailureKind::Unavailable,
            "PAYROLL_REVIEW_EXPORT_UNAVAILABLE",
            "Payroll review export is temporarily unavailable.",
        )
    })?;
    let mut metadata = BTreeMap::new();
    metadata.insert("sha256".into(), checksum.clone());
    metadata.insert(
        "inputDigest".into(),
        run.input_digest.clone().unwrap_or_default(),
    );
    metadata.insert(
        "period".into(),
        format!("{}:{}", run.period_start, run.period_end),
    );
    files
        .put(&file_key, csv.as_bytes(), "text/csv", &metadata)
        .await?;
    let result = json!({"id": run_id, "revision": run.revision, "checksum": checksum});
    store
        .guard(
            "pp_guard_run_evidence_revision",
            vec![
                json!(run_id),
                json!(actor.company_id),
                json!(run.revision),
                json!(run.input_digest),
            ],
            conflict(
                "PAYROLL_REVIEW_NOT_READY",
                "Calculate a payroll preview before exporting review evidence.",
            ),
        )
        .await?;
    source_guards(store, ports, run_id).await?;
    store
        .statement(
            "people_payroll_stmt_36",
            vec![
                json!(export_id),
                json!(run_id),
                json!(run.revision),
                json!(file_key),
                json!(checksum),
                json!(actor.user_id),
                json!(now),
            ],
        )
        .await?;
    store
        .finish(&finish_request(FinishRequestInput {
            actor,
            key,
            operation: "people.payroll.review-export",
            record_id: run_id,
            input: &replay_input,
            result: result.clone(),
            version: run.revision,
            now,
        }))
        .await?;
    Ok(result)
}

/// Merged post accounts after the retained mapping-override scan.
struct ResolvedPost {
    chart_id: String,
    period_id: String,
    entry_date: String,
    mapping_id: String,
    mapping_version: i64,
    accounts: Value,
}

fn saved_account(saved: &Value, field: &str) -> Option<String> {
    saved.get(field).and_then(Value::as_str).map(str::to_owned)
}

/// Retained `resolvePayrollPost`.
async fn resolve_post<S: RunWriteStore>(
    store: &mut S,
    actor: &RunWritesActor,
    run_id: &str,
    input: &PostInput,
) -> Result<ResolvedPost, BusinessError> {
    let run = store
        .post_run(run_id, &actor.company_id)
        .await?
        .ok_or_else(|| not_found("PAYROLL_RUN_NOT_FOUND", "Payroll run not found."))?;
    let mapping = store
        .approved_mapping(
            &actor.company_id,
            &run.pay_group_id,
            input.account_mapping_id.as_deref(),
        )
        .await?
        .ok_or_else(|| {
            conflict(
                "PAYROLL_ACCOUNT_MAPPING_REQUIRED",
                "An independently approved pay-group account mapping is required before payroll posting.",
            )
        })?;
    let saved: Value = parse_object(&mapping.accounts_json)?;
    if let Some(chart_id) = &input.chart_id && chart_id != &mapping.chart_id {
        return Err(invalid(
            "The chart must match the approved pay-group mapping.",
        ));
    }
    for (field, value) in input.account_fields() {
        if let Some(value) = value && saved_account(&saved, field).as_deref() != Some(value) {
            return Err(invalid(
                "Payroll accounts must match the approved pay-group mapping.",
            ));
        }
    }
    let mut merged = saved.clone();
    let merge = |merged: &mut Value, field: &str, value: &Option<String>| {
        if let Some(value) = value && let Value::Object(map) = merged {
            map.insert(field.to_owned(), Value::String(value.clone()));
        }
    };
    merge(&mut merged, "chartId", &input.chart_id);
    merge(&mut merged, "periodId", &input.period_id);
    merge(&mut merged, "entryDate", &input.entry_date);
    merge(&mut merged, "accountMappingId", &input.account_mapping_id);
    for (field, value) in input.account_fields() {
        if let Some(value) = value && let Value::Object(map) = &mut merged {
            map.insert(field.to_owned(), Value::String(value.to_owned()));
        }
    }
    if saved_account(&merged, "expenseAccountId").is_none()
        || saved_account(&merged, "netPayableAccountId").is_none()
    {
        return Err(invalid(
            "The approved mapping needs wage expense and net payable accounts.",
        ));
    }
    let date_hint = input
        .entry_date
        .clone()
        .unwrap_or_else(|| run.period_end.clone());
    let mut entry_date = date_hint.clone();
    let mut period_id = input.period_id.clone();
    if period_id.is_none() {
        let mut periods = store
            .periods(&actor.company_id, &date_hint, &date_hint)
            .await?;
        if periods.is_empty() && input.entry_date.is_none() {
            let next = store
                .next_periods(&actor.company_id, &run.period_end)
                .await?;
            if let Some(first) = next.into_iter().next() {
                entry_date.clone_from(&first.start_date);
                periods = store
                    .periods(&actor.company_id, &entry_date.clone(), &entry_date.clone())
                    .await?;
            }
        }
        if periods.len() != 1 {
            return Err(conflict(
                "PAYROLL_ACCOUNTING_PERIOD_REQUIRED",
                "Select one open accounting period for payroll accrual.",
            ));
        }
        period_id = Some(periods[0].id.clone());
    }
    Ok(ResolvedPost {
        chart_id: mapping.chart_id.clone(),
        period_id: period_id.unwrap_or_default(),
        entry_date,
        mapping_id: mapping.id.clone(),
        mapping_version: mapping.version,
        accounts: merged,
    })
}

fn projection_failure(
    failure: &crate::domain::payroll_accounting::PayrollSourceFailure,
) -> BusinessError {
    let kind = match failure.status {
        Some(422) => FailureKind::InvalidInput,
        Some(403) => FailureKind::Forbidden,
        Some(404) => FailureKind::NotFound,
        Some(409) => FailureKind::Conflict,
        Some(401) => FailureKind::Unauthenticated,
        _ => FailureKind::Conflict,
    };
    business(
        kind,
        failure.code.unwrap_or("PAYROLL_TOTALS_INVALID"),
        Box::leak(failure.message.clone().into_boxed_str()),
    )
}

/// `POST payroll/runs/{id}/accounting-preview` (`previewPayrollAccounting`).
/// Read-only: the caller unit always rolls back after the response value
/// is built (the retained preview discards the prepared journal steps).
pub async fn accounting_preview<S: RunWriteStore>(
    store: &mut S,
    ports: &RunWritePorts,
    actor: &RunWritesActor,
    run_id: &str,
    input: &PostInput,
) -> Result<Value, BusinessError> {
    require_permission(actor, "finance.approve")?;
    require_company_scope(
        actor,
        "Company-wide payroll requires a holding-level assignment.",
    )?;
    ports.require_purchase(actor, Purpose::History).await?;
    let resolved = resolve_post(store, actor, run_id, input).await?;
    let run = store
        .accrual_run(run_id, &actor.company_id)
        .await?
        .ok_or_else(|| not_found("PAYROLL_RUN_NOT_FOUND", "Payroll run not found."))?;
    if run.status != "approved" {
        return Err(conflict(
            "PAYROLL_NOT_APPROVED",
            "An independently approved payroll run is required before GL posting.",
        ));
    }
    if run.version != input.expected_version {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The payroll run changed. Refresh before posting.",
        ));
    }
    if run.item_count <= 0 || run.invalid_items > 0 {
        return Err(conflict(
            "PAYROLL_ITEMS_INVALID",
            "Every payroll item must be calculated or approved before posting.",
        ));
    }
    let readiness = readiness_dto(ports, actor, run_id).await?;
    if !readiness.source_fresh {
        return Err(conflict(
            "PAYROLL_SOURCE_CHANGED",
            "Payroll inputs changed. Recalculate and submit this preview again.",
        ));
    }
    if resolved.entry_date < run.period_end {
        return Err(invalid(
            "Recognize payroll expense at period end or later in an open adjustment period.",
        ));
    }
    let items = store.accrual_items(run_id).await?;
    if items.iter().any(|item| item.worker_type != "employee") {
        return Err(conflict(
            "CONTRACTOR_PAYABLE_ROUTE",
            "Contractor amounts must be handled through Finance payables, not posted as payroll.",
        ));
    }
    let items_json = Value::Array(
        items.iter().map(|item| item.document.clone()).collect(),
    )
    .to_string();
    let accounts_json = resolved.accounts.to_string();
    let (projection_items, projection_accounts) =
        match crate::adapters::payroll_accounting_input::read_payroll_projection_inputs(
            &items_json,
            &accounts_json,
        ) {
            crate::domain::payroll_accounting::PayrollProjectionOutcome::Value(pair) => pair,
            crate::domain::payroll_accounting::PayrollProjectionOutcome::SourceFailure(
                failure,
            ) => return Err(projection_failure(&failure)),
            crate::domain::payroll_accounting::PayrollProjectionOutcome::CompatibilityGap {
                ..
            } => return Err(unavailable()),
        };
    let projection =
        match crate::domain::payroll_accounting::payroll_accounting_lines(
            &projection_items,
            &projection_accounts,
        ) {
            crate::domain::payroll_accounting::PayrollProjectionOutcome::Value(projection) => {
                projection
            }
            crate::domain::payroll_accounting::PayrollProjectionOutcome::SourceFailure(
                failure,
            ) => return Err(projection_failure(&failure)),
            crate::domain::payroll_accounting::PayrollProjectionOutcome::CompatibilityGap {
                ..
            } => return Err(unavailable()),
        };
    let expected: Value = parse_object(&run.totals_json)?;
    let totals_of = |field: &str| i64_field(&expected, field).unwrap_or(i64::MIN);
    let totals = &projection.totals;
    if totals.gross_minor as i64 != totals_of("gross")
        || totals.deductions_minor as i64 != totals_of("deductions")
        || totals.employer_minor as i64 != totals_of("employer")
        || totals.net_minor as i64 != totals_of("net")
    {
        return Err(conflict(
            "PAYROLL_TOTALS_INVALID",
            "Approved run totals changed after review.",
        ));
    }
    let projection_value =
        serde_json::to_value(&projection).map_err(|_| unavailable())?;
    let journal_port = ports
        .journal
        .as_ref()
        .ok_or_else(journal_port_unavailable)?;
    let memo = if resolved.entry_date > run.period_end {
        format!(
            "Payroll {} to {} · adjustment for closed work period",
            run.period_start, run.period_end
        )
    } else {
        format!("Payroll {} to {}", run.period_start, run.period_end)
    };
    let mut lines = Vec::new();
    if let Some(line_values) = projection_value.pointer("/lines").and_then(Value::as_array) {
        for line in line_values {
            let mut dimensions = BTreeMap::new();
            if let Some(map) = line.pointer("/dimensions").and_then(Value::as_object) {
                for (key, value) in map {
                    if let Some(text) = value.as_str() {
                        dimensions.insert(key.clone(), text.to_owned());
                    }
                }
            }
            lines.push(JournalLineOut {
                account_id: line
                    .get("accountId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                description: line
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                debit: line
                    .get("debit")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                credit: line
                    .get("credit")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                dimensions,
            });
        }
    }
    journal_port
        .prepare(
            store.connection().ok_or_else(connection_unavailable)?,
            actor,
            &JournalPrepareRequest {
                chart_id: resolved.chart_id.clone(),
                period_id: resolved.period_id.clone(),
                entry_date: resolved.entry_date.clone(),
                currency: run.currency.clone(),
                memo,
                source_type: "payroll".into(),
                source_id: run_id.to_owned(),
                lines,
            },
        )
        .await?;
    let mut roles: Vec<(String, &'static str)> = Vec::new();
    let set_role = |roles: &mut Vec<(String, &'static str)>,
                        account: Option<String>,
                        role: &'static str|
     -> Result<(), BusinessError> {
        if let Some(account) = account {
            if let Some((_, held)) = roles.iter().find(|(id, _)| *id == account) {
                if *held != role {
                    return Err(invalid(
                        "An account cannot serve incompatible payroll expense, liability or asset roles.",
                    ));
                }
            } else {
                roles.push((account, role));
            }
        }
        Ok(())
    };
    for field in [
        "expenseAccountId",
        "employerExpenseAccountId",
        "overtimeExpenseAccountId",
        "bonusExpenseAccountId",
        "serviceChargeExpenseAccountId",
    ] {
        set_role(
            &mut roles,
            saved_account(&resolved.accounts, field),
            "expense",
        )?;
    }
    for field in [
        "netPayableAccountId",
        "taxPayableAccountId",
        "employerContributionAccountId",
        "socialSecurityPayableAccountId",
        "benefitPayableAccountId",
        "otherDeductionPayableAccountId",
    ] {
        set_role(
            &mut roles,
            saved_account(&resolved.accounts, field),
            "liability",
        )?;
    }
    set_role(
        &mut roles,
        saved_account(&resolved.accounts, "advanceReceivableAccountId"),
        "asset",
    )?;
    let ids: Vec<String> = roles.iter().map(|(id, _)| id.clone()).collect();
    let ids_json = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into());
    let valid = store
        .accrual_valid(&actor.company_id, &resolved.chart_id, &ids_json)
        .await?;
    let invalid_accounts = || {
        invalid(
            "Payroll mapping needs active wage expense, payable liability, and advance asset accounts in the run currency.",
        )
    };
    if valid.len() != ids.len() {
        return Err(invalid_accounts());
    }
    for row in &valid {
        let expected_role = roles
            .iter()
            .find(|(id, _)| *id == row.id)
            .map(|(_, role)| *role)
            .ok_or_else(invalid_accounts)?;
        if row.category != expected_role || row.currency != run.currency {
            return Err(invalid_accounts());
        }
    }
    Ok(json!({
        "runId": run_id,
        "runVersion": run.version,
        "entryDate": resolved.entry_date,
        "periodId": resolved.period_id,
        "accountMappingId": resolved.mapping_id,
        "accountMappingVersion": resolved.mapping_version,
        "lines": projection_value.pointer("/lines").cloned().unwrap_or(Value::Null),
        "totals": projection_value.pointer("/totals").cloned().unwrap_or(Value::Null),
        "categories": projection_value.pointer("/categories").cloned().unwrap_or(Value::Null),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_payroll_deferred::{
        DeferredFuture, PayrollAdjustmentPort, ReadinessRun, ThaiEvidence,
        ThaiEvidencePort,
    };
    use std::sync::{Arc, Mutex};

    struct FakeStore {
        conn: Option<PgConnection>,
        calls: Vec<String>,
        guard_failures: Vec<&'static str>,
        replay: Option<Value>,
        adj_run: Option<Value>,
        adj_item: Option<Value>,
        slips: Vec<Value>,
        time_rows: Vec<TimeSourceRow>,
        pack: Option<PackRow>,
        group: Option<PayGroupFact>,
        edit_row: Option<EditRow>,
        correction_run: Option<super::super::domain::CorrectionRunRow>,
        detail: Option<super::super::domain::CorrectionDetailRow>,
        submit: Option<SubmitRunRow>,
        source_run: Option<SourceGuardRun>,
        source_rows: Vec<Value>,
        export_run: Option<ExportRunRow>,
        existing: Option<String>,
        post_run: Option<PostRunRow>,
        mapping: Option<MappingRow>,
        accrual_run: Option<super::super::domain::AccrualRunRow>,
        finished: Vec<(String, String, i64)>,
    }

    impl Default for FakeStore {
        fn default() -> Self {
            Self {
                conn: None,
                calls: Vec::new(),
                guard_failures: Vec::new(),
                replay: None,
                adj_run: None,
                adj_item: None,
                slips: Vec::new(),
                time_rows: Vec::new(),
                pack: None,
                group: None,
                edit_row: None,
                correction_run: None,
                detail: None,
                submit: None,
                source_run: None,
                source_rows: Vec::new(),
                export_run: None,
                existing: None,
                post_run: None,
                mapping: None,
                accrual_run: None,
                finished: Vec::new(),
            }
        }
    }

    impl RunWriteStore for FakeStore {
        fn connection(&mut self) -> Option<&mut PgConnection> {
            let _ = &self.conn;
            None
        }

        fn replay<'a>(
            &'a mut self,
            _key: &'a str,
            _operation: &'a str,
            _record_id: &'a str,
            _hash: &'a str,
        ) -> RunWriteFuture<'a, Option<Value>> {
            let value = self.replay.clone();
            Box::pin(async move { Ok(value) })
        }

        fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> RunWriteFuture<'a, ()> {
            self.finished.push((
                request.operation.clone(),
                request.record_id.clone(),
                request.version,
            ));
            Box::pin(async move { Ok(()) })
        }

        fn guard<'a>(
            &'a mut self,
            kind: &'a str,
            _binds: Vec<Value>,
            fail: BusinessError,
        ) -> RunWriteFuture<'a, ()> {
            self.calls.push(format!("guard:{kind}"));
            let failed = self.guard_failures.contains(&kind);
            Box::pin(async move {
                if failed {
                    Err(fail)
                } else {
                    Ok(())
                }
            })
        }

        fn lock<'a>(&'a mut self, kind: &'a str, _binds: Vec<Value>) -> RunWriteFuture<'a, ()> {
            self.calls.push(format!("lock:{kind}"));
            Box::pin(async move { Ok(()) })
        }

        fn statement<'a>(
            &'a mut self,
            kind: &'a str,
            _binds: Vec<Value>,
        ) -> RunWriteFuture<'a, ()> {
            self.calls.push(format!("stmt:{kind}"));
            Box::pin(async move { Ok(()) })
        }

        fn adj_original_run<'a>(&'a mut self, _r: &'a str, _c: &'a str) -> RunWriteFuture<'a, Option<Value>> {
            let v = self.adj_run.clone();
            Box::pin(async move { Ok(v) })
        }
        fn adj_original_item<'a>(&'a mut self, _i: &'a str, _r: &'a str) -> RunWriteFuture<'a, Option<Value>> {
            let v = self.adj_item.clone();
            Box::pin(async move { Ok(v) })
        }
        fn adj_original_slips<'a>(&'a mut self, _r: &'a str, _i: &'a str) -> RunWriteFuture<'a, Vec<Value>> {
            let v = self.slips.clone();
            Box::pin(async move { Ok(v) })
        }
        fn adj_time_sources<'a>(&'a mut self, _e: &'a str, _c: &'a str, _ids: &'a [String]) -> RunWriteFuture<'a, Vec<TimeSourceRow>> {
            let v = self.time_rows.clone();
            Box::pin(async move { Ok(v) })
        }
        fn adj_edit_row<'a>(&'a mut self, _r: &'a str, _c: &'a str) -> RunWriteFuture<'a, Option<EditRow>> {
            let v = self.edit_row.clone();
            Box::pin(async move { Ok(v) })
        }
        fn country_pack<'a>(&'a mut self, _id: &'a str) -> RunWriteFuture<'a, Option<PackRow>> {
            let v = self.pack.clone();
            Box::pin(async move { Ok(v) })
        }
        fn pay_group<'a>(&'a mut self, _g: &'a str, _c: &'a str) -> RunWriteFuture<'a, Option<PayGroupFact>> {
            let v = self.group.clone();
            Box::pin(async move { Ok(v) })
        }
        fn correction_run<'a>(&'a mut self, _r: &'a str, _c: &'a str) -> RunWriteFuture<'a, Option<super::super::domain::CorrectionRunRow>> {
            let v = self.correction_run.clone();
            Box::pin(async move { Ok(v) })
        }
        fn correction_detail<'a>(&'a mut self, _id: &'a str, _c: &'a str) -> RunWriteFuture<'a, Option<super::super::domain::CorrectionDetailRow>> {
            let v = self.detail.clone();
            Box::pin(async move { Ok(v) })
        }
        fn submit_run<'a>(&'a mut self, _r: &'a str, _c: &'a str) -> RunWriteFuture<'a, Option<SubmitRunRow>> {
            let v = self.submit.clone();
            Box::pin(async move { Ok(v) })
        }
        fn source_guards_run<'a>(&'a mut self, _r: &'a str) -> RunWriteFuture<'a, Option<SourceGuardRun>> {
            let v = self.source_run.clone();
            Box::pin(async move { Ok(v) })
        }
        fn source_rows<'a>(&'a mut self, _r: &'a str) -> RunWriteFuture<'a, Vec<Value>> {
            let v = self.source_rows.clone();
            Box::pin(async move { Ok(v) })
        }
        fn export_run<'a>(&'a mut self, _r: &'a str, _c: &'a str) -> RunWriteFuture<'a, Option<ExportRunRow>> {
            let v = self.export_run.clone();
            Box::pin(async move { Ok(v) })
        }
        fn export_existing<'a>(&'a mut self, _r: &'a str, _rev: i64) -> RunWriteFuture<'a, Option<String>> {
            let v = self.existing.clone();
            Box::pin(async move { Ok(v) })
        }
        fn export_items<'a>(&'a mut self, _r: &'a str) -> RunWriteFuture<'a, Vec<ExportItemRow>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn post_run<'a>(&'a mut self, _r: &'a str, _c: &'a str) -> RunWriteFuture<'a, Option<PostRunRow>> {
            let v = self.post_run.clone();
            Box::pin(async move { Ok(v) })
        }
        fn approved_mapping<'a>(&'a mut self, _c: &'a str, _g: &'a str, _m: Option<&'a str>) -> RunWriteFuture<'a, Option<MappingRow>> {
            let v = self.mapping.clone();
            Box::pin(async move { Ok(v) })
        }
        fn periods<'a>(&'a mut self, _c: &'a str, _d: &'a str, _d2: &'a str) -> RunWriteFuture<'a, Vec<PeriodRow>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn next_periods<'a>(&'a mut self, _c: &'a str, _d: &'a str) -> RunWriteFuture<'a, Vec<PeriodRow>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn accrual_run<'a>(&'a mut self, _r: &'a str, _c: &'a str) -> RunWriteFuture<'a, Option<super::super::domain::AccrualRunRow>> {
            let v = self.accrual_run.clone();
            Box::pin(async move { Ok(v) })
        }
        fn accrual_items<'a>(&'a mut self, _r: &'a str) -> RunWriteFuture<'a, Vec<AccrualItemRow>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn accrual_valid<'a>(&'a mut self, _c: &'a str, _ch: &'a str, _ids: &'a str) -> RunWriteFuture<'a, Vec<ValidAccountRow>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    struct FakeThai;
    impl ThaiEvidencePort for FakeThai {
        fn thai_evidence<'a>(&'a self, _run: &'a ReadinessRun, _engagement: &'a str) -> DeferredFuture<'a, ThaiEvidence> {
            Box::pin(async move {
                Ok(ThaiEvidence {
                    pack_id: "pack-1".into(),
                    pack_record_version: 1,
                    source_digest: "d".repeat(64),
                    rules_json: "{}".into(),
                    profile: json!({}),
                    prior_items: Vec::new(),
                })
            })
        }
    }

    struct FakeAdjustment;
    impl PayrollAdjustmentPort for FakeAdjustment {
        fn adjustment_inputs<'a>(&'a self, _run: &'a ReadinessRun) -> DeferredFuture<'a, Value> {
            Box::pin(async move { Ok(json!({})) })
        }
        fn adjustment_fresh<'a>(&'a self, _run: &'a ReadinessRun) -> DeferredFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct FakeMoney {
        calls: Arc<Mutex<Vec<String>>>,
    }
    impl PayrollMoneyPort for FakeMoney {
        fn snapshot<'a>(&'a self, _c: &'a mut PgConnection, _a: &'a RunWritesActor, req: &'a MoneyRequest) -> RunWriteFuture<'a, ()> {
            self.calls.lock().unwrap().push(req.amount_kind.clone());
            Box::pin(async move { Ok(()) })
        }
    }

    struct FakeNotify {
        calls: Arc<Mutex<Vec<(String, String)>>>,
    }
    impl PayrollNotificationPort for FakeNotify {
        fn notify<'a>(&'a self, _c: &'a mut PgConnection, req: &'a NotificationRequest) -> RunWriteFuture<'a, ()> {
            self.calls.lock().unwrap().push((req.recipient_user_id.clone(), req.record_id.clone()));
            Box::pin(async move { Ok(()) })
        }
    }

    struct FakeBenefitGuards {
        calls: Arc<Mutex<Vec<String>>>,
    }
    impl PayrollBenefitGuardPort for FakeBenefitGuards {
        fn benefit_count_guard<'a>(&'a self, _c: &'a mut PgConnection, _e: &'a str, _cur: &'a str, _pe: &'a str, _ps: &'a str, _n: i64) -> RunWriteFuture<'a, ()> {
            self.calls.lock().unwrap().push("count".into());
            Box::pin(async move { Ok(()) })
        }
        fn benefit_row_guard<'a>(&'a self, _c: &'a mut PgConnection, _b: &'a str, _e: &'a str, _d: i64, _er: i64) -> RunWriteFuture<'a, ()> {
            self.calls.lock().unwrap().push("row".into());
            Box::pin(async move { Ok(()) })
        }
    }

    fn ports() -> RunWritePorts {
        RunWritePorts {
            deferred: DeferredPorts {
                thai: Arc::new(FakeThai),
                adjustment: Arc::new(FakeAdjustment),
                benefits: None,
                finance: None,
                purchase: None,
                enforcement: None,
                workforce_purchase: None,
                now_ms: None,
            },
            read: None,
            money: None,
            journal: None,
            files: None,
            attachments: None,
            notifications: None,
            modules: None,
            benefit_guards: None,
            now_ms: Some(1_700_000_000_000),
        }
    }

    fn actor(permissions: &[&str]) -> RunWritesActor {
        RunWritesActor {
            company_id: "acme-co".into(),
            holding_id: Some("hold-1".into()),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            role: "payroll".into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            branch_id: None,
            department_id: None,
        }
    }

    fn adjustment_input() -> AdjustmentCreateInput {
        let parsed: AdjustmentCreateInput = serde_json::from_value(json!({
            "expectedVersion": 2,
            "originalItemId": "item-1",
            "countryPackId": "pack-1",
            "payDate": "2026-03-15",
            "sourceRef": "source-ref-1",
            "values": {
                "taxableArrearsMinor": 1000,
                "reason": "late approved overtime",
                "evidenceRef": "evidence-ref-1"
            }
        }))
        .unwrap();
        parsed.validate().unwrap()
    }

    fn seeded_store(digest: &str) -> FakeStore {
        let mut store = FakeStore::default();
        store.adj_run = Some(json!({
            "id": "run-orig", "version": 2, "pay_date": "2026-01-15",
            "pay_group_id": "g1", "period_start": "2026-01-01",
            "period_end": "2026-01-31", "company_id": "acme-co"
        }));
        store.adj_item = Some(json!({
            "id": "item-1", "engagement_id": "e1",
            "input_snapshot_json": "{\"hours\":{\"entries\":[]},\"costAssignments\":[]}",
            "result_json": json!({"statutory": {"sourceDigest": digest, "input": {"regularTaxableMinor": 100}}}).to_string()
        }));
        store.slips = vec![json!({"id": "slip-1"})];
        store.pack = Some(PackRow {
            id: "pack-1".into(),
            status: "active".into(),
            rules_json: crate::adapters::native_r3_payroll_deferred::THAI_PACK_JSON.into(),
            country_code: "TH".into(),
            version: "TH-2026-10-02-r1".into(),
            adapter_id: "thai-payroll-v1".into(),
            source_digest: digest.to_owned(),
            record_version: 1,
        });
        store.group = Some(PayGroupFact {
            country_code: "TH".into(),
            currency: "THB".into(),
            frequency: "monthly".into(),
        });
        store
    }

    #[tokio::test]
    async fn create_adjustment_reaches_money_gate() {
        // The fake store has no caller connection, so with the money
        // port absent the flow must stop at the fail-closed money gate
        // after the run/adjustment statements, in retained order.
        let rules: Value = serde_json::from_str(
            crate::adapters::native_r3_payroll_deferred::THAI_PACK_JSON,
        )
        .unwrap();
        let digest = recognized_thai_pack(&rules, "TH", "TH-2026-10-02-r1").unwrap();
        let mut store = seeded_store(&digest);
        let error = create_adjustment(
            &mut store,
            &ports(),
            &actor(&["payroll.prepare"]),
            "run-orig",
            &adjustment_input(),
            "adjust-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAYROLL_MONEY_PORT_UNAVAILABLE");
        let stmts: Vec<&String> = store
            .calls
            .iter()
            .filter(|c| c.starts_with("stmt:"))
            .collect();
        assert_eq!(
            stmts,
            vec![
                &"stmt:pp_payroll_adjustments_stmt_3".to_string(),
                &"stmt:pp_payroll_adjustments_stmt_4".to_string(),
            ]
        );
        assert!(store.finished.is_empty());
    }

    #[tokio::test]
    async fn create_adjustment_scope_gate_precedes_reads() {
        let mut store = FakeStore::default();
        let mut scoped = actor(&["payroll.prepare"]);
        scoped.branch_id = Some("br-1".into());
        let error = create_adjustment(
            &mut store,
            &ports(),
            &scoped,
            "run-orig",
            &adjustment_input(),
            "adjust-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COMPANY_PAYROLL_SCOPE_REQUIRED");
        assert!(store.calls.is_empty());
    }

    #[tokio::test]
    async fn edit_adjustment_locked_gate() {
        let mut store = FakeStore::default();
        store.edit_row = Some(EditRow {
            version: 2,
            status: "posted".into(),
            submitted_by: None,
            preparer: "user-1".into(),
            source_snapshot_json: "{}".into(),
            source_revision: 1,
            pay_date: "2026-03-15".into(),
        });
        let input = AdjustmentEditInput {
            expected_version: 2,
            values: adjustment_input().values,
        };
        let error = edit_adjustment(
            &mut store,
            &ports(),
            &actor(&["payroll.prepare"]),
            "run-adj",
            &input,
            "edit-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAYROLL_ADJUSTMENT_LOCKED");
    }

    #[tokio::test]
    async fn request_correction_reaches_notification_gate() {
        let mut store = FakeStore::default();
        store.correction_run = Some(super::super::domain::CorrectionRunRow {
            status: "approved".into(),
            version: 3,
            revision: 2,
            input_digest: Some("d".repeat(64)),
            totals_json: "{\"gross\":100}".into(),
        });
        let ports = ports();
        let input = CorrectionRequestInput {
            expected_version: 3,
            reason: "needs correction".into(),
            attachment_set_ids: Vec::new(),
        }
        .validate()
        .unwrap();
        let error = request_correction(
            &mut store,
            &ports,
            &actor(&["payroll.prepare"]),
            "run-1",
            &input,
            "corr-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "NOTIFICATION_PORT_UNAVAILABLE");
        assert!(store.calls.iter().any(|c| c == "stmt:people_payroll_stmt_31"));
        assert!(store.calls.iter().any(|c| c == "stmt:people_payroll_stmt_32"));
    }

    #[tokio::test]
    async fn decide_correction_self_review_gate() {
        let mut store = FakeStore::default();
        store.detail = Some(super::super::domain::CorrectionDetailRow {
            status: "pending".into(),
            version: 1,
            requested_by: Some("user-1".into()),
            run_id: Some("run-1".into()),
            run_version: Some(3),
            run_revision: Some(2),
            input_digest: Some("d".repeat(64)),
            run_status: Some("approved".into()),
            current_run_version: Some(3),
            current_run_revision: Some(2),
            current_input_digest: Some("d".repeat(64)),
        });
        let input = CorrectionDecisionInput {
            expected_version: 1,
            action: "approve".into(),
            reason: "reviewed ok".into(),
        }
        .validate()
        .unwrap();
        let error = decide_correction(
            &mut store,
            &ports(),
            &actor(&["payroll.approve"]),
            "corr-1",
            &input,
            "decide-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "SELF_REVIEW_FORBIDDEN");
    }

    #[tokio::test]
    async fn submit_review_version_gate_precedes_readiness() {
        let mut store = FakeStore::default();
        store.submit = Some(SubmitRunRow {
            status: "preview".into(),
            version: 5,
            input_digest: Some("a".repeat(64)),
        });
        let input = SubmitReviewInput {
            expected_version: 2,
            input_digest: "a".repeat(64),
        }
        .validate()
        .unwrap();
        let error = submit_review(
            &mut store,
            &ports(),
            &actor(&["payroll.prepare", "payroll.read"]),
            "run-1",
            &input,
            "submit-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAYROLL_REVIEW_CHANGED");
    }

    #[tokio::test]
    async fn source_guards_execute_in_retained_order() {
        let mut store = FakeStore::default();
        store.source_run = Some(SourceGuardRun {
            company_id: "acme-co".into(),
            pay_group_id: "g1".into(),
            country_pack_id: None,
            pay_date: "2026-02-05".into(),
            mode: "preview".into(),
            period_start: "2026-01-01".into(),
            period_end: "2026-01-31".into(),
            currency: "THB".into(),
            scope_engagement_id: None,
            adjustment_of_run_id: None,
        });
        let snapshot = json!({
            "policy": {"overtimeMultiplierBps": 15000, "prorationMethod": "calendar_days"},
            "engagement": {"version": 2},
            "payee": {"id": "p1", "version": 1, "legal_name": "Ada", "preferred_name": null},
            "compensation": null,
            "hours": {"entries": [], "handoffs": []},
            "costAssignments": [],
            "benefitInputs": [],
            "advanceRepayments": []
        });
        store.source_rows = vec![json!({
            "engagement_id": "e1",
            "input_snapshot_json": snapshot.to_string()
        })];
        let benefit_calls = Arc::new(Mutex::new(Vec::new()));
        let mut ports = ports();
        ports.benefit_guards = Some(Arc::new(FakeBenefitGuards { calls: benefit_calls.clone() }));
        // The fake store has no caller connection, so the benefits
        // guard port call fails closed after the handoff guards; the
        // recorded order up to that gate is the retained order.
        let error = source_guards(&mut store, &ports, "run-1").await.unwrap_err();
        assert_eq!(error.code, "PAYROLL_CONNECTION_UNAVAILABLE");
        assert_eq!(store.calls[0], "guard:pp_guard_readiness_employee_count");
        assert_eq!(store.calls[1], "guard:pp_guard_readiness_pay_group_version");
        assert_eq!(store.calls[2], "guard:pp_guard_readiness_engagement_version");
        assert_eq!(store.calls[3], "guard:pp_guard_readiness_people_row");
        assert!(store
            .calls
            .iter()
            .any(|c| c == "guard:pp_guard_readiness_handoff_count"));
        assert!(benefit_calls.lock().unwrap().is_empty());
    }
}
