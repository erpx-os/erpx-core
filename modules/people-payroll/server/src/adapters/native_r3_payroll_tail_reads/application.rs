//! Owner read ports for the native R3 payroll tail reads. No SQL here: the
//! Postgres adapter owns the statements, the domain owns access decisions
//! and DTOs. Wide rows (Thai profiles, posting options, cost assignments)
//! cross as JSON values because the retained statements project driver rows
//! unchanged. Exported file bytes cross through `PayrollFileRead`, the
//! composition-owned object store behind the retained `files.get` port.

use super::domain::{
    CreateThaiProfileInput, DecideThaiProfileInput, PostedRun, ReceiptRow, ScheduleDto,
    TailActor, ThaiProfileReadRow, ThaiProfileResult, command_key_required, conflict,
    require_company_scope, require_permission, unavailable, valid_command_key,
};
use crate::adapters::native_r3_payroll_deferred::sha256_hex;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type TailReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub type FileReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Retained object-store bytes (`files.get`) for one exported file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TailFile {
    pub body: String,
    pub checksum: Option<String>,
}

/// Object-store port mirroring `StreamedFileContent.get` (files owner).
/// Composition injects the private object-store implementation; `None` is
/// the retained missing-object outcome.
pub trait PayrollFileRead: Send + Sync {
    fn get<'a>(&'a self, key: &'a str) -> FileReadFuture<'a, Option<String>>;
}

/// Owner reader behind the axum router. Composition injects the Pg-backed
/// implementation; the HTTP layer transports only bounded identities. File
/// reads return `Ok(None)` for the retained row-level 404 and fail with the
/// retained 503 when the stored object is missing.
pub trait PayrollTailRead: Send + Sync {
    fn thai_profiles<'a>(
        &'a self,
        company: &'a str,
        engagement: Option<&'a str>,
    ) -> TailReadFuture<'a, Vec<Value>>;

    fn thai_employees<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_charts<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_periods<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_mappings<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_groups<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>>;

    fn posting_accounts<'a>(
        &'a self,
        company: &'a str,
        chart_ids: &'a [String],
    ) -> TailReadFuture<'a, Vec<Value>>;

    fn cost_engagement<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
    ) -> TailReadFuture<'a, bool>;

    fn cost_assignments<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
    ) -> TailReadFuture<'a, Vec<Value>>;

    fn schedule<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
    ) -> TailReadFuture<'a, Option<ScheduleDto>>;

    fn posted_run<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
    ) -> TailReadFuture<'a, Option<PostedRun>>;

    fn liability_credits<'a>(
        &'a self,
        journal: &'a str,
        description: &'a str,
    ) -> TailReadFuture<'a, Vec<(String, i64)>>;

    fn statutory_remitted<'a>(&'a self, run: &'a str, kind: &'a str) -> TailReadFuture<'a, i64>;

    fn review_file<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
        revision: i64,
    ) -> TailReadFuture<'a, Option<TailFile>>;

    fn payment_file<'a>(
        &'a self,
        company: &'a str,
        batch: &'a str,
    ) -> TailReadFuture<'a, Option<TailFile>>;

    /// `people_payroll_rd_payroll_summary_people` over the `scopeRead`
    /// triple (company, kind, id).
    fn summary_people<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> TailReadFuture<'a, i64>;

    /// `people_payroll_rd_payroll_summary_active` over the scope triple.
    fn summary_active<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> TailReadFuture<'a, i64>;

    /// `people_payroll_rd_payroll_summary_contractor` over the scope triple.
    fn summary_contractor<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> TailReadFuture<'a, i64>;

    /// `people_payroll_rd_payroll_runs_open_count` (company only). Called
    /// only when the runs count is visible; otherwise the retained
    /// application substitutes zero without reading.
    fn summary_runs<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, i64>;

    /// `people_payroll_rd_payroll_summary_pending_leave`: scope triple plus
    /// the `canManagePeople ? 1 : 0` flag and the actor user id.
    fn summary_pending_leave<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
        manage: bool,
        user: &'a str,
    ) -> TailReadFuture<'a, i64>;
}

/// Boxed future returned by the Thai profile writer and store.
pub type ThaiWriteFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner write service behind the axum router (one caller transaction per
/// command). Composition binds the Pg-backed implementation per Holding pool.
pub trait ThaiProfileWrite: Send + Sync {
    fn create<'a>(
        &'a self,
        actor: &'a TailActor,
        input: &'a CreateThaiProfileInput,
        key: &'a str,
    ) -> ThaiWriteFuture<'a, serde_json::Value>;

    fn decide<'a>(
        &'a self,
        actor: &'a TailActor,
        profile_id: &'a str,
        input: &'a DecideThaiProfileInput,
        key: &'a str,
    ) -> ThaiWriteFuture<'a, serde_json::Value>;
}

