//! Ports and orchestration for the time-entry writes
//! (`createTimeEntry`, `updateTimeEntry`, `rejectTimeEntry`,
//! `approveTimeEntry`). Owner Pg reads and one-transaction staged
//! commits live in `postgres`; the files attachment binding
//! (`prepareAttachmentBinding`, files-owned) stays a composition
//! port. The retained people-purchase boundary
//! (`withPeoplePurchasedCommand`) remains composition-owned — see
//! the lane report. This slice fails closed without an attachment
//! port when correction proof is bound and never falls back to TS.

use super::domain::{
    AttachmentBinding, CreateInput, EngagementRow, EntryRow, OP_CREATE, OP_UPDATE, ReviewInput,
    TimeActor, TimeResult, UpdateInput, can_manage_people, create_input_json, evaluate_hours,
    evaluate_window, invalid, request_hash, require_time_manage, review_input_json, sha256_hex,
    unavailable, update_input_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin, sync::Arc};

pub type TimeFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool (people-payroll read plans).
pub trait TimeReads: Send + Sync {
    fn engagement_scoped<'a>(
        &'a self,
        actor: &'a TimeActor,
        engagement_id: &'a str,
    ) -> TimeFuture<'a, Option<EngagementRow>>;
    fn entry_scoped<'a>(
        &'a self,
        actor: &'a TimeActor,
        entry_id: &'a str,
    ) -> TimeFuture<'a, Option<EntryRow>>;
}

/// Files attachment-binding port (`prepareAttachmentBinding`):
/// validates the sets and stages its guards/steps for the update
/// transaction. Only consulted when `attachmentSetIds` is non-empty.
pub trait AttachmentPort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        actor: &'a TimeActor,
        attachment_set_ids: &'a [String],
        entry_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> TimeFuture<'a, AttachmentBinding>;
}

/// Fail-closed attachment port for compositions that do not bind
/// the files owner yet: correction-proof updates answer 503
/// instead of silently dropping the binding.
pub struct FailClosedAttachments;

impl AttachmentPort for FailClosedAttachments {
    fn prepare<'a>(
        &'a self,
        _actor: &'a TimeActor,
        _ids: &'a [String],
        _entry_id: &'a str,
        _expected: i64,
        _key: &'a str,
    ) -> TimeFuture<'a, AttachmentBinding> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TIME_ATTACHMENT_BINDING_UNAVAILABLE",
                "The native time-entry correction-proof binding is unavailable.",
            ))
        })
    }
}

/// Replay reads + one-transaction staged commits (active-engagement
/// guard + insert; editable-time guard + update; reviewable-time
/// guard + reject/approve with decision-evidence facts), each
/// closing with the workflow ledger. Implemented by
/// `postgres::PgTimeEntries`.
pub trait TimeUnit: Send + Sync {
    fn replay_create<'a>(&'a self, key: &'a str, hash: &str) -> TimeFuture<'a, Option<TimeResult>>;
    fn replay_update<'a>(&'a self, key: &'a str, hash: &str) -> TimeFuture<'a, Option<TimeResult>>;
    fn commit_create<'a>(
        &'a self,
        actor: &'a TimeActor,
        input: &'a CreateInput,
        engagement: &'a EngagementRow,
        key: &'a str,
        now_ms: i64,
    ) -> TimeFuture<'a, TimeResult>;
    fn commit_update<'a>(
        &'a self,
        actor: &'a TimeActor,
        entry_id: &'a str,
        input: &'a UpdateInput,
        binding: &'a AttachmentBinding,
        key: &'a str,
        now_ms: i64,
    ) -> TimeFuture<'a, TimeResult>;
    fn commit_reject<'a>(
        &'a self,
        actor: &'a TimeActor,
        entry_id: &'a str,
        input: &'a ReviewInput,
        key: &'a str,
        now_ms: i64,
    ) -> TimeFuture<'a, TimeResult>;
    fn commit_approve<'a>(
        &'a self,
        actor: &'a TimeActor,
        entry_id: &'a str,
        expected_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> TimeFuture<'a, TimeResult>;
}

