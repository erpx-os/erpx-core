//! Ports and orchestration for the payroll recovery writes
//! (`requestPayrollRecovery`, `consentPayrollRecovery`,
//! `reviewPayrollRecovery`, `recognizePayrollRecovery`). Owner Pg
//! reads and one-transaction staged commits live in `postgres`;
//! the finance money snapshot / journal planning and the PMS
//! module/feature fences stay composition ports. The retained
//! people-purchase boundary (`withPayrollPurchasedCommand`)
//! remains composition-owned — see the lane report. Fail-closed
//! port impls answer 503 and never fall back to TS.

use super::domain::{
    ConsentInput, ConsentResult, EmployeeRow, JournalLine, JournalPlan, MappingRow, MoneyPlan,
    OP_CONSENT, OP_RECOGNIZE, OP_REQUEST, OP_REVIEW, POLICY_EFFECTIVE_FROM, POLICY_EFFECTIVE_TO,
    POLICY_INDIVIDUAL_BPS, POLICY_JSON, PaidRow, RecognizeInput, RecognizeResult, RecoveryActor,
    RecoveryRow, RequestInput, RequestResult, ReviewInput, ReviewResult, Stmt, consent_document,
    consent_input_json, date_of_ms, deduction_ceiling, evaluate_version, grant_revoked,
    minor_to_decimal, period_offset, recognize_input_json, recovery_not_found, request_hash,
    require_company_scope, require_permission, review_input_json, sha256_hex, source_snapshot_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin, sync::Arc};

pub type RecoveryFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool (people-payroll recovery read
/// plans, posted original source, IAM current-grant read).
pub trait RecoveryReads: Send + Sync {
    fn recovery_row<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        id: &'a str,
    ) -> RecoveryFuture<'a, Option<RecoveryRow>>;
    fn original_source<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        run_id: &'a str,
        item_id: &'a str,
    ) -> RecoveryFuture<'a, super::domain::OriginRow>;
    fn request_employee<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        engagement_id: &'a str,
    ) -> RecoveryFuture<'a, Option<EmployeeRow>>;
    fn request_paid<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        run_id: &'a str,
        person_id: &'a str,
    ) -> RecoveryFuture<'a, Vec<PaidRow>>;
    fn consent_name<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        person_id: &'a str,
    ) -> RecoveryFuture<'a, Option<String>>;
    fn recognize_mapping<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        pay_group_id: &'a str,
    ) -> RecoveryFuture<'a, Option<MappingRow>>;
    fn chart_currency<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        chart_id: &'a str,
    ) -> RecoveryFuture<'a, Option<String>>;
    /// Retained `readCurrentPermissionEffect` (grant read).
    fn current_permission<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        permission: &'a str,
    ) -> RecoveryFuture<'a, bool>;
}

pub struct MoneySnapshot<'a> {
    pub actor: &'a RecoveryActor,
    pub source_type: &'a str,
    pub source_id: &'a str,
    pub amount_kind: &'a str,
    pub transaction_date: &'a str,
    pub currency: &'a str,
    pub currency_scale: i64,
    pub amount_units: &'a str,
}

/// Finance money-snapshot port (`snapshotMoney` plan computation;
/// the snapshot INSERT is owner-staged in `postgres`).
pub trait MoneyPort: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        snapshot: &MoneySnapshot<'a>,
    ) -> RecoveryFuture<'a, MoneyPlan>;
}

pub struct JournalPrepare<'a> {
    pub actor: &'a RecoveryActor,
    pub chart_id: &'a str,
    pub period_id: &'a str,
    pub entry_date: &'a str,
    pub currency: &'a str,
    pub memo: &'a str,
    pub source_type: &'a str,
    pub source_id: &'a str,
    pub lines: &'a [JournalLine],
    pub key: &'a str,
}

/// Finance journal port (`prepareJournal` planning; steps execute
/// inside the recognition transaction).
pub trait JournalPort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        prepare: &JournalPrepare<'a>,
    ) -> RecoveryFuture<'a, JournalPlan>;
}

