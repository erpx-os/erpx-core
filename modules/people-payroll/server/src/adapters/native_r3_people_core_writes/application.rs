//! Write ports and use cases for the native R3 people core writes
//! (Table D D28-D34). No SQL here: the Postgres adapter owns statements
//! and the domain owns validation, DTOs and error codes. The seven use
//! cases mirror the retained TS application functions in
//! `application/people-payroll.ts` (`createPerson`, `createEngagement`,
//! `assignPayGroup`, `transitionEngagement`, `createCompensation`,
//! `transitionCompensation`, `createPayGroup`) in gate order; the store
//! executes reads, guards and statements inside the caller's
//! transaction, and the receipt/audit/outbox finish follows the
//! country-packs ledger shape.
//!
//! Deviations from the retained TS path, all shared with the sibling
//! slices: the gateway actor carries no `authority` object, so request
//! hashes use `authority: null` and replay revalidation is a no-op;
//! purchased-package admission stays with composition; guard failures
//! return named 409s where the retained path surfaces the raw PG
//! assertion-check violation as an unmapped 500.

use super::domain::{
    AssignPayGroupInput, AssignPayGroupResult, CompensationScopedRow, CoreWriteActor,
    CreateCompensationInput, CreateCompensationResult, CreateEngagementInput,
    CreateEngagementResult, CreatePayGroupInput, CreatePayGroupResult, CreatePersonInput,
    CreatePersonResult, EngagementScopedRow, EngagementUserRow, ReceiptRow, RosterPerson,
    RosterPosition, TransitionCompensationInput, TransitionEngagementInput, TransitionResult,
    command_key_required, conflict, decimal_to_minor, not_found, reporting_issues,
    require_permission, unavailable, unprocessable, valid_command_key,
};
use crate::adapters::native_r3_payroll_deferred::sha256_hex;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{future::Future, pin::Pin};

/// Boxed future returned by the owner writer and store.
pub type CoreWriteFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner write service behind the axum router (one caller transaction
/// per command). Composition binds the Pg-backed implementation.
pub trait CoreWrites: Send + Sync {
    fn create_person<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        input: &'a CreatePersonInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value>;

    fn create_engagement<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        input: &'a CreateEngagementInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value>;

    fn assign_pay_group<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        engagement_id: &'a str,
        input: &'a AssignPayGroupInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value>;

    fn transition_engagement<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        engagement_id: &'a str,
        input: &'a TransitionEngagementInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value>;

    fn create_compensation<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        input: &'a CreateCompensationInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value>;

    fn transition_compensation<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        compensation_id: &'a str,
        input: &'a TransitionCompensationInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value>;

    fn create_pay_group<'a>(
        &'a self,
        actor: &'a CoreWriteActor,
        input: &'a CreatePayGroupInput,
        key: &'a str,
    ) -> CoreWriteFuture<'a, Value>;
}

/// `people_payroll_stmt_5` binds (retained order; user id is always the
/// schema-forbidden null).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsertPerson {
    pub id: String,
    pub company_id: String,
    pub legal_name: String,
    pub preferred_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub country_code: String,
    pub user_id: String,
    pub now: i64,
}

/// `people_payroll_stmt_6` binds (retained order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsertEngagement {
    pub id: String,
    pub person_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub worker_type: String,
    pub employment_type: String,
    pub start_date: String,
    pub end_date: Option<String>,
    pub manager_person_id: Option<String>,
    pub job_title: String,
    pub currency: String,
    pub pay_group_id: Option<String>,
    pub user_id: String,
    pub now: i64,
}

/// `people_payroll_stmt_7` binds (retained order).
#[derive(Clone, Debug, PartialEq)]
pub struct InsertCompensation {
    pub id: String,
    pub engagement_id: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub pay_frequency: String,
    pub base: i64,
    pub hourly: i64,
    pub daily: i64,
    pub standard_daily_hours: f64,
    pub expected_hours: f64,
    pub currency: String,
    pub components_json: String,
    pub user_id: String,
    pub now: i64,
}

/// Receipt/audit/outbox finish request (country-packs ledger shape).
#[derive(Clone, Debug)]
pub struct FinishRequest {
    pub key: String,
    pub operation: String,
    pub record_id: String,
    pub record_type: String,
    pub request_hash: String,
    pub result: Value,
    pub version: i64,
    pub now: i64,
    pub user_id: String,
    pub assignment_id: String,
    pub authority_json: String,
    pub company_id: String,
}

/// Owner store bound to one caller transaction.
#[allow(clippy::too_many_arguments)]
pub trait CoreWriteStore: Send {
    fn current_receipt<'a>(&'a mut self, key: &'a str) -> CoreWriteFuture<'a, Option<ReceiptRow>>;

    /// `wf_native_read_command_receipt_record_id` (`SELECT record_id ...`).
    fn current_record_id<'a>(&'a mut self, key: &'a str) -> CoreWriteFuture<'a, Option<String>>;

    fn legacy_receipt<'a>(&'a mut self, key: &'a str) -> CoreWriteFuture<'a, bool>;

    fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> CoreWriteFuture<'a, ()>;

