//! Application for the generic native attachment link reuse.
//!
//! Mirrors retained TS `linkExistingAttachment`
//! (`application/attachments/service.ts`) decision for decision: V2 gate,
//! generic-target gate, target write authorization, bound/available source
//! checks, classification and publication audience gates, media assertion,
//! then the `attachment-link:{company}:{set}` advisory lock with the
//! locked-set identity recheck, replay, already-linked and capacity checks
//! before the draft link plus `link.reused` event insert. The use case
//! opens no transaction; the composition caller runs it on its serializable
//! unit exactly as the TS adapter ran the application inside the native
//! transaction. `C` is a `PgConnection` in production; tests use `()`.
use crate::domain::attachment_create_set::stable_id;
use crate::domain::attachment_features::{ATTACHMENT_DRAFT_MS, require_attachments_v2};
use crate::domain::attachment_link::{
    LinkExistingInput, LinkExistingResult, LinkTargetSetRow, PriorLinkRow, SourceLinkRow,
    assert_attachment_media, classification_rank, reuse_audit_json, reuse_event_id,
};
use crate::domain::attachment_policy::attachment_policy;
use crate::domain::attachment_read::{
    AttachmentReader, AttachmentTarget, AttachmentTargetScope, js_trim,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub type Error = PgTransactionError<BusinessError>;

/// Composition-supplied feature verdict for this request (retained env rules).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AttachmentLinkEnvironment {
    pub v2_enabled: bool,
}

/// Exact `SR_018` insert binds for one reused draft link.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InsertLinkFacts<'a> {
    pub id: &'a str,
    pub set_id: &'a str,
    pub attachment_id: &'a str,
    pub caption: Option<&'a str>,
    pub user_id: &'a str,
    pub now: i64,
    pub expires_at: i64,
}

/// Composition-owned ports for the reuse. Files-owned ledger SQL is
/// implemented by `PostgresAttachmentLink`; owning-record authority and the
/// Leave row lock stay composition ports because their SQL and grants
/// belong to those owners.
pub struct ReuseEvent<'a> {
    pub event_id: &'a str,
    pub company_id: &'a str,
    pub attachment_id: &'a str,
    pub link_id: &'a str,
    pub set_id: &'a str,
    pub user_id: &'a str,
    pub details_json: &'a str,
    pub now: i64,
}

pub trait AttachmentLinkPorts<C>: Send + Sync {
    fn authorize_write<'a>(
        &'a self,
        c: &'a mut C,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError>;

    /// Read-scope authorization for the source record.
    fn authorize_read<'a>(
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

    fn advisory_lock<'a>(
        &'a self,
        c: &'a mut C,
        key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn read_set_by_id<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<LinkTargetSetRow>, BusinessError>;