/// PMS module fence (`assertProductionModuleEnabled` +
/// `productionFeatureGuard` steps).
pub trait ModulePort: Send + Sync {
    fn assert_enabled<'a>(&'a self, actor: &'a RecoveryActor) -> RecoveryFuture<'a, ()>;
    fn feature_guards<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        key: &'a str,
    ) -> RecoveryFuture<'a, Vec<Stmt>>;
}

fn port_unavailable(what: &str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAYROLL_RECOVERY_PORT_UNAVAILABLE",
        match what {
            "money" => "The native payroll recovery money snapshot is unavailable.",
            "journal" => "The native payroll recovery journal planner is unavailable.",
            _ => "The native payroll recovery module fence is unavailable.",
        },
    )
}

/// Fail-closed money port (composition binds the finance impl).
pub struct FailClosedMoney;
impl MoneyPort for FailClosedMoney {
    fn snapshot<'a>(
        &'a self,
        _snapshot: &MoneySnapshot<'a>,
    ) -> RecoveryFuture<'a, MoneyPlan> {
        Box::pin(async move { Err(port_unavailable("money")) })
    }
}

/// Fail-closed journal port (composition binds the finance impl).
pub struct FailClosedJournal;
impl JournalPort for FailClosedJournal {
    fn prepare<'a>(
        &'a self,
        _prepare: &JournalPrepare<'a>,
    ) -> RecoveryFuture<'a, JournalPlan> {
        Box::pin(async move { Err(port_unavailable("journal")) })
    }
}

/// Fail-closed module fence (composition binds the PMS impl).
pub struct FailClosedModule;
impl ModulePort for FailClosedModule {
    fn assert_enabled<'a>(&'a self, _a: &'a RecoveryActor) -> RecoveryFuture<'a, ()> {
        Box::pin(async move { Err(port_unavailable("module")) })
    }
    fn feature_guards<'a>(
        &'a self,
        _a: &'a RecoveryActor,
        _k: &'a str,
    ) -> RecoveryFuture<'a, Vec<Stmt>> {
        Box::pin(async move { Err(port_unavailable("module")) })
    }
}

/// Prepared request facts for the Pg commit unit.
#[derive(Clone, Debug, PartialEq)]
pub struct RequestPlan {
    pub employee: EmployeeRow,
    pub source_json: String,
    pub money: MoneyPlan,
    pub feature_steps: Vec<Stmt>,
}

/// Prepared recognize facts for the Pg commit unit.
#[derive(Clone, Debug, PartialEq)]
pub struct RecognizePlan {
    pub mapping: MappingRow,
    pub pay_group_id: String,
    pub journal_id: String,
    pub journal_steps: Vec<Stmt>,
    pub advance_id: String,
}

pub struct ConsentCommit<'a> {
    pub actor: &'a RecoveryActor,
    pub id: &'a str,
    pub input: &'a ConsentInput,
    pub html: Option<&'a str>,
    pub checksum: Option<&'a str>,
    pub key: &'a str,
    pub now_ms: i64,
}

pub struct ReviewCommit<'a> {
    pub actor: &'a RecoveryActor,
    pub id: &'a str,
    pub input: &'a ReviewInput,
    pub permission: &'a str,
    pub row_status: &'a str,
    pub policy_digest: &'a str,
    pub key: &'a str,
    pub now_ms: i64,
}

pub struct RecognizeCommit<'a> {
    pub actor: &'a RecoveryActor,
    pub id: &'a str,
    pub input: &'a RecognizeInput,
    pub row: &'a RecoveryRow,
    pub plan: &'a RecognizePlan,
    pub key: &'a str,
    pub now_ms: i64,
}

/// Replay reads + one-transaction staged commits. Implemented by
/// `postgres::PgRecoveries`.
pub trait RecoveryUnit: Send + Sync {
    fn replay_request<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RecoveryFuture<'a, Option<RequestResult>>;
    fn replay_consent<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RecoveryFuture<'a, Option<ConsentResult>>;
    fn replay_review<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RecoveryFuture<'a, Option<ReviewResult>>;
    fn replay_recognize<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RecoveryFuture<'a, Option<RecognizeResult>>;
    fn commit_request<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        run_id: &'a str,
        input: &'a RequestInput,
        plan: &'a RequestPlan,
        key: &'a str,
        now_ms: i64,
    ) -> RecoveryFuture<'a, RequestResult>;
    fn commit_consent<'a>(
        &'a self,
        commit: &ConsentCommit<'a>,
    ) -> RecoveryFuture<'a, ConsentResult>;
    fn commit_review<'a>(
        &'a self,
        commit: &ReviewCommit<'a>,
    ) -> RecoveryFuture<'a, ReviewResult>;
    fn commit_recognize<'a>(
        &'a self,
        commit: &RecognizeCommit<'a>,
    ) -> RecoveryFuture<'a, RecognizeResult>;
}

