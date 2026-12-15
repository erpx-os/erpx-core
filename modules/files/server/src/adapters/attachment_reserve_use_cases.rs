//! Application for the generic native attachment file reservation.
//!
//! Mirrors retained TS `reserveAttachmentFile`
//! (`application/attachments/service.ts`) decision for decision: V2 gate,
//! scanner/preview readiness, storage-reconciliation freeze, set load,
//! generic-target and legacy-writer gates, the recorded-reservation replay
//! (read authorization first, then the `attachment-reserve:{company}`
//! advisory lock with the locked recheck), write authorization with the
//! exact target version, media and metadata assertions, the supersedes
//! prior check, then — inside the same lock, with the Leave row lock for
//! `leave_request` targets — the locked replay, capacity and storage
//! quota checks before the draft link, upload intent and `file.reserved`
//! event inserts. The use case opens no transaction; the composition
//! caller runs it on its serializable unit exactly as the TS adapter ran
//! the application inside the native transaction. `C` is a `PgConnection`
//! in production; tests use `()`.
use crate::adapters::attachment_create_set_use_cases::AttachmentIntakeReadiness;
use crate::domain::attachment_create_set::stable_id;
use crate::domain::attachment_features::{ATTACHMENT_RESERVATION_MS, require_attachments_v2};
use crate::domain::attachment_link::assert_attachment_media;
use crate::domain::attachment_policy::attachment_policy;
use crate::domain::attachment_read::{
    AttachmentReader, AttachmentTarget, AttachmentTargetScope, js_trim,
};
use crate::domain::attachment_reserve::{
    RecordedReservationRow, ReserveFileInput, ReserveFileResult, ReserveTargetSetRow,
    assert_reserve_metadata, matches_recorded, reserve_link_id, reserved_event_json,
};
use crate::domain::finance_operations_policy::assert_sanitized_evidence_metadata;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub type Error = PgTransactionError<BusinessError>;

/// Composition-supplied feature verdicts for this request (retained env
/// rules): V2 enabled and the storage-reconciliation upload freeze.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AttachmentReserveEnvironment {
    pub v2_enabled: bool,
    pub uploads_frozen: bool,
}

/// Exact `SR_004` insert binds for one reserved draft link.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsertDraftLinkFacts<'a> {
    pub id: &'a str,
    pub set_id: &'a str,
    pub caption: Option<&'a str>,
    pub supersedes_link_id: Option<&'a str>,
    pub user_id: &'a str,
    pub now: i64,
    pub expires_at: i64,
}

/// Exact `SR_005` insert binds for one pending upload intent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsertUploadIntentFacts<'a> {
    pub token: &'a str,
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub purpose_key: &'a str,
    pub filename: &'a str,
    pub media_type: &'a str,
    pub bytes: i64,
    pub object_key: &'a str,
    pub user_id: &'a str,
    pub reserve_expires: i64,
    pub now: i64,
    pub expected_target_version: i64,
    pub set_id: &'a str,
    pub link_id: &'a str,
    pub company_id: &'a str,
}

/// Exact `SR_007` insert binds for the `file.reserved` event. The adapter
/// mints the `attachment-event-` id, as retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsertReservedEventFacts<'a> {
    pub company_id: &'a str,
    pub link_id: &'a str,
    pub set_id: &'a str,
    pub user_id: &'a str,
    pub details_json: &'a str,
    pub now: i64,
}

/// Composition-owned ports for the reservation. Files-owned ledger SQL is
/// implemented by `PostgresAttachmentReserve`; owning-record authority,
/// intake readiness and the Leave row lock stay composition ports because
/// their SQL and grants belong to those owners.
pub trait AttachmentReservePorts<C>: Send + Sync {
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut C,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError>;

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut C,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError>;