    /// Retained statement 4 (`stageReceiptEffect`): hr receipt row.
    fn insert_hr_receipt<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: i64,
    ) -> CoreWriteFuture<'a, ()>;

    fn insert_person<'a>(&'a mut self, person: &'a InsertPerson) -> CoreWriteFuture<'a, ()>;

    /// `people_payroll_rd_payroll_person_engagement` existence probe.
    fn person_exists<'a>(
        &'a mut self,
        person_id: &'a str,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, bool>;

    fn insert_engagement<'a>(
        &'a mut self,
        engagement: &'a InsertEngagement,
    ) -> CoreWriteFuture<'a, ()>;

    /// `people_payroll_rd_payroll_engagement_scoped` first row.
    fn engagement_scoped<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CoreWriteFuture<'a, Option<EngagementScopedRow>>;

    /// One retained `pp_guard_*` EXISTS-condition; `fail` is raised when
    /// the guarded predicate no longer holds.
    fn guard<'a>(
        &'a mut self,
        kind: &'a str,
        binds: Vec<Value>,
        fail: BusinessError,
    ) -> CoreWriteFuture<'a, ()>;

    /// Finance `snapshotMoney` for one compensation amount: Company
    /// scale + FX-rate read, USD conversion, `money_snapshot_insert`
    /// row, all inside the caller transaction.
    #[allow(clippy::too_many_arguments)]
    fn snapshot_money<'a>(
        &'a mut self,
        company_id: &'a str,
        source_id: &'a str,
        amount_kind: &'a str,
        transaction_date: &'a str,
        currency: &'a str,
        required_scale: i64,
        amount_units: i64,
        now: i64,
    ) -> CoreWriteFuture<'a, ()>;

    fn insert_compensation<'a>(
        &'a mut self,
        compensation: &'a InsertCompensation,
    ) -> CoreWriteFuture<'a, ()>;

    /// `people_payroll_rd_org_engagement_active_level_absent` first row.
    fn active_level_absent<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, bool>;

    /// `people_payroll_stmt_8`.
    fn assign_pay_group<'a>(
        &'a mut self,
        pay_group_id: Option<&'a str>,
        now: i64,
        engagement_id: &'a str,
    ) -> CoreWriteFuture<'a, ()>;

    /// `people_payroll_rd_payroll_compensation_draft` existence probe.
    fn compensation_draft_exists<'a>(
        &'a mut self,
        compensation_id: &'a str,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, bool>;

    /// `people_payroll_rd_payroll_compensation_scoped` first row.
    fn compensation_scoped<'a>(
        &'a mut self,
        compensation_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CoreWriteFuture<'a, Option<CompensationScopedRow>>;

    /// `people_payroll_stmt_9`.
    fn update_compensation<'a>(
        &'a mut self,
        status: &'a str,
        user_id: &'a str,
        now: i64,
        compensation_id: &'a str,
    ) -> CoreWriteFuture<'a, ()>;

    /// `wf_native_payroll_owner_facts_11` decision-evidence insert.
    #[allow(clippy::too_many_arguments)]
    fn insert_decision_evidence<'a>(
        &'a mut self,
        id: &'a str,
        command_id: &'a str,
        compensation_id: &'a str,
        action: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        reviewed_version: i64,
        input_digest: &'a str,
        now: i64,
    ) -> CoreWriteFuture<'a, ()>;

    /// `org_read_organization_graph` snapshot text (five Company binds).
    fn org_graph_snapshot<'a>(&'a mut self, company_id: &'a str) -> CoreWriteFuture<'a, String>;

    /// `org_guard_organization_graph` condition over the snapshot read
    /// earlier in this transaction; `fail` when the graph changed.
    fn org_graph_guard<'a>(
        &'a mut self,
        company_id: &'a str,
        snapshot: &'a str,
        fail: BusinessError,
    ) -> CoreWriteFuture<'a, ()>;

    /// `people_payroll_rd_payroll_engagement_user_scoped` first row.
    fn engagement_user_scoped<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CoreWriteFuture<'a, Option<EngagementUserRow>>;

    /// `org_readrosterpeople` rows for the Company.
    fn roster_people<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, Vec<RosterPerson>>;

    /// `org_readrosterpositions` rows for the Company.
    fn roster_positions<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CoreWriteFuture<'a, Vec<RosterPosition>>;

    /// `org_read_level_number` first row.
    fn level_number<'a>(
        &'a mut self,
        company_id: &'a str,
        level_id: &'a str,
    ) -> CoreWriteFuture<'a, Option<i64>>;

    /// `people_payroll_stmt_10`.
    fn update_engagement_transition<'a>(
        &'a mut self,
        status: &'a str,
        end_date: Option<&'a str>,
        now: i64,
        engagement_id: &'a str,
    ) -> CoreWriteFuture<'a, ()>;

    /// `people_payroll_stmt_11` legacy-employee status sync.
    fn sync_employee_status<'a>(&'a mut self, person_id: &'a str) -> CoreWriteFuture<'a, ()>;

    /// `w_owner_revoke_engagement` assignment revocation.
    fn revoke_assignments<'a>(
        &'a mut self,
        now: i64,
        user_id: &'a str,
        company_id: &'a str,
        person_id: &'a str,
    ) -> CoreWriteFuture<'a, ()>;

    /// `people_payroll_stmt_16`.
    fn insert_pay_group<'a>(
        &'a mut self,
        group_id: &'a str,
        company_id: &'a str,
        input: &'a CreatePayGroupInput,
        user_id: &'a str,
        now: i64,
    ) -> CoreWriteFuture<'a, ()>;
}

/// Retained workflow request hash (`nativePpCommit`): sha256 over
/// `{actor,assignment,role,authority,company,branch,department,
/// operation,recordId,input}`. The gateway actor carries no authority
/// object, so `authority` is `null` (documented deviation, shared with
/// the sibling slices). Keys are sorted by the serde_json map.
pub fn request_hash(
    actor: &CoreWriteActor,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> String {
    let image = serde_json::json!({
        "actor": actor.user_id,
        "assignment": actor.assignment_id,
        "role": actor.role,
        "authority": null,
        "company": actor.company_id,
        "branch": actor.branch_id,
        "department": actor.department_id,
        "operation": operation,
        "recordId": record_id,
        "input": input,
    });
    sha256_hex(&image.to_string())
}

/// Retained create digest (`command()` helper in the TS application):
/// sha256 over `{input,userId,assignmentId,role,authority}`.
pub fn command_digest(actor: &CoreWriteActor, input: &Value) -> String {
    let image = serde_json::json!({
        "input": input,
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
        "role": actor.role,
        "authority": null,
    });
    sha256_hex(&image.to_string())
}

fn key_guard(key: &str) -> Result<(), BusinessError> {
    if valid_command_key(key) {
        Ok(())
    } else {
        Err(command_key_required())
    }
}

struct FinishRequestArgs<'a> {
    actor: &'a CoreWriteActor,
    key: &'a str,
    operation: &'a str,
    record_id: &'a str,
    record_type: &'a str,
    hash: String,
    result: &'a Value,
    version: i64,
    now: i64,
}

fn finish_request(args: FinishRequestArgs<'_>) -> FinishRequest {
    let FinishRequestArgs {
        actor,
        key,
        operation,
        record_id,
        record_type,
        hash,
        result,
        version,
        now,
    } = args;
    FinishRequest {
        key: key.to_owned(),
        operation: operation.to_owned(),
        record_id: record_id.to_owned(),
        record_type: record_type.to_owned(),
        request_hash: hash,
        result: result.clone(),
        version,
        now,
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        authority_json: actor.authority_json(),
        company_id: actor.company_id.clone(),
    }
}

/// Retained `replayCommand`: receipt hash must match the fingerprint
/// recomputed against the stored record id.
async fn replay<S: CoreWriteStore>(
    store: &mut S,
    actor: &CoreWriteActor,
    key: &str,
    operation: &str,
    expected_record_id: Option<&str>,
    input: &Value,
) -> Result<Option<Value>, BusinessError> {
    let Some(row) = store.current_receipt(key).await? else {
        return Ok(None);
    };
    let hash = request_hash(actor, operation, &row.record_id, input);
    let record_matches = expected_record_id.is_none_or(|expected| expected == row.record_id);
    if !record_matches || hash != row.request_hash {
        return Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        ));
    }
    let result_json = row.result_json.ok_or_else(unavailable)?;
    serde_json::from_str(&result_json)
        .map(Some)
        .map_err(|_| unavailable())
}

/// Retained `command()` helper for the three legacy-aware creates: a
/// current workflow receipt replays, a bare `hr_command_receipts` row
/// is the legacy conflict.
async fn legacy_command<S: CoreWriteStore>(
    store: &mut S,
    actor: &CoreWriteActor,
    key: &str,
    operation: &str,
    input: &Value,
) -> Result<Option<Value>, BusinessError> {
    if let Some(record_id) = store.current_record_id(key).await? {
        return replay(store, actor, key, operation, Some(&record_id), input).await;
    }
    if store.legacy_receipt(key).await? {
        return Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "This legacy command has no work context. Review its result before retrying.",
        ));
    }
    Ok(None)
}