/// `payroll_statutory_profile_insert` binds (collaboration registry order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsertProfile {
    pub id: String,
    pub company_id: String,
    pub engagement_id: String,
    pub tax_year: i64,
    pub effective_from: String,
    pub effective_to: String,
    pub annual_deductions_minor: i64,
    pub scheduled_pays: i64,
    pub social_security_eligible: bool,
    pub exemption_evidence: Option<String>,
    pub opening_through_date: String,
    pub opening_taxable_minor: i64,
    pub opening_irregular_minor: i64,
    pub opening_withheld_minor: i64,
    pub prior_income_complete: bool,
    pub evidence_ref: String,
    pub user_id: String,
    pub now: i64,
}

/// Receipt/audit/outbox finish request (payroll-run ledger shape).
#[derive(Clone, Debug)]
pub struct FinishRequest {
    pub key: String,
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: serde_json::Value,
    pub version: i64,
    pub now: i64,
    pub user_id: String,
    pub assignment_id: String,
    pub authority_json: String,
    pub company_id: String,
}

/// Owner store bound to one caller transaction.
pub trait ThaiProfileWriteStore: Send {
    fn current_receipt<'a>(&'a mut self, key: &'a str) -> ThaiWriteFuture<'a, Option<ReceiptRow>>;

    fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> ThaiWriteFuture<'a, ()>;

    /// `pp_guard_thai_engagement_version` EXISTS condition.
    fn guard_engagement<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        expected_version: i64,
        fail: BusinessError,
    ) -> ThaiWriteFuture<'a, ()>;

    fn insert_profile<'a>(&'a mut self, profile: &'a InsertProfile) -> ThaiWriteFuture<'a, ()>;

    fn read_profile<'a>(
        &'a mut self,
        profile_id: &'a str,
        company_id: &'a str,
    ) -> ThaiWriteFuture<'a, Option<ThaiProfileReadRow>>;

    /// `pp_lock_advisory` on the retained lock key.
    fn lock_profile<'a>(&'a mut self, lock_key: &'a str) -> ThaiWriteFuture<'a, ()>;

    /// `pp_guard_thai_profile_version` EXISTS condition.
    fn guard_profile_version<'a>(
        &'a mut self,
        profile_id: &'a str,
        company_id: &'a str,
        status: &'a str,
        version: i64,
        user_id: &'a str,
        fail: BusinessError,
    ) -> ThaiWriteFuture<'a, ()>;

    /// `pp_guard_thai_profile_overlap` NOT EXISTS condition.
    fn guard_no_overlap<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        tax_year: i64,
        effective_to: &'a str,
        effective_from: &'a str,
        profile_id: &'a str,
        fail: BusinessError,
    ) -> ThaiWriteFuture<'a, ()>;

    /// `payroll_statutory_profile_decide` update (status bound twice).
    fn decide_profile<'a>(
        &'a mut self,
        status: &'a str,
        user_id: &'a str,
        now: i64,
        profile_id: &'a str,
        expected_status: &'a str,
        expected_version: i64,
        fail: BusinessError,
    ) -> ThaiWriteFuture<'a, ()>;

    /// Workflow `decision_evidence` insert (`wf_native_payroll_statutory_decision_effects_17`).
    #[allow(clippy::too_many_arguments)]
    fn insert_decision_evidence<'a>(
        &'a mut self,
        id: &'a str,
        command_id: &'a str,
        profile_id: &'a str,
        action: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        reviewed_version: i64,
        input_digest: &'a str,
        now: i64,
    ) -> ThaiWriteFuture<'a, ()>;
}