    /// TS `lockLeaveAttachmentMutation`, called only for `leave_request`
    /// targets and only inside the advisory lock. The default stays
    /// fail-closed: composition has not bound the people-payroll lock port.
    fn lock_leave_mutation<'a>(
        &'a self,
        _c: &'a mut C,
        _reader: &'a AttachmentReader,
        _target: &'a AttachmentTarget<'a>,
        _expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
        Box::pin(async {
            Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Unavailable,
                "LEAVE_ATTACHMENT_ADAPTER_UNAVAILABLE",
                "Leave evidence access is not ready.",
            )))
        })
    }

    /// Retained scanner + preview readiness for the effective V2 flag.
    fn intake_readiness<'a>(
        &'a self,
        c: &'a mut C,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError>;

    fn advisory_lock<'a>(
        &'a self,
        c: &'a mut C,
        key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    /// TS `legacyWriterGuard("set", id)`.
    fn legacy_writer_guard<'a>(
        &'a self,
        c: &'a mut C,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn read_set_by_id<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<ReserveTargetSetRow>, BusinessError>;

    /// `RD_FILES_UPLOAD_INTENT_LINK` by stable token.
    fn read_recorded<'a>(
        &'a self,
        c: &'a mut C,
        token: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> PgWorkFuture<'a, Option<RecordedReservationRow>, BusinessError>;

    /// `RD_FILES_SUPERSEDES_LINK`: a bound link on the same record and
    /// purpose exists.
    fn supersedes_prior_exists<'a>(
        &'a self,
        c: &'a mut C,
        supersedes_link_id: &'a str,
        company_id: &'a str,
        target_type: &'a str,
        target_id: &'a str,
        purpose_key: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;

    /// `RD_FILES_DRAFT_LINK_COUNT` for the set.
    fn draft_link_count<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, i64, BusinessError>;

    /// `RD_FILES_USED_STORAGE`: reserved/stored ledger bytes.
    fn used_storage<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, i64, BusinessError>;

    /// `RD_FILES_PENDING_STORAGE`: unexpired pending intent bytes.
    fn pending_storage<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, i64, BusinessError>;

    /// Beta-policy storage ceiling; `None` keeps the retained
    /// `MAX_SAFE_INTEGER` default.
    fn storage_limit<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<i64>, BusinessError>;

    fn insert_draft_link<'a>(
        &'a self,
        c: &'a mut C,
        facts: &'a InsertDraftLinkFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn insert_upload_intent<'a>(
        &'a self,
        c: &'a mut C,
        facts: &'a InsertUploadIntentFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    /// `SR_006`: point the draft link at its upload intent.
    fn bind_link_intent<'a>(
        &'a self,
        c: &'a mut C,
        token: &'a str,
        link_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn insert_reserved_event<'a>(
        &'a self,
        c: &'a mut C,
        facts: &'a InsertReservedEventFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn set_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SET_NOT_FOUND",
        "Attachment set not found.",
    )
    .into()
}
fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key was already used for another file reservation.",
    )
    .into()
}
fn set_locked() -> Error {
    conflict(
        "ATTACHMENT_SET_LOCKED",
        "This file set is already bound or closed.",
    )
    .into()
}

fn target_of(row: &ReserveTargetSetRow) -> AttachmentTarget<'_> {
    AttachmentTarget {
        target_type: &row.target_type,
        target_id: &row.target_id,
        purpose_key: &row.purpose_key,
        component_kind: &row.component_kind,
    }
}

fn result(
    upload_url_prefix: &str,
    token: &str,
    attachment_link_id: &str,
    expires_at: i64,
) -> ReserveFileResult {
    ReserveFileResult {
        upload_intent_id: token.to_owned(),
        attachment_link_id: attachment_link_id.to_owned(),
        upload_url: format!("{upload_url_prefix}/{token}/content"),
        expires_at,
    }
}