fn engagement_changed() -> BusinessError {
    conflict(
        "ENGAGEMENT_CHANGED",
        "The engagement changed. Reload before retrying.",
    )
}

fn bind<T: Into<Value>>(value: T) -> Value {
    value.into()
}

fn opt_bind(value: Option<&str>) -> Value {
    match value {
        Some(text) => Value::String(text.to_owned()),
        None => Value::Null,
    }
}

/// `createPerson`: authorize `people.manage`, legacy-aware replay,
/// statement 5 insert, statement 4 hr receipt, ledger finish.
pub async fn create_person<S: CoreWriteStore>(
    store: &mut S,
    actor: &CoreWriteActor,
    input: &CreatePersonInput,
    key: &str,
    person_id: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permission(actor, "people.manage")?;
    key_guard(key)?;
    let operation = "people.person.create";
    let input_value = input.input_value();
    if let Some(previous) = legacy_command(store, actor, key, operation, &input_value).await? {
        return Ok(previous);
    }
    let result = CreatePersonResult {
        id: person_id.to_owned(),
        legal_name: input.legal_name.clone(),
        status: "active".to_owned(),
        version: 1,
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
    let digest = command_digest(actor, &input_value);
    let hash = request_hash(actor, operation, person_id, &input_value);
    store
        .insert_person(&InsertPerson {
            id: person_id.to_owned(),
            company_id: actor.company_id.clone(),
            legal_name: input.legal_name.clone(),
            preferred_name: input.preferred_name.clone(),
            email: input.email.clone(),
            phone: input.phone.clone(),
            country_code: input.country_code.clone(),
            user_id: actor.user_id.clone(),
            now,
        })
        .await?;
    store
        .insert_hr_receipt(key, operation, &digest, &result_json, now)
        .await?;
    store
        .finish(&finish_request(FinishRequestArgs {
            actor,
            key,
            operation,
            record_id: person_id,
            record_type: "hr_person",
            hash,
            result: &result_value,
            version: 1,
            now,
        }))
        .await?;
    Ok(result_value)
}

/// `createEngagement`: authorize `people.manage`, legacy-aware replay,
/// person probe (404), date/type rules, statement 6 insert, hr receipt,
/// ledger finish.
pub async fn create_engagement<S: CoreWriteStore>(
    store: &mut S,
    actor: &CoreWriteActor,
    input: &CreateEngagementInput,
    key: &str,
    engagement_id: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permission(actor, "people.manage")?;
    key_guard(key)?;
    let operation = "people.engagement.create";
    let input_value = input.input_value();
    if let Some(previous) = legacy_command(store, actor, key, operation, &input_value).await? {
        return Ok(previous);
    }
    if !store
        .person_exists(&input.person_id, &actor.company_id)
        .await?
    {
        return Err(not_found("PERSON_NOT_FOUND", "Person not found."));
    }
    if input
        .end_date
        .as_deref()
        .is_some_and(|end| end < input.start_date.as_str())
    {
        return Err(unprocessable(
            "INVALID_DATES",
            "End date must be on or after start date.",
        ));
    }
    if input.worker_type == "employee" && input.employment_type == "contractor" {
        return Err(unprocessable(
            "INVALID_WORKER_TYPE",
            "Employee engagements cannot use contractor employment type.",
        ));
    }
    let result = CreateEngagementResult {
        id: engagement_id.to_owned(),
        person_id: input.person_id.clone(),
        status: "onboarding".to_owned(),
        version: 1,
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
    let digest = command_digest(actor, &input_value);
    let hash = request_hash(actor, operation, engagement_id, &input_value);
    store
        .insert_engagement(&InsertEngagement {
            id: engagement_id.to_owned(),
            person_id: input.person_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: input.branch_id.clone().or_else(|| actor.branch_id.clone()),
            department_id: input
                .department_id
                .clone()
                .or_else(|| actor.department_id.clone()),
            worker_type: input.worker_type.clone(),
            employment_type: input.employment_type.clone(),
            start_date: input.start_date.clone(),
            end_date: input.end_date.clone(),
            manager_person_id: input.manager_person_id.clone(),
            job_title: input.job_title.clone(),
            currency: input.currency.clone(),
            pay_group_id: input.pay_group_id.clone(),
            user_id: actor.user_id.clone(),
            now,
        })
        .await?;
    store
        .insert_hr_receipt(key, operation, &digest, &result_json, now)
        .await?;
    store
        .finish(&finish_request(FinishRequestArgs {
            actor,
            key,
            operation,
            record_id: engagement_id,
            record_type: "hr_engagement",
            hash,
            result: &result_value,
            version: 1,
            now,
        }))
        .await?;
    Ok(result_value)
}

/// `createPayGroup`: authorize `payroll.prepare`, legacy-aware replay,
/// statement 16 insert, hr receipt, ledger finish.
pub async fn create_pay_group<S: CoreWriteStore>(
    store: &mut S,
    actor: &CoreWriteActor,
    input: &CreatePayGroupInput,
    key: &str,
    group_id: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    key_guard(key)?;
    let operation = "people.pay-group.create";
    let input_value = input.input_value();
    if let Some(previous) = legacy_command(store, actor, key, operation, &input_value).await? {
        return Ok(previous);
    }
    let result = CreatePayGroupResult {
        id: group_id.to_owned(),
        name: input.name.clone(),
        country_code: input.country_code.clone(),
        currency: input.currency.clone(),
        frequency: input.frequency.clone(),
        timezone: input.timezone.clone(),
        overtime_multiplier_bps: input.overtime_multiplier_bps,
        proration_method: input.proration_method.clone(),
        status: "active".to_owned(),
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
    let digest = command_digest(actor, &input_value);
    let hash = request_hash(actor, operation, group_id, &input_value);
    store
        .insert_pay_group(group_id, &actor.company_id, input, &actor.user_id, now)
        .await?;
    store
        .insert_hr_receipt(key, operation, &digest, &result_json, now)
        .await?;
    store
        .finish(&finish_request(FinishRequestArgs {
            actor,
            key,
            operation,
            record_id: group_id,
            record_type: "hr_pay_group",
            hash,
            result: &result_value,
            version: 1,
            now,
        }))
        .await?;
    Ok(result_value)
}

/// `createCompensation`: authorize `people.manage`, direct replay,
/// scoped engagement read (404), currency/date rules, minor conversion,
/// duplicate-component rule, finance money snapshots in retained order,
/// engagement version+currency guard, statement 7 insert, finish. The
/// retained id is `comp-{key}`.
pub async fn create_compensation<S: CoreWriteStore>(
    store: &mut S,
    actor: &CoreWriteActor,
    input: &CreateCompensationInput,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permission(actor, "people.manage")?;
    key_guard(key)?;
    let operation = "people.compensation.create";
    let id = format!("comp-{key}");
    let input_value = input.input_value();
    if let Some(previous) = replay(store, actor, key, operation, Some(&id), &input_value).await? {
        return Ok(previous);
    }
    let engagement = store
        .engagement_scoped(
            &input.engagement_id,
            &actor.company_id,
            actor.branch_id.as_deref(),
            actor.department_id.as_deref(),
        )
        .await?
        .ok_or_else(|| {
            not_found(
                "ENGAGEMENT_NOT_FOUND",
                "Engagement not found in your scope.",
            )
        })?;
    if engagement.currency != input.currency {
        return Err(unprocessable(
            "CURRENCY_MISMATCH",
            "Compensation must use the engagement currency.",
        ));
    }
    if input
        .effective_to
        .as_deref()
        .is_some_and(|end| end < input.effective_from.as_str())
    {
        return Err(unprocessable(
            "INVALID_DATES",
            "Effective end must follow the start date.",
        ));
    }
    let base = decimal_to_minor(&input.base_amount)?;
    let hourly = decimal_to_minor(&input.hourly_rate)?;
    let daily = decimal_to_minor(&input.daily_rate)?;
    let mut component_amounts = Vec::with_capacity(input.components.len());
    for component in &input.components {
        component_amounts.push(decimal_to_minor(&component.amount)?);
    }
    let codes: std::collections::HashSet<&str> =
        input.components.iter().map(|c| c.code.as_str()).collect();
    if codes.len() != input.components.len() {
        return Err(unprocessable(
            "DUPLICATE_COMPONENT",
            "Each compensation component needs a distinct code.",
        ));
    }
    let mut amounts: Vec<(String, i64)> = vec![
        ("base".to_owned(), base),
        ("hourly_rate".to_owned(), hourly),
        ("daily_rate".to_owned(), daily),
    ];
    for (component, amount) in input.components.iter().zip(component_amounts.iter()) {
        amounts.push((format!("component:{}", component.code), *amount));
    }
    for (kind, amount) in &amounts {
        store
            .snapshot_money(
                &actor.company_id,
                &id,
                kind,
                &input.effective_from,
                &input.currency,
                2,
                *amount,
                now,
            )
            .await?;
    }
    store
        .guard(
            crate::adapters::native_guard_sql::PP_GUARD_ENGAGEMENT_VERSION_CURRENCY,
            vec![
                bind(input.engagement_id.clone()),
                bind(engagement.version),
                bind(input.currency.clone()),
            ],
            engagement_changed(),
        )
        .await?;
    let components_json = format!(
        "[{}]",
        input
            .components
            .iter()
            .map(|c| c.json_image())
            .collect::<Vec<_>>()
            .join(",")
    );
    store
        .insert_compensation(&InsertCompensation {
            id: id.clone(),
            engagement_id: input.engagement_id.clone(),
            effective_from: input.effective_from.clone(),
            effective_to: input.effective_to.clone(),
            pay_frequency: input.pay_frequency.clone(),
            base,
            hourly,
            daily,
            standard_daily_hours: input.standard_daily_hours,
            expected_hours: input.expected_hours,
            currency: input.currency.clone(),
            components_json,
            user_id: actor.user_id.clone(),
            now,
        })
        .await?;
    let result = CreateCompensationResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let hash = request_hash(actor, operation, &id, &input_value);
    store
        .finish(&finish_request(FinishRequestArgs {
            actor,
            key,
            operation,
            record_id: &id,
            record_type: "hr_compensation_revision",
            hash,
            result: &result_value,
            version: 1,
            now,
        }))
        .await?;
    Ok(result_value)
}

/// `assignPayGroup`: authorize `people.manage`, direct replay, active
/// staff-level pre-read (422), scoped-version / active-level / pay-group
/// guards, statement 8 update, finish.
pub async fn assign_pay_group<S: CoreWriteStore>(
    store: &mut S,
    actor: &CoreWriteActor,
    engagement_id: &str,
    input: &AssignPayGroupInput,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permission(actor, "people.manage")?;
    key_guard(key)?;
    let operation = "people.pay-group.assign";
    let input_value = input.input_value();
    if let Some(previous) = replay(
        store,
        actor,
        key,
        operation,
        Some(engagement_id),
        &input_value,
    )
    .await?
    {
        return Ok(previous);
    }
    if store
        .active_level_absent(engagement_id, &actor.company_id)
        .await?
    {
        return Err(unprocessable(
            "LEVEL_REQUIRED",
            "Assign an active staff level before updating this engagement.",
        ));
    }
    store
        .guard(
            crate::adapters::native_guard_sql::PP_GUARD_ENGAGEMENT_VERSION_SCOPED,
            vec![
                bind(engagement_id.to_owned()),
                bind(actor.company_id.clone()),
                bind(input.expected_version),
                opt_bind(actor.branch_id.as_deref()),
                opt_bind(actor.branch_id.as_deref()),
                opt_bind(actor.department_id.as_deref()),
                opt_bind(actor.department_id.as_deref()),
            ],
            engagement_changed(),
        )
        .await?;
    store
        .guard(
            crate::adapters::native_guard_sql::PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT,
            vec![bind(engagement_id.to_owned())],
            conflict(
                "LEVEL_REQUIRED",
                "Assign an active staff level before updating this engagement.",
            ),
        )
        .await?;
    store
        .guard(
            crate::adapters::native_guard_sql::PP_GUARD_PAY_GROUP_NULL_OR_ACTIVE,
            vec![
                opt_bind(input.pay_group_id.as_deref()),
                bind(engagement_id.to_owned()),
                opt_bind(input.pay_group_id.as_deref()),
            ],
            conflict(
                "PAY_GROUP_INVALID",
                "Choose an active pay group in this engagement's currency.",
            ),
        )
        .await?;
    store
        .assign_pay_group(input.pay_group_id.as_deref(), now, engagement_id)
        .await?;
    let result = AssignPayGroupResult {
        id: engagement_id.to_owned(),
        version: input.expected_version + 1,
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let hash = request_hash(actor, operation, engagement_id, &input_value);
    store
        .finish(&finish_request(FinishRequestArgs {
            actor,
            key,
            operation,
            record_id: engagement_id,
            record_type: "hr_engagement",
            hash,
            result: &result_value,
            version: result.version,
            now,
        }))
        .await?;
    Ok(result_value)
}

/// `transitionCompensation`: authorize `people.compensation.approve`,
/// direct replay, evaluation-draft fence (409), scoped read (404),
/// self-review fence (409), revision guard, overlap guard when
/// approving, statement 9 update, decision evidence, finish.
pub async fn transition_compensation<S: CoreWriteStore>(
    store: &mut S,
    actor: &CoreWriteActor,
    compensation_id: &str,
    input: &TransitionCompensationInput,
    key: &str,
    evidence_id: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permission(actor, "people.compensation.approve")?;
    key_guard(key)?;
    let operation = "people.compensation.transition";
    let input_value = input.input_value();
    if let Some(previous) = replay(
        store,
        actor,
        key,
        operation,
        Some(compensation_id),
        &input_value,
    )
    .await?
    {
        return Ok(previous);
    }
    if store
        .compensation_draft_exists(compensation_id, &actor.company_id)
        .await?
    {
        return Err(conflict(
            "EVALUATION_COMPENSATION_WORKFLOW_REQUIRED",
            "Approve this draft in People evaluation so the original and new pay intervals commit together.",
        ));
    }
    let row = store
        .compensation_scoped(
            compensation_id,
            &actor.company_id,
            actor.branch_id.as_deref(),
            actor.department_id.as_deref(),
        )
        .await?
        .ok_or_else(|| {
            not_found(
                "COMPENSATION_NOT_FOUND",
                "Compensation not found in your scope.",
            )
        })?;
    if actor.same_person(row.created_by.as_deref()) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different person must approve compensation.",
        ));
    }
    let from_status = if input.status == "approved" {
        "draft"
    } else {
        "approved"
    };
    store
        .guard(
            crate::adapters::native_guard_sql::PP_GUARD_COMPENSATION_REVISION_VERSION,
            vec![
                bind(compensation_id.to_owned()),
                bind(input.expected_version),
                bind(from_status.to_owned()),
            ],
            conflict(
                "COMPENSATION_CHANGED",
                "The compensation revision changed. Reload before deciding.",
            ),
        )
        .await?;
    if input.status == "approved" {
        store
            .guard(
                crate::adapters::native_guard_sql::PP_GUARD_COMPENSATION_OVERLAP,
                vec![
                    bind(row.engagement_id.clone()),
                    bind(compensation_id.to_owned()),
                    opt_bind(row.effective_to.as_deref()),
                    bind(row.effective_from.clone()),
                ],
                conflict(
                    "COMPENSATION_OVERLAP",
                    "Another approved compensation already covers this period.",
                ),
            )
            .await?;
    }
    store
        .update_compensation(&input.status, &actor.user_id, now, compensation_id)
        .await?;
    let result = TransitionResult {
        id: compensation_id.to_owned(),
        status: input.status.clone(),
        version: input.expected_version + 1,
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let hash = request_hash(actor, operation, compensation_id, &input_value);
    store
        .finish(&finish_request(FinishRequestArgs {
            actor,
            key,
            operation,
            record_id: compensation_id,
            record_type: "hr_compensation_revision",
            hash,
            result: &result_value,
            version: result.version,
            now,
        }))
        .await?;
    let digest = sha256_hex(&input.json_image());
    store
        .insert_decision_evidence(
            evidence_id,
            key,
            compensation_id,
            &format!("people.compensation.{}", input.status),
            &actor.user_id,
            &actor.assignment_id,
            input.expected_version,
            &digest,
            now,
        )
        .await?;
    Ok(result_value)
}

/// UTC `YYYY-MM-DD` for a millisecond timestamp (civil-from-days).
fn utc_date(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}")
}

/// Retained `validateStaffOrganization(..., required=true)` arm used by
/// engagement activation: roster merge, `reportingIssues`, direct-report
/// level fence, then the joined-issues 422.
async fn validate_staff<S: CoreWriteStore>(
    store: &mut S,
    company_id: &str,
    row: &EngagementUserRow,
    now: i64,
) -> Result<(), BusinessError> {
    let people = store.roster_people(company_id).await?;
    let positions = store.roster_positions(company_id).await?;
    let level_number = match &row.level_id {
        Some(level_id) => store.level_number(company_id, level_id).await?,
        None => None,
    };
    let mut candidate = people
        .iter()
        .find(|p| p.person_id == row.person_id)
        .cloned()
        .unwrap_or_else(|| RosterPerson {
            person_id: row.person_id.clone(),
            company_id: company_id.to_owned(),
            branch_id: None,
            department_id: None,
            position_id: None,
            manager_person_id: None,
            level_id: None,
            level_number: None,
            status: String::new(),
            person_status: String::new(),
            start_date: String::new(),
            end_date: None,
        });
    candidate.branch_id = row.branch_id.clone();
    candidate.department_id = row.department_id.clone();
    candidate.position_id = row.position_id.clone();
    candidate.level_id = row.level_id.clone();
    candidate.manager_person_id = row.manager_person_id.clone();
    candidate.company_id = company_id.to_owned();
    candidate.level_number = level_number;
    let mut merged: Vec<RosterPerson> = people
        .iter()
        .filter(|p| p.person_id != candidate.person_id)
        .cloned()
        .collect();
    merged.push(candidate.clone());
    let issues = reporting_issues(&candidate, &merged, &positions, &utc_date(now));
    for report in &merged {
        if report.person_id != candidate.person_id
            && report.manager_person_id.as_deref() == Some(candidate.person_id.as_str())
            && report.status == "active"
            && report.level_number.is_some()
            && candidate.level_number.is_some()
            && report.level_number <= candidate.level_number
        {
            return Err(unprocessable(
                "MANAGER_LEVEL_INVALID",
                "Reassign direct reports before changing their manager to an equal or less senior level.",
            ));
        }
    }
    if !issues.is_empty() {
        let message: &'static str = Box::leak(issues.join(" ").into_boxed_str());
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "STAFF_ORGANIZATION_INCOMPLETE",
            message,
        ));
    }
    Ok(())
}