/// Retained workflow request hash (`nativePpLedgerCommit`): sha256 over
/// `{actor,assignment,role,authority,company,branch,department,operation,
/// recordId,input}`. The gateway actor carries no authority object, so
/// `authority` is `null` (documented deviation, shared with the
/// country-packs slice). Keys sort in the serde_json map.
pub fn request_hash(actor: &TailActor, operation: &str, record_id: &str, input: &serde_json::Value) -> String {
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

fn canonical(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(canonical).collect())
        }
        serde_json::Value::Object(object) => serde_json::Value::Object(
            object
                .iter()
                .map(|(key, item)| (key.clone(), canonical(item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Retained decision digest: sha256 over `canonical({row, reason})`
/// (`payroll-statutory.ts` decisionEvidence bind).
pub fn evidence_digest(row: &serde_json::Value, reason: &str) -> String {
    let image = canonical(&serde_json::json!({"row": row, "reason": reason}));
    sha256_hex(&image.to_string())
}

fn key_guard(key: &str) -> Result<(), BusinessError> {
    if valid_command_key(key) {
        Ok(())
    } else {
        Err(command_key_required())
    }
}

struct FinishArgs<'a> {
    key: &'a str,
    operation: &'a str,
    record_id: &'a str,
    hash: String,
    result: &'a serde_json::Value,
    version: i64,
    now: i64,
}

fn finish_request(actor: &TailActor, args: FinishArgs<'_>) -> FinishRequest {
    let FinishArgs {
        key,
        operation,
        record_id,
        hash,
        result,
        version,
        now,
    } = args;
    FinishRequest {
        key: key.to_owned(),
        operation: operation.to_owned(),
        record_id: record_id.to_owned(),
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

async fn replay<S: ThaiProfileWriteStore>(
    store: &mut S,
    actor: &TailActor,
    key: &str,
    operation: &str,
    expected_record_id: &str,
    input: &serde_json::Value,
) -> Result<Option<serde_json::Value>, BusinessError> {
    let Some(row) = store.current_receipt(key).await? else {
        return Ok(None);
    };
    // Replay identity is recomputed against the stored record id, as in
    // the retained workflow `replayCommand` fingerprint.
    let hash = request_hash(actor, operation, &row.record_id, input);
    if row.record_id != expected_record_id || hash != row.request_hash {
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

const SCOPE_MESSAGE: &str = "Use a Company Payroll assignment for statutory evidence.";

/// `createThaiPayrollProfile`: authorize `payroll.prepare`, company scope,
/// replay, date/SSO validation, engagement guard, profile insert, finish.
/// The record id is derived from the command key, as retained.
pub async fn create_thai_profile<S: ThaiProfileWriteStore>(
    store: &mut S,
    actor: &TailActor,
    input: &CreateThaiProfileInput,
    key: &str,
    now: i64,
) -> Result<serde_json::Value, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    require_company_scope(actor, SCOPE_MESSAGE)?;
    let operation = "people.thai-profile.create";
    let profile_id = format!("thai-payroll-profile-{key}");
    let input_value = input.input_value();
    if let Some(previous) =
        replay(store, actor, key, operation, &profile_id, &input_value).await?
    {
        return Ok(previous);
    }
    let year = input.tax_year.to_string();
    if input.effective_from > input.effective_to
        || !input.effective_from.starts_with(&year)
        || !input.effective_to.starts_with(&year)
        || input.opening_through_date >= input.effective_from
        || input.opening_irregular_minor > input.opening_taxable_minor
    {
        return Err(BusinessError::invalid(
            "PAYROLL_STATUTORY_DATES_INVALID",
            "Use an evidence interval within one tax year and opening YTD ending before it.",
        ));
    }
    if !input.social_security_eligible && input.social_security_exemption_evidence.is_none() {
        return Err(BusinessError::invalid(
            "SSO_ELIGIBILITY_UNVERIFIED",
            "Record the verified Section 33 exemption evidence.",
        ));
    }
    key_guard(key)?;
    if let Some(existing) = store.read_profile(&profile_id, &actor.company_id).await? {
        let image = &existing.row;
        let exemption_matches = match (
            image.get("social_security_exemption_evidence"),
            &input.social_security_exemption_evidence,
        ) {
            (Some(serde_json::Value::Null), None) => true,
            (Some(serde_json::Value::String(value)), Some(expected)) => value == expected,
            _ => false,
        };
        let matches = existing.engagement_id == input.engagement_id
            && existing.tax_year == input.tax_year
            && existing.effective_from == input.effective_from
            && existing.effective_to == input.effective_to
            && existing.created_by.as_deref() == Some(actor.user_id.as_str())
            && image.get("annual_deductions_minor").and_then(serde_json::Value::as_i64)
                == Some(input.verified_annual_deductions_minor)
            && image.get("scheduled_pays").and_then(serde_json::Value::as_i64)
                == Some(input.scheduled_pays_in_year)
            && image.get("social_security_eligible").and_then(serde_json::Value::as_bool)
                == Some(input.social_security_eligible)
            && exemption_matches
            && image.get("opening_through_date").and_then(serde_json::Value::as_str)
                == Some(input.opening_through_date.as_str())
            && image.get("opening_taxable_minor").and_then(serde_json::Value::as_i64)
                == Some(input.opening_taxable_minor)
            && image.get("opening_irregular_minor").and_then(serde_json::Value::as_i64)
                == Some(input.opening_irregular_minor)
            && image.get("opening_withheld_minor").and_then(serde_json::Value::as_i64)
                == Some(input.opening_withheld_minor)
            && image.get("prior_income_complete").and_then(serde_json::Value::as_bool)
                == Some(input.prior_income_complete)
            && image.get("evidence_ref").and_then(serde_json::Value::as_str)
                == Some(input.evidence_ref.as_str());
        if matches {
            let existing_result = ThaiProfileResult {
                id: profile_id.clone(),
                status: existing.status.clone(),
                version: existing.version,
            };
            return serde_json::to_value(&existing_result).map_err(|_| unavailable());
        }
        return Err(conflict(
            "PAYROLL_PROFILE_ID_CONFLICT",
            "This statutory payroll profile id belongs to a different employee or declaration.",
        ));
    }
    let result = ThaiProfileResult {
        id: profile_id.clone(),
        status: "draft".to_owned(),
        version: 1,
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let hash = request_hash(actor, operation, &profile_id, &input_value);
    store
        .guard_engagement(
            &input.engagement_id,
            &actor.company_id,
            input.expected_engagement_version,
            conflict(
                "PAYROLL_PROFILE_SOURCE_CHANGED",
                "The statutory payroll evidence source changed. Reload before retrying.",
            ),
        )
        .await?;
    store
        .insert_profile(&InsertProfile {
            id: profile_id.clone(),
            company_id: actor.company_id.clone(),
            engagement_id: input.engagement_id.clone(),
            tax_year: input.tax_year,
            effective_from: input.effective_from.clone(),
            effective_to: input.effective_to.clone(),
            annual_deductions_minor: input.verified_annual_deductions_minor,
            scheduled_pays: input.scheduled_pays_in_year,
            social_security_eligible: input.social_security_eligible,
            exemption_evidence: input.social_security_exemption_evidence.clone(),
            opening_through_date: input.opening_through_date.clone(),
            opening_taxable_minor: input.opening_taxable_minor,
            opening_irregular_minor: input.opening_irregular_minor,
            opening_withheld_minor: input.opening_withheld_minor,
            prior_income_complete: input.prior_income_complete,
            evidence_ref: input.evidence_ref.clone(),
            user_id: actor.user_id.clone(),
            now,
        })
        .await?;
    store
        .finish(&finish_request(
            actor,
            FinishArgs {
                key,
                operation,
                record_id: &profile_id,
                hash,
                result: &result_value,
                version: 1,
                now,
            },
        ))
        .await?;
    Ok(result_value)
}

/// `decideThaiPayrollProfile`: authorize `people.compensation.approve`,
/// company scope, replay, read profile (404), version/status (409),
/// self-review (409), advisory lock, version guard, overlap guard on
/// approve, decide update, finish, decision evidence.
#[allow(clippy::too_many_arguments)]
pub async fn decide_thai_profile<S: ThaiProfileWriteStore>(
    store: &mut S,
    actor: &TailActor,
    profile_id: &str,
    input: &DecideThaiProfileInput,
    key: &str,
    evidence_id: &str,
    now: i64,
) -> Result<serde_json::Value, BusinessError> {
    require_permission(actor, "people.compensation.approve")?;
    require_company_scope(actor, SCOPE_MESSAGE)?;
    let operation = format!("people.thai-profile.{}", input.action);
    let input_value = input.input_value();
    if let Some(previous) =
        replay(store, actor, key, &operation, profile_id, &input_value).await?
    {
        return Ok(previous);
    }
    let row = store.read_profile(profile_id, &actor.company_id).await?.ok_or_else(|| {
        BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::NotFound,
            "PAYROLL_PROFILE_NOT_FOUND",
            "Statutory payroll evidence not found.",
        )
    })?;
    let decided_status = if input.action == "approve" {
        "approved"
    } else {
        "superseded"
    };
    if row.status == decided_status
        && row.version == input.expected_version + 1
        && row.created_by.as_deref() != Some(actor.user_id.as_str())
        && row
            .row
            .get("approved_by")
            .and_then(serde_json::Value::as_str)
            == Some(actor.user_id.as_str())
    {
        let existing_result = ThaiProfileResult {
            id: profile_id.to_owned(),
            status: row.status.clone(),
            version: row.version,
        };
        return serde_json::to_value(&existing_result).map_err(|_| unavailable());
    }
    let wanted = if input.action == "approve" { "draft" } else { "approved" };
    if row.version != input.expected_version || row.status != wanted {
        return Err(conflict(
            "PAYROLL_PROFILE_CHANGED",
            "The payroll evidence changed. Reload before deciding.",
        ));
    }
    if actor.same_person(row.created_by.as_deref()) {
        return Err(conflict(
            "SELF_REVIEW_FORBIDDEN",
            "A different person must review statutory payroll evidence.",
        ));
    }
    key_guard(key)?;
    let status = if input.action == "approve" { "approved" } else { "superseded" };
    let changed = conflict(
        "PAYROLL_PROFILE_CHANGED",
        "The payroll evidence changed. Reload before deciding.",
    );
    let result = ThaiProfileResult {
        id: profile_id.to_owned(),
        status: status.to_owned(),
        version: row.version + 1,
    };
    let result_value = serde_json::to_value(&result).map_err(|_| unavailable())?;
    let hash = request_hash(actor, &operation, profile_id, &input_value);
    let digest = evidence_digest(&row.row, &input.reason);
    store
        .lock_profile(&format!(
            "thai-payroll-profile:{}:{}:{}",
            actor.company_id, row.engagement_id, row.tax_year
        ))
        .await?;
    store
        .guard_profile_version(profile_id, &actor.company_id, &row.status, row.version, &actor.user_id, changed.clone())
        .await?;
    if input.action == "approve" {
        store
            .guard_no_overlap(
                &row.engagement_id,
                &actor.company_id,
                row.tax_year,
                &row.effective_to,
                &row.effective_from,
                profile_id,
                changed.clone(),
            )
            .await?;
    }
    store
        .decide_profile(status, &actor.user_id, now, profile_id, &row.status, row.version, changed)
        .await?;
    store
        .finish(&finish_request(
            actor,
            FinishArgs {
                key,
                operation: &operation,
                record_id: profile_id,
                hash,
                result: &result_value,
                version: result.version,
                now,
            },
        ))
        .await?;
    store
        .insert_decision_evidence(
            evidence_id,
            key,
            profile_id,
            &operation,
            &actor.user_id,
            &actor.assignment_id,
            row.version,
            &digest,
            now,
        )
        .await?;
    Ok(result_value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;

    fn actor(permissions: &[&str]) -> TailActor {
        TailActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            role: "payroll".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            branch_id: None,
            department_id: None,
        }
    }

    fn create_input() -> CreateThaiProfileInput {
        CreateThaiProfileInput {
            engagement_id: "eng-1".into(),
            expected_engagement_version: 2,
            tax_year: 2026,
            effective_from: "2026-01-01".into(),
            effective_to: "2026-12-31".into(),
            verified_annual_deductions_minor: 6000000,
            scheduled_pays_in_year: 12,
            social_security_eligible: true,
            social_security_exemption_evidence: None,
            opening_through_date: "2025-12-31".into(),
            opening_taxable_minor: 100,
            opening_irregular_minor: 50,
            opening_withheld_minor: 10,
            prior_income_complete: true,
            evidence_ref: "form-2026-evidence".into(),
        }
    }

    fn profile_row(status: &str, created_by: &str) -> ThaiProfileReadRow {
        ThaiProfileReadRow {
            engagement_id: "eng-1".into(),
            tax_year: 2026,
            effective_from: "2026-01-01".into(),
            effective_to: "2026-12-31".into(),
            status: status.into(),
            created_by: Some(created_by.into()),
            version: 1,
            row: json!({"id":"profile-1","status":status,"version":1}),
        }
    }

    #[derive(Default)]
    struct FakeStore {
        current: Option<ReceiptRow>,
        profile: Option<ThaiProfileReadRow>,
        guard_fails: bool,
        calls: Vec<String>,
        inserted: Option<InsertProfile>,
        decided: Option<(String, String, i64, String)>,
        evidence: Option<(String, String, String, String, String, String, i64, String, i64)>,
        finished: Option<FinishRequest>,
    }

    impl ThaiProfileWriteStore for FakeStore {
        fn current_receipt<'a>(&'a mut self, _key: &'a str) -> ThaiWriteFuture<'a, Option<ReceiptRow>> {
            self.calls.push("current".into());
            let current = self.current.clone();
            Box::pin(async move { Ok(current) })
        }

        fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> ThaiWriteFuture<'a, ()> {
            self.calls.push("finish".into());
            self.finished = Some(request.clone());
            Box::pin(async move { Ok(()) })
        }

        fn guard_engagement<'a>(
            &'a mut self,
            _e: &'a str,
            _c: &'a str,
            _v: i64,
            fail: BusinessError,
        ) -> ThaiWriteFuture<'a, ()> {
            self.calls.push("guard_engagement".into());
            let fails = self.guard_fails;
            Box::pin(async move {
                if fails { Err(fail) } else { Ok(()) }
            })
        }

        fn insert_profile<'a>(&'a mut self, profile: &'a InsertProfile) -> ThaiWriteFuture<'a, ()> {
            self.calls.push("insert".into());
            self.inserted = Some(profile.clone());
            Box::pin(async move { Ok(()) })
        }

        fn read_profile<'a>(
            &'a mut self,
            _id: &'a str,
            _c: &'a str,
        ) -> ThaiWriteFuture<'a, Option<ThaiProfileReadRow>> {
            self.calls.push("read".into());
            let profile = self.profile.clone();
            Box::pin(async move { Ok(profile) })
        }

        fn lock_profile<'a>(&'a mut self, _key: &'a str) -> ThaiWriteFuture<'a, ()> {
            self.calls.push("lock".into());
            Box::pin(async move { Ok(()) })
        }

        fn guard_profile_version<'a>(
            &'a mut self,
            _id: &'a str,
            _c: &'a str,
            _s: &'a str,
            _v: i64,
            _u: &'a str,
            fail: BusinessError,
        ) -> ThaiWriteFuture<'a, ()> {
            self.calls.push("guard_version".into());
            let fails = self.guard_fails;
            Box::pin(async move {
                if fails { Err(fail) } else { Ok(()) }
            })
        }

        fn guard_no_overlap<'a>(
            &'a mut self,
            _e: &'a str,
            _c: &'a str,
            _y: i64,
            _t: &'a str,
            _f: &'a str,
            _p: &'a str,
            fail: BusinessError,
        ) -> ThaiWriteFuture<'a, ()> {
            self.calls.push("guard_overlap".into());
            let fails = self.guard_fails;
            Box::pin(async move {
                if fails { Err(fail) } else { Ok(()) }
            })
        }

        fn decide_profile<'a>(
            &'a mut self,
            status: &'a str,
            user_id: &'a str,
            now: i64,
            profile_id: &'a str,
            _expected_status: &'a str,
            _expected_version: i64,
            _fail: BusinessError,
        ) -> ThaiWriteFuture<'a, ()> {
            self.calls.push("decide".into());
            self.decided = Some((status.into(), user_id.into(), now, profile_id.into()));
            Box::pin(async move { Ok(()) })
        }

        #[allow(clippy::too_many_arguments)]
        fn insert_decision_evidence<'a>(
            &'a mut self,
            id: &'a str,
            command_id: &'a str,
            profile_id: &'a str,
            action: &'a str,
            user_id: &'a str,
            assignment_id: &'a str,
            reviewed_version: i64,
            input_digest: &'a str,
            now: i64,
        ) -> ThaiWriteFuture<'a, ()> {
            self.calls.push("evidence".into());
            self.evidence = Some((
                id.into(),
                command_id.into(),
                profile_id.into(),
                action.into(),
                user_id.into(),
                assignment_id.into(),
                reviewed_version,
                input_digest.into(),
                now,
            ));
            Box::pin(async move { Ok(()) })
        }
    }

    #[tokio::test]
    async fn create_guards_inserts_and_finishes() {
        let who = actor(&["payroll.prepare"]);
        let input = create_input();
        let mut store = FakeStore::default();
        let result = create_thai_profile(&mut store, &who, &input, "command-key-1", 42)
            .await
            .unwrap();
        assert_eq!(result["id"], json!("thai-payroll-profile-command-key-1"));
        assert_eq!(result["status"], json!("draft"));
        assert_eq!(result["version"], json!(1));
        assert_eq!(store.calls, vec!["current", "read", "guard_engagement", "insert", "finish"]);
        assert_eq!(store.inserted.as_ref().unwrap().annual_deductions_minor, 6000000);
        assert_eq!(store.finished.as_ref().unwrap().operation, "people.thai-profile.create");
    }

    #[tokio::test]
    async fn create_replay_and_business_gates() {
        let who = actor(&["payroll.prepare"]);
        let input = create_input();
        let record_id = "thai-payroll-profile-command-key-1";
        let hash = request_hash(&who, "people.thai-profile.create", record_id, &input.input_value());
        let mut store = FakeStore {
            current: Some(ReceiptRow {
                record_id: record_id.into(),
                request_hash: hash,
                result_json: Some(r#"{"id":"thai-payroll-profile-command-key-1","status":"draft","version":1}"#.into()),
            }),
            ..Default::default()
        };
        let prior = create_thai_profile(&mut store, &who, &input, "command-key-1", 42)
            .await
            .unwrap();
        assert_eq!(prior["status"], json!("draft"));
        assert_eq!(store.calls, vec!["current"]);

        let mut store = FakeStore {
            current: Some(ReceiptRow {
                record_id: record_id.into(),
                request_hash: "00".repeat(32),
                result_json: Some("{}".into()),
            }),
            ..Default::default()
        };
        let err = create_thai_profile(&mut store, &who, &input, "command-key-1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");

        let mut bad_dates = create_input();
        bad_dates.opening_through_date = "2026-01-01".into();
        let mut store = FakeStore::default();
        let err = create_thai_profile(&mut store, &who, &bad_dates, "command-key-1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PAYROLL_STATUTORY_DATES_INVALID");
        assert_eq!(err.kind, FailureKind::InvalidInput);

        let mut no_sso = create_input();
        no_sso.social_security_eligible = false;
        let mut store = FakeStore::default();
        let err = create_thai_profile(&mut store, &who, &no_sso, "command-key-1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "SSO_ELIGIBILITY_UNVERIFIED");

        let mut store = FakeStore { guard_fails: true, ..Default::default() };
        let err = create_thai_profile(&mut store, &who, &input, "command-key-1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PAYROLL_PROFILE_SOURCE_CHANGED");

        let stranger = actor(&[]);
        let mut store = FakeStore::default();
        let err = create_thai_profile(&mut store, &stranger, &input, "command-key-1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PERMISSION_REQUIRED");

        let mut scoped = actor(&["payroll.prepare"]);
        scoped.branch_id = Some("branch-1".into());
        let mut store = FakeStore::default();
        let err = create_thai_profile(&mut store, &scoped, &input, "command-key-1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "COMPANY_PAYROLL_SCOPE_REQUIRED");
    }

    fn matching_profile_row() -> ThaiProfileReadRow {
        ThaiProfileReadRow {
            engagement_id: "eng-1".into(),
            tax_year: 2026,
            effective_from: "2026-01-01".into(),
            effective_to: "2026-12-31".into(),
            status: "draft".into(),
            created_by: Some("user-1".into()),
            version: 1,
            row: json!({
                "annual_deductions_minor": 6000000,
                "scheduled_pays": 12,
                "social_security_eligible": true,
                "social_security_exemption_evidence": null,
                "opening_through_date": "2025-12-31",
                "opening_taxable_minor": 100,
                "opening_irregular_minor": 50,
                "opening_withheld_minor": 10,
                "prior_income_complete": true,
                "evidence_ref": "form-2026-evidence"
            }),
        }
    }

    #[tokio::test]
    async fn create_returns_existing_profile_when_receipt_missing() {
        let who = actor(&["payroll.prepare"]);
        let input = create_input();
        let mut store = FakeStore {
            profile: Some(matching_profile_row()),
            ..Default::default()
        };
        let result = create_thai_profile(&mut store, &who, &input, "command-key-1", 42)
            .await
            .unwrap();
        assert_eq!(result["id"], json!("thai-payroll-profile-command-key-1"));
        assert_eq!(result["status"], json!("draft"));
        assert_eq!(result["version"], json!(1));
        assert_eq!(store.calls, vec!["current", "read"]);
        assert!(store.inserted.is_none());
        assert!(store.finished.is_none());
    }

    #[tokio::test]
    async fn create_rejects_existing_profile_with_different_declaration() {
        let who = actor(&["payroll.prepare"]);
        let input = create_input();
        let mut conflicting = matching_profile_row();
        conflicting.engagement_id = "eng-other".into();
        let mut store = FakeStore {
            profile: Some(conflicting),
            ..Default::default()
        };
        let err = create_thai_profile(&mut store, &who, &input, "command-key-1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PAYROLL_PROFILE_ID_CONFLICT");
        assert_eq!(store.calls, vec!["current", "read"]);
        assert!(store.inserted.is_none());
        assert!(store.finished.is_none());
    }

    #[tokio::test]
    async fn decide_returns_existing_decision_when_receipt_missing() {
        let who = actor(&["people.compensation.approve"]);
        let input = DecideThaiProfileInput {
            expected_version: 1,
            action: "approve".into(),
            reason: "reviewed evidence".into(),
        };
        let mut decided = profile_row("approved", "user-2");
        decided.version = 2;
        decided.row = json!({
            "id": "thai-payroll-profile-command-key-1",
            "status": "approved",
            "version": 2,
            "approved_by": "user-1"
        });
        let mut store = FakeStore {
            profile: Some(decided),
            ..Default::default()
        };
        let result = decide_thai_profile(&mut store, &who, "profile-1", &input, "command-key-1", "evidence-1", 42)
            .await
            .unwrap();
        assert_eq!(result["status"], json!("approved"));
        assert_eq!(result["version"], json!(2));
        assert_eq!(store.calls, vec!["current", "read"]);
        assert!(store.finished.is_none());
        assert!(store.evidence.is_none());
    }

    #[tokio::test]
    async fn decide_rejects_existing_decision_by_other_reviewer() {
        let who = actor(&["people.compensation.approve"]);
        let input = DecideThaiProfileInput {
            expected_version: 1,
            action: "approve".into(),
            reason: "reviewed evidence".into(),
        };
        let mut decided = profile_row("approved", "user-2");
        decided.version = 2;
        decided.row = json!({
            "id": "thai-payroll-profile-command-key-1",
            "status": "approved",
            "version": 2,
            "approved_by": "user-9"
        });
        let mut store = FakeStore {
            profile: Some(decided),
            ..Default::default()
        };
        let err = decide_thai_profile(&mut store, &who, "profile-1", &input, "command-key-1", "evidence-1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PAYROLL_PROFILE_CHANGED");
        assert_eq!(store.calls, vec!["current", "read"]);
        assert!(store.finished.is_none());
        assert!(store.evidence.is_none());
    }

    #[tokio::test]
    async fn decide_approves_with_lock_guards_and_evidence() {
        let who = actor(&["people.compensation.approve"]);
        let input = DecideThaiProfileInput {
            expected_version: 1,
            action: "approve".into(),
            reason: "reviewed evidence".into(),
        };
        let mut store = FakeStore {
            profile: Some(profile_row("draft", "user-2")),
            ..Default::default()
        };
        let result = decide_thai_profile(&mut store, &who, "profile-1", &input, "command-key-1", "evidence-1", 42)
            .await
            .unwrap();
        assert_eq!(result["status"], json!("approved"));
        assert_eq!(result["version"], json!(2));
        assert_eq!(
            store.calls,
            vec!["current", "read", "lock", "guard_version", "guard_overlap", "decide", "finish", "evidence"]
        );
        let evidence = store.evidence.as_ref().unwrap();
        assert_eq!(evidence.3, "people.thai-profile.approve");
        assert_eq!(evidence.6, 1);
        assert_eq!(evidence.7.len(), 64);
    }

    #[tokio::test]
    async fn decide_gates() {
        let who = actor(&["people.compensation.approve"]);
        let approve = DecideThaiProfileInput {
            expected_version: 1,
            action: "approve".into(),
            reason: "reviewed evidence".into(),
        };
        let mut store = FakeStore::default();
        let err = decide_thai_profile(&mut store, &who, "profile-1", &approve, "command-key-1", "e1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PAYROLL_PROFILE_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);

        let mut store = FakeStore {
            profile: Some(profile_row("approved", "user-2")),
            ..Default::default()
        };
        let err = decide_thai_profile(&mut store, &who, "profile-1", &approve, "command-key-1", "e1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PAYROLL_PROFILE_CHANGED");

        let mut store = FakeStore {
            profile: Some(profile_row("draft", "user-1")),
            ..Default::default()
        };
        let err = decide_thai_profile(&mut store, &who, "profile-1", &approve, "command-key-1", "e1", 42)
            .await
            .unwrap_err();
        assert_eq!(err.code, "SELF_REVIEW_FORBIDDEN");

        let supersede = DecideThaiProfileInput {
            action: "supersede".into(),
            ..approve.clone()
        };
        let mut store = FakeStore {
            profile: Some(profile_row("approved", "user-2")),
            ..Default::default()
        };
        let result = decide_thai_profile(&mut store, &who, "profile-1", &supersede, "command-key-1", "e1", 42)
            .await
            .unwrap();
        assert_eq!(result["status"], json!("superseded"));
        assert!(!store.calls.iter().any(|call| call == "guard_overlap"));
    }
}