/// Reserve one file slot in a draft set, mirroring TS
/// `reserveAttachmentFile` exactly, including gate order.
/// `holding_id` scopes the quarantine object key; `upload_url_prefix` is
/// the composition workspace-scoped uploads base the retained `uploadUrl`
/// port appends `/{token}/content` to.
#[allow(clippy::too_many_arguments)]
pub async fn reserve_attachment_file<C, P>(
    c: &mut C,
    ports: &P,
    reader: &AttachmentReader,
    holding_id: &str,
    set_id: &str,
    input: &ReserveFileInput,
    idempotency_key: &str,
    upload_url_prefix: &str,
    environment: &AttachmentReserveEnvironment,
    now: i64,
) -> Result<ReserveFileResult, Error>
where
    P: AttachmentReservePorts<C>,
{
    require_attachments_v2(&|name| {
        if name == "ERPX_ATTACHMENTS_V2" && environment.v2_enabled {
            Some("true".to_owned())
        } else {
            None
        }
    })?;
    let readiness = ports.intake_readiness(c, environment.v2_enabled).await?;
    if !readiness.ready || !readiness.enabled || !readiness.preview_ready {
        return Err(unavailable(
            "ATTACHMENT_SCANNER_UNAVAILABLE",
            "File intake is unavailable until the malware scanner and current signatures are ready.",
        )
        .into());
    }
    if environment.uploads_frozen {
        return Err(unavailable(
            "ATTACHMENT_UPLOAD_FREEZE",
            "File intake is briefly paused for storage reconciliation.",
        )
        .into());
    }
    let company = reader.company_id().as_str();
    let user = reader.user_id();
    let set = ports
        .read_set_by_id(c, company, set_id)
        .await?
        .ok_or_else(set_not_found)?;
    if set.target_type == "project" {
        return Err(unavailable(
            "NATIVE_PROJECT_FILES_REQUIRED",
            "Project files are served by the native project file service.",
        )
        .into());
    }
    ports.legacy_writer_guard(c, set_id).await?;
    let policy = attachment_policy(&set.target_type, &set.purpose_key, &set.component_kind)?;
    let token = stable_id("attachment-upload", company, user, idempotency_key);
    let filename = js_trim(&input.filename).to_owned();
    let caption = input
        .caption
        .as_deref()
        .map(js_trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let lock_key = format!("attachment-reserve:{company}");

    if ports
        .read_recorded(c, &token, company, user)
        .await?
        .is_some()
    {
        let target = target_of(&set);
        let read_scope = ports.authorize_read(c, reader, &target).await?;
        if &read_scope.company_id != reader.company_id() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ATTACHMENT_CROSS_COMPANY",
                "Files cannot cross Companies.",
            )
            .into());
        }
        ports.advisory_lock(c, &lock_key).await?;
        ports.legacy_writer_guard(c, set_id).await?;
        let current = ports
            .read_set_by_id(c, company, set_id)
            .await?
            .ok_or_else(set_not_found)?;
        let current_target = target_of(&current);
        ports.authorize_read(c, reader, &current_target).await?;
        let replay = ports
            .read_recorded(c, &token, company, user)
            .await?
            .ok_or_else(|| {
                conflict(
                    "ATTACHMENT_RESERVATION_CHANGED",
                    "The original file reservation is no longer available. Refresh before retrying.",
                )
            })?;
        if !matches_recorded(
            &replay,
            set_id,
            &filename,
            &input.media_type,
            input.bytes,
            caption.as_deref(),
            input.supersedes_link_id.as_deref(),
        ) {
            return Err(idempotency_conflict());
        }
        return Ok(result(
            upload_url_prefix,
            &token,
            &replay.attachment_link_id,
            replay.expires_at,
        ));
    }

    let target = target_of(&set);
    let scope = ports.authorize_write(c, reader, &target).await?;
    if set.state != "draft" {
        return Err(set_locked());
    }
    if scope.version != set.expected_target_version {
        return Err(conflict(
            "ATTACHMENT_TARGET_CHANGED",
            "The record changed. Create a new file set for its current version.",
        )
        .into());
    }
    assert_attachment_media(policy, &input.media_type, input.bytes)?;
    assert_reserve_metadata(&filename, caption.as_deref())?;
    assert_sanitized_evidence_metadata(&set.target_type, &filename, caption.as_deref())?;
    if let Some(supersedes) = input.supersedes_link_id.as_deref() {
        if !ports
            .supersedes_prior_exists(
                c,
                supersedes,
                company,
                &set.target_type,
                &set.target_id,
                &set.purpose_key,
            )
            .await?
        {
            return Err(BusinessError::invalid(
                "ATTACHMENT_SUPERSEDES_INVALID",
                "A correction may supersede only bound evidence on the same record and purpose.",
            )
            .into());
        }
    }

    ports.advisory_lock(c, &lock_key).await?;
    ports.legacy_writer_guard(c, set_id).await?;
    let mut current = set;
    if current.target_type == "leave_request" {
        // Read once to resolve the target, then again after the Leave row
        // lock: an approval that won the lock may have bound this set.
        current = ports
            .read_set_by_id(c, company, set_id)
            .await?
            .ok_or_else(set_not_found)?;
        let leave_target = target_of(&current);
        ports
            .lock_leave_mutation(c, reader, &leave_target, current.expected_target_version)
            .await?;
        current = ports
            .read_set_by_id(c, company, set_id)
            .await?
            .ok_or_else(set_not_found)?;
        if current.state != "draft" {
            return Err(set_locked());
        }
    }
    if let Some(replay) = ports.read_recorded(c, &token, company, user).await? {
        if !matches_recorded(
            &replay,
            set_id,
            &filename,
            &input.media_type,
            input.bytes,
            caption.as_deref(),
            input.supersedes_link_id.as_deref(),
        ) {
            return Err(idempotency_conflict());
        }
        return Ok(result(
            upload_url_prefix,
            &token,
            &replay.attachment_link_id,
            replay.expires_at,
        ));
    }
    let count = ports.draft_link_count(c, company, set_id).await?;
    if count >= current.max_files {
        return Err(
            BusinessError::invalid("ATTACHMENT_LIMIT", "The target file set is full.").into(),
        );
    }
    let used = ports.used_storage(c, company).await?;
    let pending = ports.pending_storage(c, company, now).await?;
    // Retained default ceiling: `Number.MAX_SAFE_INTEGER`.
    let limit = ports
        .storage_limit(c, company)
        .await?
        .unwrap_or(9_007_199_254_740_991);
    let over = used
        .checked_add(pending)
        .and_then(|value| value.checked_add(input.bytes))
        .is_none_or(|value| value > limit);
    if over {
        return Err(
            BusinessError::invalid("STORAGE_QUOTA", "Company file storage is full.").into(),
        );
    }
    let reserve_expires = now + ATTACHMENT_RESERVATION_MS;
    let object_key = format!("{holding_id}/quarantine/{token}/original");
    let link_id = reserve_link_id(&token);
    ports
        .insert_draft_link(
            c,
            &InsertDraftLinkFacts {
                id: &link_id,
                set_id,
                caption: caption.as_deref(),
                supersedes_link_id: input.supersedes_link_id.as_deref(),
                user_id: user,
                now,
                expires_at: reserve_expires,
            },
        )
        .await?;
    ports
        .insert_upload_intent(
            c,
            &InsertUploadIntentFacts {
                token: &token,
                target_type: &current.target_type,
                target_id: &current.target_id,
                purpose_key: &current.purpose_key,
                filename: &filename,
                media_type: &input.media_type,
                bytes: input.bytes,
                object_key: &object_key,
                user_id: user,
                reserve_expires,
                now,
                expected_target_version: current.expected_target_version,
                set_id,
                link_id: &link_id,
                company_id: company,
            },
        )
        .await?;
    ports.bind_link_intent(c, &token, &link_id).await?;
    let details = reserved_event_json(&filename, &input.media_type, input.bytes);
    ports
        .insert_reserved_event(
            c,
            &InsertReservedEventFacts {
                company_id: company,
                link_id: &link_id,
                set_id,
                user_id: user,
                details_json: &details,
                now,
            },
        )
        .await?;
    Ok(result(upload_url_prefix, &token, &link_id, reserve_expires))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use std::sync::{Arc, Mutex};

    fn future<T: Send + 'static>(
        value: Result<T, BusinessError>,
    ) -> PgWorkFuture<'static, T, BusinessError> {
        Box::pin(async move { value.map_err(PgTransactionError::Business) })
    }

    fn set_row(target_type: &str, state: &str) -> ReserveTargetSetRow {
        ReserveTargetSetRow {
            id: "set-1".into(),
            company_id: "co-1".into(),
            target_type: target_type.into(),
            target_id: "req-1".into(),
            component_kind: "record".into(),
            purpose_key: "request_evidence".into(),
            expected_target_version: 3,
            max_files: 2,
            state: state.into(),
        }
    }

    fn recorded_row() -> RecordedReservationRow {
        RecordedReservationRow {
            attachment_set_id: "set-1".into(),
            attachment_link_id: "attachment-link-ec913115cdfe13ea8a639011104ce575".into(),
            original_name: "photo.jpg".into(),
            media_type: "image/jpeg".into(),
            declared_bytes: 100,
            expires_at: 555,
            caption: Some("front".into()),
            supersedes_link_id: None,
        }
    }

    #[derive(Clone)]
    struct FakePorts {
        set: Option<ReserveTargetSetRow>,
        recorded: Option<RecordedReservationRow>,
        recorded_reads: Arc<Mutex<usize>>,
        supersedes_exists: bool,
        count: i64,
        used: i64,
        pending: i64,
        limit: Option<i64>,
        readiness: AttachmentIntakeReadiness,
        read_version: i64,
        read_company: String,
        write_version: i64,
        leave_locked: Arc<Mutex<bool>>,
        locks: Arc<Mutex<Vec<String>>>,
        inserted: Arc<Mutex<Vec<String>>>,
        events: Arc<Mutex<Vec<String>>>,
    }

    impl FakePorts {
        fn new() -> Self {
            Self {
                set: Some(set_row("employee_request", "draft")),
                recorded: None,
                recorded_reads: Arc::new(Mutex::new(0)),
                supersedes_exists: true,
                count: 0,
                used: 0,
                pending: 0,
                limit: None,
                readiness: AttachmentIntakeReadiness {
                    enabled: true,
                    ready: true,
                    preview_ready: true,
                },
                read_version: 3,
                read_company: "co-1".into(),
                write_version: 3,
                leave_locked: Arc::new(Mutex::new(false)),
                locks: Arc::new(Mutex::new(Vec::new())),
                inserted: Arc::new(Mutex::new(Vec::new())),
                events: Arc::new(Mutex::new(Vec::new())),
            }
        }
        fn scope(&self, company: &str, version: i64) -> AttachmentTargetScope {
            AttachmentTargetScope {
                company_id: CompanyId::new(company).unwrap(),
                branch_id: None,
                department_id: None,
                version,
            }
        }
    }

    impl AttachmentReservePorts<()> for FakePorts {
        fn authorize_read<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a AttachmentReader,
            _: &'a AttachmentTarget<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            future(Ok(self.scope(&self.read_company.clone(), self.read_version)))
        }
        fn authorize_write<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a AttachmentReader,
            _: &'a AttachmentTarget<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            future(Ok(self.scope("co-1", self.write_version)))
        }
        fn lock_leave_mutation<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a AttachmentReader,
            _: &'a AttachmentTarget<'a>,
            _: i64,
        ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
            *self.leave_locked.lock().unwrap() = true;
            future(Ok(Some(self.scope("co-1", 3))))
        }
        fn intake_readiness<'a>(
            &'a self,
            _: &'a mut (),
            _: bool,
        ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
            future(Ok(self.readiness))
        }
        fn advisory_lock<'a>(
            &'a self,
            _: &'a mut (),
            key: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.locks.lock().unwrap().push(key.to_owned());
            future(Ok(()))
        }
        fn legacy_writer_guard<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            future(Ok(()))
        }
        fn read_set_by_id<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<ReserveTargetSetRow>, BusinessError> {
            future(Ok(self.set.clone()))
        }
        fn read_recorded<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<RecordedReservationRow>, BusinessError> {
            let mut reads = self.recorded_reads.lock().unwrap();
            *reads += 1;
            // Every read returns the same recorded row; tests pin the
            // outer-read + locked-recheck sequence through `recorded_reads`.
            future(Ok(self.recorded.clone()))
        }
        fn supersedes_prior_exists<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            future(Ok(self.supersedes_exists))
        }
        fn draft_link_count<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, i64, BusinessError> {
            future(Ok(self.count))
        }
        fn used_storage<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
        ) -> PgWorkFuture<'a, i64, BusinessError> {
            future(Ok(self.used))
        }
        fn pending_storage<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: i64,
        ) -> PgWorkFuture<'a, i64, BusinessError> {
            future(Ok(self.pending))
        }
        fn storage_limit<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<i64>, BusinessError> {
            future(Ok(self.limit))
        }
        fn insert_draft_link<'a>(
            &'a self,
            _: &'a mut (),
            facts: &'a InsertDraftLinkFacts<'a>,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.inserted
                .lock()
                .unwrap()
                .push(format!("link:{}", facts.id));
            future(Ok(()))
        }
        fn insert_upload_intent<'a>(
            &'a self,
            _: &'a mut (),
            facts: &'a InsertUploadIntentFacts<'a>,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.inserted
                .lock()
                .unwrap()
                .push(format!("intent:{}:{}", facts.token, facts.object_key));
            future(Ok(()))
        }
        fn bind_link_intent<'a>(
            &'a self,
            _: &'a mut (),
            token: &'a str,
            link_id: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.inserted
                .lock()
                .unwrap()
                .push(format!("bind:{token}:{link_id}"));
            future(Ok(()))
        }
        fn insert_reserved_event<'a>(
            &'a self,
            _: &'a mut (),
            facts: &'a InsertReservedEventFacts<'a>,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.events
                .lock()
                .unwrap()
                .push(facts.details_json.to_owned());
            future(Ok(()))
        }
    }

    fn reader() -> AttachmentReader {
        AttachmentReader::new(
            "user-1",
            CompanyId::new("co-1").unwrap(),
            None,
            None,
            9_999_999_999_999,
        )
        .unwrap()
    }

    fn input() -> ReserveFileInput {
        ReserveFileInput {
            filename: " photo.jpg ".into(),
            media_type: "image/jpeg".into(),
            bytes: 100,
            caption: Some(" front ".into()),
            supersedes_link_id: None,
        }
    }

    fn env() -> AttachmentReserveEnvironment {
        AttachmentReserveEnvironment {
            v2_enabled: true,
            uploads_frozen: false,
        }
    }

    async fn run(
        ports: &FakePorts,
        input: &ReserveFileInput,
        environment: &AttachmentReserveEnvironment,
    ) -> Result<ReserveFileResult, Error> {
        let mut unit = ();
        reserve_attachment_file(
            &mut unit,
            ports,
            &reader(),
            "holding-1",
            "set-1",
            input,
            "command-key-1",
            "/api/v1/holdings/acme/uploads",
            environment,
            1_000,
        )
        .await
    }

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => error.code,
            Error::Persistence(_) => "PERSISTENCE",
        }
    }

    #[tokio::test]
    async fn reserves_a_new_file_with_retained_result_shape() {
        let ports = FakePorts::new();
        let result = run(&ports, &input(), &env()).await.unwrap();
        assert_eq!(
            result.upload_intent_id,
            "attachment-upload-ec913115cdfe13ea8a639011104ce575"
        );
        assert_eq!(
            result.attachment_link_id,
            "attachment-link-ec913115cdfe13ea8a639011104ce575"
        );
        assert_eq!(
            result.upload_url,
            "/api/v1/holdings/acme/uploads/attachment-upload-ec913115cdfe13ea8a639011104ce575/content"
        );
        assert_eq!(result.expires_at, 1_000 + 900_000);
        assert_eq!(
            *ports.locks.lock().unwrap(),
            vec!["attachment-reserve:co-1".to_owned()]
        );
        let inserted = ports.inserted.lock().unwrap().clone();
        assert!(inserted.iter().any(|row| row.contains(
            "holding-1/quarantine/attachment-upload-ec913115cdfe13ea8a639011104ce575/original"
        )));
        assert_eq!(
            *ports.events.lock().unwrap(),
            vec![
                "{\"filename\":\"photo.jpg\",\"mediaType\":\"image/jpeg\",\"bytes\":100}"
                    .to_owned()
            ]
        );
    }

    #[tokio::test]
    async fn recorded_replay_returns_original_without_inserts() {
        let mut ports = FakePorts::new();
        ports.recorded = Some(recorded_row());
        let result = run(&ports, &input(), &env()).await.unwrap();
        assert_eq!(result.expires_at, 555);
        assert_eq!(
            result.attachment_link_id,
            "attachment-link-ec913115cdfe13ea8a639011104ce575"
        );
        assert!(ports.inserted.lock().unwrap().is_empty());
        assert_eq!(*ports.recorded_reads.lock().unwrap(), 2);
    }

    #[tokio::test]
    async fn recorded_replay_rejects_mismatch_and_cross_company() {
        let mut ports = FakePorts::new();
        ports.recorded = Some(recorded_row());
        let mut changed = input();
        changed.bytes = 101;
        assert_eq!(
            code(&run(&ports, &changed, &env()).await.unwrap_err()),
            "IDEMPOTENCY_CONFLICT"
        );
        ports.read_company = "co-2".into();
        assert_eq!(
            code(&run(&ports, &input(), &env()).await.unwrap_err()),
            "ATTACHMENT_CROSS_COMPANY"
        );
    }

    #[tokio::test]
    async fn gates_cover_project_missing_set_locked_version_and_media() {
        let mut ports = FakePorts::new();
        ports.set = None;
        assert_eq!(
            code(&run(&ports, &input(), &env()).await.unwrap_err()),
            "ATTACHMENT_SET_NOT_FOUND"
        );
        let mut ports = FakePorts::new();
        ports.set = Some(set_row("project", "draft"));
        assert_eq!(
            code(&run(&ports, &input(), &env()).await.unwrap_err()),
            "NATIVE_PROJECT_FILES_REQUIRED"
        );
        let mut ports = FakePorts::new();
        ports.set = Some(set_row("employee_request", "bound"));
        assert_eq!(
            code(&run(&ports, &input(), &env()).await.unwrap_err()),
            "ATTACHMENT_SET_LOCKED"
        );
        let mut ports = FakePorts::new();
        ports.write_version = 4;
        assert_eq!(
            code(&run(&ports, &input(), &env()).await.unwrap_err()),
            "ATTACHMENT_TARGET_CHANGED"
        );
        let mut bad_media = input();
        bad_media.media_type = "text/plain".into();
        assert_eq!(
            code(&run(&ports, &bad_media, &env()).await.unwrap_err()),
            "ATTACHMENT_TARGET_CHANGED"
        );
        let ports = FakePorts::new();
        assert_eq!(
            code(&run(&ports, &bad_media, &env()).await.unwrap_err()),
            "ATTACHMENT_MEDIA_TYPE"
        );
    }

    #[tokio::test]
    async fn gates_cover_frozen_scanner_supersedes_limit_and_quota() {
        let ports = FakePorts::new();
        let frozen = AttachmentReserveEnvironment {
            v2_enabled: true,
            uploads_frozen: true,
        };
        assert_eq!(
            code(&run(&ports, &input(), &frozen).await.unwrap_err()),
            "ATTACHMENT_UPLOAD_FREEZE"
        );
        let mut ports = FakePorts::new();
        ports.readiness.ready = false;
        assert_eq!(
            code(&run(&ports, &input(), &env()).await.unwrap_err()),
            "ATTACHMENT_SCANNER_UNAVAILABLE"
        );
        let mut ports = FakePorts::new();
        ports.supersedes_exists = false;
        let mut superseding = input();
        superseding.supersedes_link_id = Some("link-old".into());
        assert_eq!(
            code(&run(&ports, &superseding, &env()).await.unwrap_err()),
            "ATTACHMENT_SUPERSEDES_INVALID"
        );
        let mut ports = FakePorts::new();
        ports.count = 2;
        assert_eq!(
            code(&run(&ports, &input(), &env()).await.unwrap_err()),
            "ATTACHMENT_LIMIT"
        );
        let mut ports = FakePorts::new();
        ports.used = 900;
        ports.pending = 100;
        ports.limit = Some(1_000);
        assert_eq!(
            code(&run(&ports, &input(), &env()).await.unwrap_err()),
            "STORAGE_QUOTA"
        );
    }

    #[tokio::test]
    async fn leave_target_takes_the_leave_lock_inside_the_reserve_lock() {
        let mut ports = FakePorts::new();
        let mut leave_set = set_row("leave_request", "draft");
        leave_set.purpose_key = "leave_supporting_photo".into();
        ports.set = Some(leave_set);
        let result = run(&ports, &input(), &env()).await.unwrap();
        assert_eq!(result.expires_at, 1_000 + 900_000);
        assert!(*ports.leave_locked.lock().unwrap());
        assert_eq!(
            *ports.locks.lock().unwrap(),
            vec!["attachment-reserve:co-1".to_owned()]
        );
    }
}