/// `transitionEngagement`: authorize `people.manage`, beta gate (409),
/// direct replay, organization graph snapshot, scoped read (404),
/// staff-organization validation when activating, self-deactivation
/// fence, transition validity, end-date rules, graph + version +
/// level guards, statement 10 update, employee sync, assignment
/// revocation on deactivation, finish.
pub async fn transition_engagement<S: CoreWriteStore>(
    store: &mut S,
    actor: &CoreWriteActor,
    engagement_id: &str,
    input: &TransitionEngagementInput,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    require_permission(actor, "people.manage")?;
    if !actor.beta {
        return Err(conflict(
            "LIFECYCLE_REQUIRED",
            "Use the person lifecycle workflow to review verified accounts and the effective time.",
        ));
    }
    key_guard(key)?;
    let operation = "people.engagement.transition";
    let input_value = input.input_value();
    if let Some(previous) = replay(
        store,
        actor,
        key,
        operation,
        Some(engagement_id),
        &input_value,
    )
    .await?
    {
        return Ok(previous);
    }
    let snapshot = store.org_graph_snapshot(&actor.company_id).await?;
    let row = store
        .engagement_user_scoped(
            engagement_id,
            &actor.company_id,
            actor.branch_id.as_deref(),
            actor.department_id.as_deref(),
        )
        .await?
        .ok_or_else(|| {
            not_found(
                "ENGAGEMENT_NOT_FOUND",
                "Engagement not found in your scope.",
            )
        })?;
    if input.status == "active" {
        validate_staff(store, &actor.company_id, &row, now).await?;
    }
    if row.user_id.as_deref() == Some(actor.user_id.as_str()) && input.status != "active" {
        return Err(conflict(
            "SELF_DEACTIVATION",
            "Another HR administrator must deactivate your engagement.",
        ));
    }
    let valid = (row.status == "onboarding" && input.status == "active")
        || (matches!(row.status.as_str(), "active" | "suspended") && input.status != row.status);
    if !valid {
        return Err(conflict(
            "INVALID_ENGAGEMENT_TRANSITION",
            "Engagement cannot move through that transition.",
        ));
    }
    if input.status == "ended" && input.end_date.is_none() {
        return Err(unprocessable(
            "END_DATE_REQUIRED",
            "Enter the final date of engagement.",
        ));
    }
    if input
        .end_date
        .as_deref()
        .is_some_and(|end| end < row.start_date.as_str())
    {
        return Err(unprocessable(
            "INVALID_DATES",
            "End date must be on or after start date.",
        ));
    }
    store
        .org_graph_guard(
            &actor.company_id,
            &snapshot,
            conflict(
                "ORGANIZATION_CHANGED",
                "The organization changed. Reload and review before submitting.",
            ),
        )
        .await?;
    store
        .guard(
            crate::adapters::native_guard_sql::PP_GUARD_ENGAGEMENT_VERSION,
            vec![
                bind(engagement_id.to_owned()),
                bind(actor.company_id.clone()),
                bind(input.expected_version),
                bind(row.status.clone()),
            ],
            engagement_changed(),
        )
        .await?;
    if input.status == "active" {
        store
            .guard(
                crate::adapters::native_guard_sql::PP_GUARD_ORG_ENGAGEMENT_LEVEL_ACTIVE,
                vec![bind(engagement_id.to_owned())],
                conflict(
                    "LEVEL_REQUIRED",
                    "Assign an active staff level before activating this engagement.",
                ),
            )
            .await?;
    }
    store
        .update_engagement_transition(&input.status, input.end_date.as_deref(), now, engagement_id)
        .await?;
    store.sync_employee_status(&row.person_id).await?;
    if input.status != "active"
        && let Some(user_id) = row.user_id.as_deref()
    {
        store
            .revoke_assignments(now, user_id, &actor.company_id, &row.person_id)
            .await?;
    }
    let result = TransitionResult {
        id: engagement_id.to_owned(),
        status: input.status.clone(),
        version: input.expected_version + 1,
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let hash = request_hash(actor, operation, engagement_id, &input_value);
    store
        .finish(&finish_request(FinishRequestArgs {
            actor,
            key,
            operation,
            record_id: engagement_id,
            record_type: "hr_engagement",
            hash,
            result: &result_value,
            version: result.version,
            now,
        }))
        .await?;
    Ok(result_value)
}

#[cfg(test)]
mod tests {
    use super::super::domain::*;
    use super::*;
    use serde_json::json;

    fn actor(permissions: &[&str], beta: bool) -> CoreWriteActor {
        CoreWriteActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            role: "hr".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            branch_id: None,
            department_id: None,
            beta,
        }
    }

    #[derive(Default)]
    struct FakeStore {
        current: Option<ReceiptRow>,
        current_record: Option<String>,
        legacy: bool,
        person: bool,
        engagement: Option<EngagementScopedRow>,
        snapshots: Vec<(String, i64)>,
        snapshot_fail: bool,
        absent_level: bool,
        comp_draft: bool,
        comp_row: Option<CompensationScopedRow>,
        eng_row: Option<EngagementUserRow>,
        roster_people: Vec<RosterPerson>,
        roster_positions: Vec<RosterPosition>,
        level_number: Option<i64>,
        calls: Vec<String>,
        finished: Option<FinishRequest>,
    }

    macro_rules! ok {
        ($value:expr) => {
            Box::pin(async move { Ok($value) })
        };
    }

    impl CoreWriteStore for FakeStore {
        fn current_receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> CoreWriteFuture<'a, Option<ReceiptRow>> {
            self.calls.push("current".into());
            ok!(self.current.clone())
        }
        fn current_record_id<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> CoreWriteFuture<'a, Option<String>> {
            self.calls.push("current_record".into());
            ok!(self.current_record.clone())
        }
        fn legacy_receipt<'a>(&'a mut self, _key: &'a str) -> CoreWriteFuture<'a, bool> {
            self.calls.push("legacy".into());
            ok!(self.legacy)
        }
        fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> CoreWriteFuture<'a, ()> {
            self.calls.push("finish".into());
            self.finished = Some(request.clone());
            ok!(())
        }
        fn insert_hr_receipt<'a>(
            &'a mut self,
            _k: &'a str,
            _o: &'a str,
            _d: &'a str,
            _r: &'a str,
            _n: i64,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("hr_receipt".into());
            ok!(())
        }
        fn insert_person<'a>(&'a mut self, _p: &'a InsertPerson) -> CoreWriteFuture<'a, ()> {
            self.calls.push("insert_person".into());
            ok!(())
        }
        fn person_exists<'a>(&'a mut self, _p: &'a str, _c: &'a str) -> CoreWriteFuture<'a, bool> {
            self.calls.push("person_exists".into());
            ok!(self.person)
        }
        fn insert_engagement<'a>(
            &'a mut self,
            _e: &'a InsertEngagement,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("insert_engagement".into());
            ok!(())
        }
        fn engagement_scoped<'a>(
            &'a mut self,
            _e: &'a str,
            _c: &'a str,
            _b: Option<&'a str>,
            _d: Option<&'a str>,
        ) -> CoreWriteFuture<'a, Option<EngagementScopedRow>> {
            self.calls.push("engagement_scoped".into());
            ok!(self.engagement.clone())
        }
        fn guard<'a>(
            &'a mut self,
            kind: &'a str,
            _binds: Vec<Value>,
            _fail: BusinessError,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push(format!("guard:{kind}"));
            ok!(())
        }
        fn snapshot_money<'a>(
            &'a mut self,
            _c: &'a str,
            _s: &'a str,
            kind: &'a str,
            _d: &'a str,
            _cur: &'a str,
            _scale: i64,
            amount: i64,
            _now: i64,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("snapshot".into());
            if self.snapshot_fail {
                return Box::pin(async move {
                    Err(unprocessable(
                        "MANUAL_RATE_REQUIRED",
                        "A confirmed manual THB/USD rate is required.",
                    ))
                });
            }
            self.snapshots.push((kind.to_owned(), amount));
            ok!(())
        }
        fn insert_compensation<'a>(
            &'a mut self,
            _c: &'a InsertCompensation,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("insert_compensation".into());
            ok!(())
        }
        fn active_level_absent<'a>(
            &'a mut self,
            _e: &'a str,
            _c: &'a str,
        ) -> CoreWriteFuture<'a, bool> {
            self.calls.push("active_level_absent".into());
            ok!(self.absent_level)
        }
        fn assign_pay_group<'a>(
            &'a mut self,
            _p: Option<&'a str>,
            _n: i64,
            _e: &'a str,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("assign_pay_group".into());
            ok!(())
        }
        fn compensation_draft_exists<'a>(
            &'a mut self,
            _c: &'a str,
            _co: &'a str,
        ) -> CoreWriteFuture<'a, bool> {
            self.calls.push("comp_draft".into());
            ok!(self.comp_draft)
        }
        fn compensation_scoped<'a>(
            &'a mut self,
            _c: &'a str,
            _co: &'a str,
            _b: Option<&'a str>,
            _d: Option<&'a str>,
        ) -> CoreWriteFuture<'a, Option<CompensationScopedRow>> {
            self.calls.push("comp_scoped".into());
            ok!(self.comp_row.clone())
        }
        fn update_compensation<'a>(
            &'a mut self,
            _s: &'a str,
            _u: &'a str,
            _n: i64,
            _c: &'a str,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("update_compensation".into());
            ok!(())
        }
        fn insert_decision_evidence<'a>(
            &'a mut self,
            _i: &'a str,
            _k: &'a str,
            _c: &'a str,
            _a: &'a str,
            _u: &'a str,
            _as: &'a str,
            _v: i64,
            _d: &'a str,
            _n: i64,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("decision_evidence".into());
            ok!(())
        }
        fn org_graph_snapshot<'a>(&'a mut self, _c: &'a str) -> CoreWriteFuture<'a, String> {
            self.calls.push("org_snapshot".into());
            ok!("snapshot-1".to_owned())
        }
        fn org_graph_guard<'a>(
            &'a mut self,
            _c: &'a str,
            _s: &'a str,
            _f: BusinessError,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("org_guard".into());
            ok!(())
        }
        fn engagement_user_scoped<'a>(
            &'a mut self,
            _e: &'a str,
            _c: &'a str,
            _b: Option<&'a str>,
            _d: Option<&'a str>,
        ) -> CoreWriteFuture<'a, Option<EngagementUserRow>> {
            self.calls.push("engagement_user_scoped".into());
            ok!(self.eng_row.clone())
        }
        fn roster_people<'a>(&'a mut self, _c: &'a str) -> CoreWriteFuture<'a, Vec<RosterPerson>> {
            self.calls.push("roster_people".into());
            ok!(self.roster_people.clone())
        }
        fn roster_positions<'a>(
            &'a mut self,
            _c: &'a str,
        ) -> CoreWriteFuture<'a, Vec<RosterPosition>> {
            self.calls.push("roster_positions".into());
            ok!(self.roster_positions.clone())
        }
        fn level_number<'a>(
            &'a mut self,
            _c: &'a str,
            _l: &'a str,
        ) -> CoreWriteFuture<'a, Option<i64>> {
            self.calls.push("level_number".into());
            ok!(self.level_number)
        }
        fn update_engagement_transition<'a>(
            &'a mut self,
            _s: &'a str,
            _e: Option<&'a str>,
            _n: i64,
            _id: &'a str,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("update_engagement".into());
            ok!(())
        }
        fn sync_employee_status<'a>(&'a mut self, _p: &'a str) -> CoreWriteFuture<'a, ()> {
            self.calls.push("sync_employee".into());
            ok!(())
        }
        fn revoke_assignments<'a>(
            &'a mut self,
            _n: i64,
            _u: &'a str,
            _c: &'a str,
            _p: &'a str,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("revoke_assignments".into());
            ok!(())
        }
        fn insert_pay_group<'a>(
            &'a mut self,
            _g: &'a str,
            _c: &'a str,
            _i: &'a CreatePayGroupInput,
            _u: &'a str,
            _n: i64,
        ) -> CoreWriteFuture<'a, ()> {
            self.calls.push("insert_pay_group".into());
            ok!(())
        }
    }

    fn person_input() -> CreatePersonInput {
        parse_create_person(&json!({"legalName":"Jane Doe","countryCode":"TH"})).unwrap()
    }

    #[tokio::test]
    async fn create_person_permission_replay_and_legacy_gates() {
        let denied = create_person(
            &mut FakeStore::default(),
            &actor(&[], false),
            &person_input(),
            "cmd-0001",
            "person-1",
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(denied.code, "PERMISSION_REQUIRED");

        let input = person_input();
        let who = actor(&["people.manage"], false);
        let hash = request_hash(
            &who,
            "people.person.create",
            "person-1",
            &input.input_value(),
        );
        let mut store = FakeStore {
            current_record: Some("person-1".into()),
            current: Some(ReceiptRow {
                record_id: "person-1".into(),
                request_hash: hash,
                result_json: Some(
                    r#"{"id":"person-1","legalName":"Jane Doe","status":"active","version":1}"#
                        .into(),
                ),
            }),
            ..Default::default()
        };
        let replayed = create_person(&mut store, &who, &input, "cmd-0001", "person-9", 1)
            .await
            .unwrap();
        assert_eq!(replayed["id"], json!("person-1"));
        assert!(!store.calls.iter().any(|c| c == "insert_person"));

        let mut legacy = FakeStore {
            legacy: true,
            ..Default::default()
        };
        let err = create_person(&mut legacy, &who, &input, "cmd-0002", "person-2", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        assert!(err.message.contains("legacy command"));

        let mut fresh = FakeStore::default();
        let created = create_person(&mut fresh, &who, &input, "cmd-0003", "person-3", 7)
            .await
            .unwrap();
        assert_eq!(created["legalName"], json!("Jane Doe"));
        let joined = fresh.calls.join(",");
        assert!(joined.contains("insert_person"), "{joined}");
        assert!(joined.contains("hr_receipt"), "{joined}");
        assert_eq!(fresh.finished.unwrap().record_type, "hr_person");
    }

    #[tokio::test]
    async fn create_engagement_person_and_type_gates() {
        let who = actor(&["people.manage"], false);
        let base = json!({
            "personId":"person-1","workerType":"employee","employmentType":"salaried",
            "startDate":"2026-01-01","jobTitle":"Clerk","currency":"THB"
        });
        let input = parse_create_engagement(&base).unwrap();
        let mut missing = FakeStore::default();
        let err = create_engagement(&mut missing, &who, &input, "cmd-1001", "eng-1", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PERSON_NOT_FOUND");

        let bad_type = parse_create_engagement(&json!({
            "personId":"person-1","workerType":"employee","employmentType":"contractor",
            "startDate":"2026-01-01","jobTitle":"Clerk","currency":"THB"
        }))
        .unwrap();
        let mut store = FakeStore {
            person: true,
            ..Default::default()
        };
        let err = create_engagement(&mut store, &who, &bad_type, "cmd-1002", "eng-2", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "INVALID_WORKER_TYPE");

        let mut store = FakeStore {
            person: true,
            ..Default::default()
        };
        let created = create_engagement(&mut store, &who, &input, "cmd-1003", "eng-3", 1)
            .await
            .unwrap();
        assert_eq!(created["status"], json!("onboarding"));
    }

    fn comp_input() -> CreateCompensationInput {
        parse_create_compensation(&json!({
            "engagementId":"eng-1","effectiveFrom":"2026-01-01","payFrequency":"monthly",
            "baseAmount":"100.00","currency":"THB",
            "components":[{"code":"allow","label":"Allowance","kind":"earning","amount":"5.00"}]
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn create_compensation_gates_and_snapshot_order() {
        let who = actor(&["people.manage"], false);
        let scoped = EngagementScopedRow {
            currency: "THB".into(),
            version: 3,
        };
        let mut store = FakeStore {
            engagement: Some(scoped.clone()),
            ..Default::default()
        };
        let created = create_compensation(&mut store, &who, &comp_input(), "cmd-2001", 9)
            .await
            .unwrap();
        assert_eq!(created["id"], json!("comp-cmd-2001"));
        assert_eq!(created["status"], json!("draft"));
        assert_eq!(
            store.snapshots,
            vec![
                ("base".to_owned(), 10000),
                ("hourly_rate".to_owned(), 0),
                ("daily_rate".to_owned(), 0),
                ("component:allow".to_owned(), 500),
            ]
        );
        assert!(
            store
                .calls
                .iter()
                .any(|c| c.contains("pp_guard_engagement_version_currency"))
        );

        let mut no_rate = FakeStore {
            engagement: Some(scoped.clone()),
            snapshot_fail: true,
            ..Default::default()
        };
        let err = create_compensation(&mut no_rate, &who, &comp_input(), "cmd-2002", 9)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MANUAL_RATE_REQUIRED");
        assert!(!no_rate.calls.iter().any(|c| c == "insert_compensation"));

        let dup = parse_create_compensation(&json!({
            "engagementId":"eng-1","effectiveFrom":"2026-01-01","payFrequency":"monthly","currency":"THB",
            "components":[
                {"code":"x","label":"A","kind":"earning","amount":"1.00"},
                {"code":"x","label":"B","kind":"earning","amount":"2.00"}
            ]
        }))
        .unwrap();
        let mut store = FakeStore {
            engagement: Some(scoped),
            ..Default::default()
        };
        let err = create_compensation(&mut store, &who, &dup, "cmd-2003", 9)
            .await
            .unwrap_err();
        assert_eq!(err.code, "DUPLICATE_COMPONENT");
    }

    fn comp_row(created_by: &str) -> CompensationScopedRow {
        CompensationScopedRow {
            created_by: Some(created_by.into()),
            engagement_id: "eng-1".into(),
            effective_from: "2026-01-01".into(),
            effective_to: None,
        }
    }

    #[tokio::test]
    async fn transition_compensation_fences() {
        let who = actor(&["people.compensation.approve"], false);
        let input =
            parse_transition_compensation(&json!({"status":"approved","expectedVersion":1}))
                .unwrap();

        let mut draft = FakeStore {
            comp_draft: true,
            ..Default::default()
        };
        let err =
            transition_compensation(&mut draft, &who, "comp-1", &input, "cmd-3001", "ev-1", 1)
                .await
                .unwrap_err();
        assert_eq!(err.code, "EVALUATION_COMPENSATION_WORKFLOW_REQUIRED");

        let mut self_review = FakeStore {
            comp_row: Some(comp_row("user-1")),
            ..Default::default()
        };
        let err = transition_compensation(
            &mut self_review,
            &who,
            "comp-1",
            &input,
            "cmd-3002",
            "ev-1",
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "SELF_REVIEW_FORBIDDEN");

        let mut store = FakeStore {
            comp_row: Some(comp_row("user-2")),
            ..Default::default()
        };
        let done =
            transition_compensation(&mut store, &who, "comp-1", &input, "cmd-3003", "ev-1", 1)
                .await
                .unwrap();
        assert_eq!(done["status"], json!("approved"));
        assert_eq!(done["version"], json!(2));
        let joined = store.calls.join(",");
        assert!(joined.contains("pp_guard_compensation_overlap"), "{joined}");
        assert!(joined.contains("decision_evidence"), "{joined}");
    }

    fn eng_row(status: &str, user_id: Option<&str>) -> EngagementUserRow {
        EngagementUserRow {
            person_id: "person-1".into(),
            user_id: user_id.map(str::to_owned),
            status: status.into(),
            start_date: "2026-01-01".into(),
            branch_id: None,
            department_id: None,
            position_id: Some("pos-1".into()),
            level_id: Some("lvl-1".into()),
            manager_person_id: Some("person-2".into()),
        }
    }

    fn roster_person(person_id: &str, level: i64, manager: Option<&str>) -> RosterPerson {
        RosterPerson {
            person_id: person_id.into(),
            company_id: "acme-co".into(),
            branch_id: None,
            department_id: None,
            position_id: Some("pos-1".into()),
            manager_person_id: manager.map(str::to_owned),
            level_id: Some("lvl-1".into()),
            level_number: Some(level),
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2026-01-01".into(),
            end_date: None,
        }
    }

    #[tokio::test]
    async fn transition_engagement_beta_and_activation_gates() {
        let input =
            parse_transition_engagement(&json!({"status":"active","expectedVersion":1})).unwrap();
        let no_beta = actor(&["people.manage"], false);
        let err = transition_engagement(
            &mut FakeStore::default(),
            &no_beta,
            "eng-1",
            &input,
            "cmd-4001",
            1,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "LIFECYCLE_REQUIRED");

        let who = actor(&["people.manage"], true);
        let mut store = FakeStore {
            eng_row: Some(eng_row("onboarding", Some("person-user"))),
            roster_people: vec![
                roster_person("person-1", 5, Some("person-2")),
                roster_person("person-2", 2, None),
            ],
            roster_positions: vec![RosterPosition {
                id: "pos-1".into(),
                company_id: "acme-co".into(),
                branch_id: None,
                department_id: None,
                is_ceo: 0,
                active: 1,
            }],
            level_number: Some(5),
            ..Default::default()
        };
        let done = transition_engagement(
            &mut store,
            &who,
            "eng-1",
            &input,
            "cmd-4002",
            1_800_000_000_000,
        )
        .await
        .unwrap();
        assert_eq!(done["status"], json!("active"));
        let joined = store.calls.join(",");
        assert!(joined.contains("org_guard"), "{joined}");
        assert!(
            joined.contains("pp_guard_org_engagement_level_active"),
            "{joined}"
        );
        assert!(joined.contains("update_engagement"), "{joined}");

        let suspend =
            parse_transition_engagement(&json!({"status":"suspended","expectedVersion":2}))
                .unwrap();
        let mut self_store = FakeStore {
            eng_row: Some(eng_row("active", Some("user-1"))),
            ..Default::default()
        };
        let err = transition_engagement(&mut self_store, &who, "eng-1", &suspend, "cmd-4003", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "SELF_DEACTIVATION");

        let ended =
            parse_transition_engagement(&json!({"status":"ended","expectedVersion":2})).unwrap();
        let mut active_store = FakeStore {
            eng_row: Some(eng_row("active", Some("other"))),
            ..Default::default()
        };
        let err = transition_engagement(&mut active_store, &who, "eng-1", &ended, "cmd-4004", 1)
            .await
            .unwrap_err();
        assert_eq!(err.code, "END_DATE_REQUIRED");
    }

    #[test]
    fn utc_date_civil_conversion() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(1_800_000_000_000), "2027-01-15");
    }
}