    fn read_source_link<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        source_link_id: &'a str,
    ) -> PgWorkFuture<'a, Option<SourceLinkRow>, BusinessError>;

    /// `RD_FILES_SET_BY_ID_FOR_UPDATE`: the locked target row.
    fn read_set_for_update<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<LinkTargetSetRow>, BusinessError>;

    fn read_prior_link<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<PriorLinkRow>, BusinessError>;

    fn read_link_by_attachment<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        set_id: &'a str,
        attachment_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError>;

    fn draft_link_count<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, i64, BusinessError>;

    fn insert_link<'a>(
        &'a self,
        c: &'a mut C,
        facts: &'a InsertLinkFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn insert_reuse_event<'a>(
        &'a self,
        c: &'a mut C,
        call: ReuseEvent<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// Reuse one bound, available source file in a draft target set, mirroring
/// TS `linkExistingAttachment` exactly, including gate order.
#[allow(clippy::too_many_arguments)]
pub async fn link_existing_attachment<C, P>(
    c: &mut C,
    ports: &P,
    reader: &AttachmentReader,
    set_id: &str,
    input: &LinkExistingInput,
    idempotency_key: &str,
    environment: &AttachmentLinkEnvironment,
    now: i64,
) -> Result<LinkExistingResult, Error>
where
    P: AttachmentLinkPorts<C>,
{
    require_attachments_v2(&|name| {
        if name == "ERPX_ATTACHMENTS_V2" && environment.v2_enabled {
            Some("true".to_owned())
        } else {
            None
        }
    })?;
    let company_id = reader.company_id();
    let company = company_id.as_str();
    let target_row = ports
        .read_set_by_id(c, company, set_id)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_SET_NOT_FOUND",
                "Attachment set not found.",
            )
        })?;
    if target_row.target_type == "project" {
        return Err(unavailable(
            "NATIVE_PROJECT_FILES_REQUIRED",
            "Project files are served by the native project file service.",
        )
        .into());
    }
    let target_policy = attachment_policy(
        &target_row.target_type,
        &target_row.purpose_key,
        &target_row.component_kind,
    )?;
    let target = AttachmentTarget {
        target_type: &target_row.target_type,
        target_id: &target_row.target_id,
        purpose_key: &target_row.purpose_key,
        component_kind: &target_row.component_kind,
    };
    ports.authorize_write(c, reader, &target).await?;
    if target_row.state != "draft" {
        return Err(conflict("ATTACHMENT_SET_LOCKED", "The target file set is closed.").into());
    }
    let source = ports
        .read_source_link(c, company, &input.source_link_id)
        .await?;
    let source = match source {
        Some(row) if row.company_id == company => row,
        _ => {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_SOURCE_NOT_FOUND",
                "A reusable file was not found in this Company.",
            )
            .into());
        }
    };
    if source.state != "bound" {
        return Err(conflict(
            "ATTACHMENT_SOURCE_NOT_BOUND",
            "Only immutable bound files can be reused on another record.",
        )
        .into());
    }
    let _source_policy = attachment_policy(
        &source.target_type,
        &source.purpose_key,
        &source.component_kind,
    )?;
    let source_target = AttachmentTarget {
        target_type: &source.target_type,
        target_id: &source.target_id,
        purpose_key: &source.purpose_key,
        component_kind: &source.component_kind,
    };
    ports.authorize_read(c, reader, &source_target).await?;
    if source.source_state != "available" {
        return Err(conflict(
            "ATTACHMENT_SOURCE_UNAVAILABLE",
            "Only clean available sources can be linked.",
        )
        .into());
    }
    let target_rank = classification_rank(&target_row.classification);
    let source_rank = classification_rank(&source.classification);
    let widened = matches!((target_rank, source_rank), (Some(t), Some(s)) if t < s);
    if widened {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ATTACHMENT_AUDIENCE_EXPANSION",
            "A more sensitive source cannot be reused in a broader file audience.",
        )
        .into());
    }
    let cross_record =
        source.target_type != target_row.target_type || source.target_id != target_row.target_id;
    if (target_policy.publication || target_policy.portal_upload) && cross_record {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ATTACHMENT_AUDIENCE_REUSE_FORBIDDEN",
            "Public or portal-visible media must originate on the same authorized owner.",
        )
        .into());
    }
    assert_attachment_media(target_policy, &source.media_type, source.bytes)?;

    let id = stable_id(
        "attachment-link",
        company,
        reader.user_id(),
        idempotency_key,
    );
    let caption = input
        .caption
        .as_deref()
        .map(js_trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let lock_key = format!("attachment-link:{company}:{set_id}");
    ports.advisory_lock(c, &lock_key).await?;
    if target_row.target_type == "leave_request" {
        ports
            .lock_leave_mutation(c, reader, &target, target_row.expected_target_version)
            .await?;
    }
    let locked = ports
        .read_set_for_update(c, company, set_id)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_SET_NOT_FOUND",
                "Attachment set not found.",
            )
        })?;
    if locked.target_type != target_row.target_type
        || locked.target_id != target_row.target_id
        || locked.purpose_key != target_row.purpose_key
        || locked.expected_target_version != target_row.expected_target_version
    {
        return Err(conflict(
            "ATTACHMENT_SET_LOCKED",
            "The target file set changed while it was being reviewed.",
        )
        .into());
    }
    if locked.state != "draft" {
        return Err(conflict("ATTACHMENT_SET_LOCKED", "The target file set is closed.").into());
    }
    if let Some(prior) = ports.read_prior_link(c, company, &id).await? {
        if prior.set_id != set_id
            || prior.attachment_id.as_deref() != Some(source.attachment_id.as_str())
            || prior.caption != caption
        {
            return Err(conflict(
                "IDEMPOTENCY_CONFLICT",
                "This command key was already used for another file link.",
            )
            .into());
        }
        return Ok(LinkExistingResult {
            attachment_link_id: id,
            source_id: source.attachment_id.clone(),
        });
    }
    if let Some(existing) = ports
        .read_link_by_attachment(c, company, set_id, &source.attachment_id)
        .await?
    {
        return Ok(LinkExistingResult {
            attachment_link_id: existing,
            source_id: source.attachment_id.clone(),
        });
    }
    let count = ports.draft_link_count(c, company, set_id).await?;
    if count >= locked.max_files {
        return Err(
            BusinessError::invalid("ATTACHMENT_LIMIT", "The target file set is full.").into(),
        );
    }
    let details = reuse_audit_json(
        &input.source_link_id,
        cross_record,
        &source,
        &locked.target_type,
        &locked.target_id,
        &locked.purpose_key,
        &locked.component_kind,
        &locked.classification,
        locked.audience_json.as_deref(),
        widened,
    );
    ports
        .insert_link(
            c,
            &InsertLinkFacts {
                id: &id,
                set_id,
                attachment_id: &source.attachment_id,
                caption: caption.as_deref(),
                user_id: reader.user_id(),
                now,
                expires_at: now + ATTACHMENT_DRAFT_MS,
            },
        )
        .await?;
    ports
        .insert_reuse_event(
            c,
            ReuseEvent {
                event_id: &reuse_event_id(company, idempotency_key),
                company_id: company,
                attachment_id: &source.attachment_id,
                link_id: &id,
                set_id,
                user_id: reader.user_id(),
                details_json: &details,
                now,
            },
        )
        .await?;
    Ok(LinkExistingResult {
        attachment_link_id: id,
        source_id: source.attachment_id.clone(),
    })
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

    fn set_row(state: &str) -> LinkTargetSetRow {
        LinkTargetSetRow {
            id: "set-1".into(),
            company_id: "co-1".into(),
            target_type: "employee_request".into(),
            target_id: "req-1".into(),
            component_kind: "record".into(),
            component_ref: None,
            purpose_key: "request_evidence".into(),
            expected_target_version: 3,
            classification: "confidential".into(),
            audience_json: Some("{\"classification\":\"confidential\",\"policyVersion\":1}".into()),
            max_files: 2,
            state: state.into(),
        }
    }

    fn source_row() -> SourceLinkRow {
        SourceLinkRow {
            company_id: "co-1".into(),
            target_type: "employee_request".into(),
            target_id: "req-9".into(),
            component_kind: "record".into(),
            purpose_key: "request_evidence".into(),
            classification: "internal".into(),
            audience_json: Some("{\"classification\":\"internal\",\"policyVersion\":1}".into()),
            state: "bound".into(),
            attachment_id: "att-1".into(),
            source_state: "available".into(),
            media_type: "image/jpeg".into(),
            bytes: 100,
        }
    }

    #[derive(Clone)]
    struct FakePorts {
        set: Option<LinkTargetSetRow>,
        locked: Option<LinkTargetSetRow>,
        source: Option<SourceLinkRow>,
        prior: Option<PriorLinkRow>,
        existing: Option<String>,
        count: i64,
        locks: Arc<Mutex<Vec<String>>>,
        inserted: Arc<Mutex<Vec<String>>>,
        events: Arc<Mutex<Vec<String>>>,
    }

    impl FakePorts {
        fn new() -> Self {
            Self {
                set: Some(set_row("draft")),
                locked: None,
                source: Some(source_row()),
                prior: None,
                existing: None,
                count: 0,
                locks: Arc::new(Mutex::new(Vec::new())),
                inserted: Arc::new(Mutex::new(Vec::new())),
                events: Arc::new(Mutex::new(Vec::new())),
            }
        }
        fn scope() -> AttachmentTargetScope {
            AttachmentTargetScope {
                company_id: CompanyId::new("co-1").unwrap(),
                branch_id: None,
                department_id: None,
                version: 3,
            }
        }
    }

    impl AttachmentLinkPorts<()> for FakePorts {
        fn authorize_write<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a AttachmentReader,
            _: &'a AttachmentTarget<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            future(Ok(Self::scope()))
        }
        fn authorize_read<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a AttachmentReader,
            _: &'a AttachmentTarget<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            future(Ok(Self::scope()))
        }
        fn advisory_lock<'a>(
            &'a self,
            _: &'a mut (),
            key: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.locks.lock().unwrap().push(key.to_owned());
            future(Ok(()))
        }
        fn read_set_by_id<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<LinkTargetSetRow>, BusinessError> {
            future(Ok(self.set.clone()))
        }
        fn read_source_link<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<SourceLinkRow>, BusinessError> {
            future(Ok(self.source.clone()))
        }
        fn read_set_for_update<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<LinkTargetSetRow>, BusinessError> {
            future(Ok(self.locked.clone().or_else(|| self.set.clone())))
        }
        fn read_prior_link<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<PriorLinkRow>, BusinessError> {
            future(Ok(self.prior.clone()))
        }
        fn read_link_by_attachment<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
            future(Ok(self.existing.clone()))
        }
        fn draft_link_count<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, i64, BusinessError> {
            future(Ok(self.count))
        }
        fn insert_link<'a>(
            &'a self,
            _: &'a mut (),
            facts: &'a InsertLinkFacts<'a>,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.inserted.lock().unwrap().push(facts.id.to_owned());
            future(Ok(()))
        }
        fn insert_reuse_event<'a>(
            &'a self,
            _: &'a mut (),
            call: ReuseEvent<'a>,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            let ReuseEvent {
                event_id,
                details_json,
                ..
            } = call;
            self.events
                .lock()
                .unwrap()
                .push(format!("{event_id}:{details_json}"));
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

    fn input() -> LinkExistingInput {
        LinkExistingInput {
            source_link_id: "link-src-1".into(),
            caption: Some(" cover ".into()),
        }
    }

    fn env() -> AttachmentLinkEnvironment {
        AttachmentLinkEnvironment { v2_enabled: true }
    }

    async fn run(
        ports: &FakePorts,
        environment: &AttachmentLinkEnvironment,
    ) -> Result<LinkExistingResult, Error> {
        let mut unit = ();
        link_existing_attachment(
            &mut unit,
            ports,
            &reader(),
            "set-1",
            &input(),
            "key-1",
            environment,
            100,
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
    async fn fresh_reuse_inserts_draft_link_and_event() {
        let ports = FakePorts::new();
        let result = run(&ports, &env()).await.unwrap();
        let expected_id = stable_id("attachment-link", "co-1", "user-1", "key-1");
        assert_eq!(result.attachment_link_id, expected_id);
        assert_eq!(result.source_id, "att-1");
        assert_eq!(*ports.inserted.lock().unwrap(), vec![expected_id]);
        assert_eq!(
            ports.locks.lock().unwrap().as_slice(),
            ["attachment-link:co-1:set-1"]
        );
        let events = ports.events.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert!(events[0].starts_with("attachment-reuse-b02e3fa3033decff6800bfbd95e3c78c:"));
        assert!(events[0].contains("\"caption\"") == false);
        assert!(events[0].contains("\"sourceLinkId\":\"link-src-1\""));
        assert!(events[0].contains("\"crossRecord\":true"));
    }

    #[tokio::test]
    async fn replay_and_already_linked_return_without_insert() {
        let expected_id = stable_id("attachment-link", "co-1", "user-1", "key-1");
        let mut ports = FakePorts::new();
        ports.prior = Some(PriorLinkRow {
            set_id: "set-1".into(),
            attachment_id: Some("att-1".into()),
            caption: Some("cover".into()),
        });
        let result = run(&ports, &env()).await.unwrap();
        assert_eq!(result.attachment_link_id, expected_id);
        assert!(ports.inserted.lock().unwrap().is_empty());

        let mut ports = FakePorts::new();
        ports.existing = Some("link-existing".into());
        let result = run(&ports, &env()).await.unwrap();
        assert_eq!(result.attachment_link_id, "link-existing");
        assert!(ports.inserted.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn gates_are_exact_and_ordered() {
        // V2 disabled.
        let ports = FakePorts::new();
        assert_eq!(
            code(
                &run(&ports, &AttachmentLinkEnvironment { v2_enabled: false })
                    .await
                    .unwrap_err()
            ),
            "ATTACHMENTS_DISABLED"
        );
        // Missing target set.
        let mut ports = FakePorts::new();
        ports.set = None;
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "ATTACHMENT_SET_NOT_FOUND"
        );
        // Project target.
        let mut ports = FakePorts::new();
        ports.set.as_mut().unwrap().target_type = "project".into();
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "NATIVE_PROJECT_FILES_REQUIRED"
        );
        // Closed target.
        let mut ports = FakePorts::new();
        ports.set = Some(set_row("bound"));
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "ATTACHMENT_SET_LOCKED"
        );
        // Missing source.
        let mut ports = FakePorts::new();
        ports.source = None;
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "ATTACHMENT_SOURCE_NOT_FOUND"
        );
        // Unbound source.
        let mut ports = FakePorts::new();
        ports.source.as_mut().unwrap().state = "draft".into();
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "ATTACHMENT_SOURCE_NOT_BOUND"
        );
        // Unavailable source.
        let mut ports = FakePorts::new();
        ports.source.as_mut().unwrap().source_state = "quarantined".into();
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "ATTACHMENT_SOURCE_UNAVAILABLE"
        );
        // Audience expansion: confidential source into internal target.
        let mut ports = FakePorts::new();
        ports.source.as_mut().unwrap().classification = "restricted".into();
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "ATTACHMENT_AUDIENCE_EXPANSION"
        );
        // Media type outside the target policy.
        let mut ports = FakePorts::new();
        ports.source.as_mut().unwrap().media_type = "text/plain".into();
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "ATTACHMENT_MEDIA_TYPE"
        );
        // Full target set.
        let mut ports = FakePorts::new();
        ports.count = 2;
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "ATTACHMENT_LIMIT"
        );
        // Replay conflict on changed caption.
        let mut ports = FakePorts::new();
        ports.prior = Some(PriorLinkRow {
            set_id: "set-1".into(),
            attachment_id: Some("att-1".into()),
            caption: Some("other".into()),
        });
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "IDEMPOTENCY_CONFLICT"
        );
        // Locked identity changed.
        let mut ports = FakePorts::new();
        let mut locked = set_row("draft");
        locked.target_id = "req-2".into();
        ports.locked = Some(locked);
        assert_eq!(
            code(&run(&ports, &env()).await.unwrap_err()),
            "ATTACHMENT_SET_LOCKED"
        );
    }
}