pub struct TimePorts {
    pub reads: Arc<dyn TimeReads>,
    pub attachments: Arc<dyn AttachmentPort>,
    pub unit: Arc<dyn TimeUnit>,
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

/// Retained order: replay, engagement read, owner/manage check,
/// hours + window gates, staged commit.
pub async fn create_entry(
    ports: &TimePorts,
    actor: &TimeActor,
    input: &CreateInput,
    key: &str,
    now_ms: i64,
) -> Result<TimeResult, BusinessError> {
    let id = format!("time-{key}");
    let hash = request_hash(actor, OP_CREATE, &id, &create_input_json(input));
    if let Some(prior) = ports.unit.replay_create(key, &hash).await? {
        return Ok(prior);
    }
    let engagement = ports
        .reads
        .engagement_scoped(actor, &input.engagement_id)
        .await?
        .ok_or_else(|| {
            not_found(
                "ENGAGEMENT_NOT_FOUND",
                "Active employee placement not found in your scope.",
            )
        })?;
    if engagement.user_id.as_deref() != Some(actor.user_id.as_str()) && !can_manage_people(actor) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "TIME_OWNER_REQUIRED",
            "Submit time for your own employee record.",
        ));
    }
    evaluate_hours(input.regular_hours, input.overtime_hours)?;
    evaluate_window(
        &input.work_date,
        &engagement.start_date,
        engagement.end_date.as_deref(),
    )?;
    ports
        .unit
        .commit_create(actor, input, &engagement, key, now_ms)
        .await
}

/// Retained order: replay, entry read, correction-evidence state,
/// hours + window gates, attachment binding, staged commit.
pub async fn update_entry(
    ports: &TimePorts,
    actor: &TimeActor,
    entry_id: &str,
    input: &UpdateInput,
    key: &str,
    now_ms: i64,
) -> Result<TimeResult, BusinessError> {
    let hash = request_hash(actor, OP_UPDATE, entry_id, &update_input_json(input));
    if let Some(prior) = ports.unit.replay_update(key, &hash).await? {
        return Ok(prior);
    }
    let entry = ports
        .reads
        .entry_scoped(actor, entry_id)
        .await?
        .ok_or_else(|| {
            not_found(
                "TIME_ENTRY_NOT_FOUND",
                "Time entry not found in your editable records.",
            )
        })?;
    if !input.attachment_set_ids.is_empty() && entry.status != "rejected" {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TIME_CORRECTION_EVIDENCE_STATE",
            "Correction proof can be bound only while resubmitting a returned time entry.",
        ));
    }
    evaluate_hours(input.regular_hours, input.overtime_hours)?;
    evaluate_window(
        &input.work_date,
        &entry.start_date,
        entry.end_date.as_deref(),
    )?;
    let binding = if input.attachment_set_ids.is_empty() {
        AttachmentBinding::default()
    } else {
        ports
            .attachments
            .prepare(
                actor,
                &input.attachment_set_ids,
                entry_id,
                input.expected_version,
                key,
            )
            .await?
    };
    ports
        .unit
        .commit_update(actor, entry_id, input, &binding, key, now_ms)
        .await
}

/// Retained order: `authorize(people.time.manage)`, staged commit
/// (no pre-read; the reviewable guard replays inside the unit).
pub async fn reject_entry(
    ports: &TimePorts,
    actor: &TimeActor,
    entry_id: &str,
    input: &ReviewInput,
    key: &str,
    now_ms: i64,
) -> Result<TimeResult, BusinessError> {
    require_time_manage(actor)?;
    ports
        .unit
        .commit_reject(actor, entry_id, input, key, now_ms)
        .await
}

/// Retained order: `authorize(people.time.manage)`, staged commit.
pub async fn approve_entry(
    ports: &TimePorts,
    actor: &TimeActor,
    entry_id: &str,
    expected_version: i64,
    key: &str,
    now_ms: i64,
) -> Result<TimeResult, BusinessError> {
    require_time_manage(actor)?;
    ports
        .unit
        .commit_approve(actor, entry_id, expected_version, key, now_ms)
        .await
}

/// Retained reject evidence digest: sha256 of the JSON review input.
pub fn reject_digest(input: &ReviewInput) -> String {
    sha256_hex(&review_input_json(input))
}

/// Retained command-key shape failure surface (unit-level gate).
pub fn key_invalid() -> BusinessError {
    invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}