pub struct RecoveryPorts {
    pub reads: Arc<dyn RecoveryReads>,
    pub money: Arc<dyn MoneyPort>,
    pub journal: Arc<dyn JournalPort>,
    pub module: Arc<dyn ModulePort>,
    pub unit: Arc<dyn RecoveryUnit>,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn invalid_input(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

/// Retained `currentPermission`: authorize + current-grant read.
async fn current_permission(
    ports: &RecoveryPorts,
    actor: &RecoveryActor,
    permission: &str,
) -> Result<(), BusinessError> {
    require_permission(actor, permission)?;
    if !ports.reads.current_permission(actor, permission).await? {
        return Err(grant_revoked());
    }
    Ok(())
}

async fn get_row(
    ports: &RecoveryPorts,
    actor: &RecoveryActor,
    id: &str,
) -> Result<RecoveryRow, BusinessError> {
    ports
        .reads
        .recovery_row(actor, id)
        .await?
        .ok_or_else(|| recovery_not_found("Payroll recovery not found in this Company."))
}

/// Retained order: authorize, scope, current grant, module fence,
/// replay, original source + paid source, amount/policy gates,
/// money snapshot, staged commit.
pub async fn request_recovery(
    ports: &RecoveryPorts,
    actor: &RecoveryActor,
    run_id: &str,
    input: &RequestInput,
    key: &str,
    now_ms: i64,
) -> Result<RequestResult, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    require_company_scope(actor)?;
    current_permission(ports, actor, "payroll.prepare").await?;
    ports.module.assert_enabled(actor).await?;
    let id = format!("payroll-recovery-{key}");
    let command_input = format!(
        "{{\"runId\":{},\"expectedVersion\":{},\"originalItemId\":{},\"sourceRef\":{},\"amountMinor\":{},\"installmentCount\":{},\"firstDeductionPeriod\":{},\"reason\":{},\"evidenceRef\":{}}}",
        quoted_json(run_id),
        input.expected_version,
        quoted_json(&input.original_item_id),
        quoted_json(&input.source_ref),
        input.amount_minor,
        input.installment_count,
        quoted_json(&input.first_deduction_period),
        quoted_json(&input.reason),
        quoted_json(&input.evidence_ref),
    );
    let hash = request_hash(actor, OP_REQUEST, &id, &command_input);
    if let Some(prior) = ports.unit.replay_request(key, &hash).await? {
        return Ok(prior);
    }
    let origin = ports
        .reads
        .original_source(actor, run_id, &input.original_item_id)
        .await?;
    if origin.run_version != input.expected_version {
        return Err(conflict(
            "PAYROLL_RECOVERY_CHANGED",
            "Reload the original paid payroll before requesting recovery.",
        ));
    }
    let employee = ports
        .reads
        .request_employee(actor, &origin.item_engagement_id)
        .await?;
    let paid = match &employee {
        Some(employee) => {
            ports
                .reads
                .request_paid(actor, run_id, &employee.person_id)
                .await?
        }
        None => Vec::new(),
    };
    let paid_total: i128 = paid.iter().map(|row| row.amount_minor as i128).sum();
    let employee = employee.ok_or_else(|| {
        conflict(
            "PAYROLL_RECOVERY_PAID_SOURCE_REQUIRED",
            "A fully paid original employee item and active employee agreement are required.",
        )
    })?;
    if paid_total != origin.item_net_minor as i128 {
        return Err(conflict(
            "PAYROLL_RECOVERY_PAID_SOURCE_REQUIRED",
            "A fully paid original employee item and active employee agreement are required.",
        ));
    }
    if input.amount_minor > origin.item_net_minor
        || input.first_deduction_period.as_str() <= origin.run_period_end.as_str()
    {
        return Err(invalid_input(
            "PAYROLL_RECOVERY_AMOUNT_INVALID",
            "Recovery must stay within the original paid net and start in a later work period.",
        ));
    }
    if input.first_deduction_period.as_str() < POLICY_EFFECTIVE_FROM
        || period_offset(
            &input.first_deduction_period,
            input.installment_count - 1,
            true,
        )
        .as_str()
            > POLICY_EFFECTIVE_TO
    {
        return Err(invalid_input(
            "PAYROLL_RECOVERY_POLICY_REQUIRED",
            "All proposed deduction months require the current dated recovery policy revision.",
        ));
    }
    let source_json = source_snapshot_json(&origin, &paid);
    let money = ports
        .money
        .snapshot(&MoneySnapshot {
            actor,
            source_type: "payroll_recovery",
            source_id: &id,
            amount_kind: "requested_net_recovery",
            transaction_date: &date_of_ms(now_ms),
            currency: "THB",
            currency_scale: 2,
            amount_units: &input.amount_minor.to_string(),
        })
        .await?;
    let feature_steps = ports.module.feature_guards(actor, key).await?;
    let plan = RequestPlan {
        employee,
        source_json,
        money,
        feature_steps,
    };
    ports
        .unit
        .commit_request(actor, run_id, input, &plan, key, now_ms)
        .await
}

fn quoted_json(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Retained order: current grant (`self.requests`), replay,
/// row + own-consent gates, agreement acknowledgment, signer
/// name, staged commit.
pub async fn consent_recovery(
    ports: &RecoveryPorts,
    actor: &RecoveryActor,
    id: &str,
    input: &ConsentInput,
    key: &str,
    now_ms: i64,
) -> Result<ConsentResult, BusinessError> {
    current_permission(ports, actor, "self.requests").await?;
    let hash = request_hash(actor, OP_CONSENT, id, &consent_input_json(input));
    if let Some(prior) = ports.unit.replay_consent(key, &hash).await? {
        return Ok(prior);
    }
    let row = get_row(ports, actor, id).await?;
    evaluate_version(&row, input.expected_version)?;
    if row.status != "consent_pending" || !actor.same_person(&row.employee_user_id) {
        return Err(recovery_not_found(
            "Only the original employee may decide this specific recovery agreement.",
        ));
    }
    if input.action == "consent" && !input.agreement_acknowledged {
        return Err(invalid_input(
            "PAYROLL_RECOVERY_AGREEMENT_REQUIRED",
            "Read and expressly acknowledge the amount, source, schedule and limits.",
        ));
    }
    let name = ports.reads.consent_name(actor, &row.person_id).await?;
    // Retained compares NFKC-normalized names; this transport has
    // no normalizer dependency, so trimmed equality is used (see
    // lane report caveat).
    if name.as_deref() != Some(input.signed_name.trim()) {
        return Err(invalid_input(
            "PAYROLL_RECOVERY_SIGNER_NAME",
            "Enter your own current employee legal name for this specific agreement.",
        ));
    }
    let (html, checksum) = if input.action == "consent" {
        let document = consent_document(
            &row,
            &input.signed_name,
            &actor.user_id,
            &input.reason,
            now_ms,
        );
        let digest = sha256_hex(&document);
        (Some(document), Some(digest))
    } else {
        (None, None)
    };
    ports
        .unit
        .commit_consent(&ConsentCommit {
            actor,
            id,
            input,
            html: html.as_deref(),
            checksum: checksum.as_deref(),
            key,
            now_ms,
        })
        .await
}

/// Retained order: authorize (by action), scope, current grant,
/// replay, row + cancel/review/self gates, lawful-basis gate,
/// staged commit.
pub async fn review_recovery(
    ports: &RecoveryPorts,
    actor: &RecoveryActor,
    id: &str,
    input: &ReviewInput,
    key: &str,
    now_ms: i64,
) -> Result<ReviewResult, BusinessError> {
    let permission = if input.action == "cancel" {
        "payroll.prepare"
    } else {
        "payroll.approve"
    };
    require_permission(actor, permission)?;
    require_company_scope(actor)?;
    current_permission(ports, actor, permission).await?;
    let hash = request_hash(actor, OP_REVIEW, id, &review_input_json(input));
    if let Some(prior) = ports.unit.replay_review(key, &hash).await? {
        return Ok(prior);
    }
    let row = get_row(ports, actor, id).await?;
    evaluate_version(&row, input.expected_version)?;
    if input.action == "cancel" {
        if !["consent_pending", "review_pending", "approved"].contains(&row.status.as_str())
            || row.journal_id.is_some()
            || !actor.same_person(&row.requested_by)
        {
            return Err(conflict(
                "PAYROLL_RECOVERY_LOCKED",
                "Only the requester can cancel a recovery before Finance recognition.",
            ));
        }
    } else {
        if row.status != "review_pending" {
            return Err(conflict(
                "PAYROLL_RECOVERY_CONSENT_REQUIRED",
                "Employee agreement must precede independent recovery review.",
            ));
        }
        if actor.same_person(&row.requested_by) || actor.same_person(&row.employee_user_id) {
            return Err(conflict(
                "SELF_REVIEW_FORBIDDEN",
                "A different person must decide the employee recovery.",
            ));
        }
    }
    if input.action == "approve"
        && (input.reviewed_permissibility != Some(true) || input.legal_basis_ref.is_none())
    {
        return Err(invalid_input(
            "PAYROLL_RECOVERY_BASIS_REQUIRED",
            "Review and record the applicable lawful deduction or settlement basis; employee consent alone does not classify the debt.",
        ));
    }
    ports
        .unit
        .commit_review(&ReviewCommit {
            actor,
            id,
            input,
            permission,
            row_status: &row.status.clone(),
            policy_digest: &row.policy_digest.clone(),
            key,
            now_ms,
        })
        .await
}

/// Retained order: authorize, scope, current grant, replay, row +
/// approved/self/policy gates, schedule ceiling, dates, mapping +
/// chart, journal plan, installment gate, staged commit.
pub async fn recognize_recovery(
    ports: &RecoveryPorts,
    actor: &RecoveryActor,
    id: &str,
    input: &RecognizeInput,
    key: &str,
    now_ms: i64,
) -> Result<RecognizeResult, BusinessError> {
    require_permission(actor, "finance.approve")?;
    require_company_scope(actor)?;
    current_permission(ports, actor, "finance.approve").await?;
    let hash = request_hash(actor, OP_RECOGNIZE, id, &recognize_input_json(input));
    if let Some(prior) = ports.unit.replay_recognize(key, &hash).await? {
        return Ok(prior);
    }
    let row = get_row(ports, actor, id).await?;
    evaluate_version(&row, input.expected_version)?;
    if row.status != "approved" {
        return Err(conflict(
            "PAYROLL_RECOVERY_NOT_APPROVED",
            "Employee agreement and independent recovery review are required before Finance recognition.",
        ));
    }
    if [
        row.requested_by.as_str(),
        row.reviewed_by.as_deref().unwrap_or(""),
        row.employee_user_id.as_str(),
    ]
    .iter()
    .any(|user| !user.is_empty() && actor.same_person(user))
    {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A separate Finance reviewer must recognize the recovery.",
        ));
    }
    if input.entry_date.as_str() < POLICY_EFFECTIVE_FROM
        || input.entry_date.as_str() > POLICY_EFFECTIVE_TO
        || row.policy_json != POLICY_JSON
    {
        return Err(conflict(
            "PAYROLL_RECOVERY_POLICY_REQUIRED",
            "Use a current reviewed recovery policy revision for Finance recognition.",
        ));
    }
    let origin: serde_json::Value = serde_json::from_str(&row.source_snapshot_json)
        .map_err(|_| super::domain::unavailable())?;
    let pay_group_id = origin
        .get("run")
        .and_then(|run| run.get("pay_group_id"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let mapping = ports.reads.recognize_mapping(actor, &pay_group_id).await?;
    let ordinary_basis = origin
        .get("item")
        .and_then(|item| item.get("result_json"))
        .and_then(|raw| raw.as_str())
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .and_then(|result| {
            result
                .get("statutory")
                .and_then(|s| s.get("input"))
                .and_then(|i| i.get("regularTaxableMinor"))
                .and_then(serde_json::Value::as_i64)
        })
        .unwrap_or(0) as i128;
    let count = row.installment_count as i128;
    let largest = (row.amount_minor as i128 + count - 1) / count;
    if largest > deduction_ceiling(ordinary_basis, POLICY_INDIVIDUAL_BPS) {
        return Err(invalid_input(
            "PAYROLL_RECOVERY_SCHEDULE_LIMIT",
            "The proposed installment exceeds the conservative reviewed ordinary wage limit; cancel this unrecognized handoff and agree a revised schedule.",
        ));
    }
    let consent_day = row.consent_at.map(date_of_ms).unwrap_or_default();
    if input.entry_date.as_str() < consent_day.as_str() {
        return Err(invalid_input(
            "PAYROLL_RECOVERY_RECOGNITION_DATE",
            "Recognition cannot precede the employee specific agreement.",
        ));
    }
    if input.entry_date.as_str() > period_offset(&row.first_deduction_period, 0, true).as_str() {
        return Err(conflict(
            "PAYROLL_RECOVERY_SCHEDULE_CHANGED",
            "Agree a current unposted deduction schedule before recognizing the receivable.",
        ));
    }
    let accounts = mapping
        .as_ref()
        .and_then(|m| serde_json::from_str::<serde_json::Value>(&m.accounts_json).ok());
    let advance_account = accounts
        .as_ref()
        .and_then(|a| a.get("advanceReceivableAccountId"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let expense_account = accounts
        .as_ref()
        .and_then(|a| a.get("expenseAccountId"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let (mapping, expense_account) = match (mapping, advance_account, expense_account) {
        (Some(mapping), Some(_), Some(expense)) => (mapping, expense),
        _ => {
            return Err(conflict(
                "PAYROLL_RECOVERY_MAPPING_REQUIRED",
                "Independently map the employee recovery receivable and wage expense before deduction.",
            ));
        }
    };
    let chart = ports.reads.chart_currency(actor, &mapping.chart_id).await?;
    if chart.as_deref() != Some("THB") {
        return Err(conflict(
            "PAYROLL_RECOVERY_FUNCTIONAL_CURRENCY_REQUIRED",
            "The reviewed recovery carrying adapter currently requires a THB functional chart.",
        ));
    }
    let advance_account_id = accounts
        .as_ref()
        .and_then(|a| a.get("advanceReceivableAccountId"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let lines = vec![
        JournalLine {
            account_id: advance_account_id,
            debit: minor_to_decimal(row.amount_minor),
            credit: "0".to_owned(),
            description: "Employee recovery receivable".to_owned(),
        },
        JournalLine {
            account_id: expense_account,
            debit: "0".to_owned(),
            credit: minor_to_decimal(row.amount_minor),
            description: "Reviewed net payroll overpayment recovery".to_owned(),
        },
    ];
    let memo = format!(
        "Employee-consented net recovery {}; original paid payroll retained; statutory corrections separately reviewed",
        row.source_ref
    );
    let journal_key = format!("{key}-journal");
    let journal = ports
        .journal
        .prepare(&JournalPrepare {
            actor,
            chart_id: &mapping.chart_id,
            period_id: &input.period_id,
            entry_date: &input.entry_date,
            currency: "THB",
            memo: &memo,
            source_type: "payroll_recovery",
            source_id: id,
            lines: &lines,
            key: &journal_key,
        })
        .await?;
    let base = row.amount_minor.div_euclid(row.installment_count.max(1));
    if base <= 0 {
        return Err(invalid_input(
            "PAYROLL_RECOVERY_INSTALLMENT_INVALID",
            "Each deduction installment must have a positive minor-unit amount.",
        ));
    }
    let plan = RecognizePlan {
        mapping,
        pay_group_id,
        journal_id: journal.journal_id,
        journal_steps: journal.steps,
        advance_id: format!("payroll-recovery-deduction-{key}"),
    };
    ports
        .unit
        .commit_recognize(&RecognizeCommit {
            actor,
            id,
            input,
            row: &row,
            plan: &plan,
            key,
            now_ms,
        })
        .await
}
